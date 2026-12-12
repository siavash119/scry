#![cfg(feature = "egui")]

use scry_core::{ShellTabKind, TabTree, TestSandbox};
use scry_egui::{BrowserShell, PluginRoute, ShellProfile, ViewRouter};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::model::settings::{PostCardWidthMode, SettingsMessage};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin, Message};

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
        ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox).with_toolkit_id("egui");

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
) -> scry_core::TabId {
    shell.submit_url(url);
    let active_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab after submit_url");
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );
        let still_refreshing = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .is_some_and(|c| c.is_refreshing);
        let loaded = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(active_id))
            .is_some_and(|s| {
                s.thread_data().is_some()
                    || s.board_data().is_some()
                    || s.catalog_data().is_some()
                    || s.archive_threads().is_some()
            });
        if !still_refreshing && loaded {
            break;
        }
    }
    active_id
}

fn send_egui_thread_loaded(
    shell: &mut BrowserShell,
    tab_id: scry_core::TabId,
    result: Result<Thread, scry_plugin_chan::model::api::ChanTaskError>,
) {
    let (board, thread_no, is_priv) = shell
        .workspace()
        .get_tab(tab_id)
        .map(|n| {
            let is_priv = n.is_private;
            match &n.kind {
                ShellTabKind::View(r) => match r.decode_payload::<scry_plugin_chan::model::tab::ChanRoute>() {
                    Some(scry_plugin_chan::model::tab::ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    }) => (board_code, thread_no, is_priv),
                    _ => ("g".to_string(), 1, is_priv),
                },
                _ => ("g".to_string(), 1, is_priv),
            }
        })
        .unwrap_or(("g".to_string(), 1, false));
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(&repo, is_priv, tab_id, board, thread_no, false, result),
    );
}

fn send_egui_board_loaded(
    shell: &mut BrowserShell,
    tab_id: scry_core::TabId,
    result: Result<scry_plugin_chan::model::api::IndexPage, String>,
) {
    let (board, page, is_priv) = shell
        .workspace()
        .get_tab(tab_id)
        .map(|n| {
            let is_priv = n.is_private;
            match &n.kind {
                ShellTabKind::View(r) => match r.decode_payload::<scry_plugin_chan::model::tab::ChanRoute>() {
                    Some(scry_plugin_chan::model::tab::ChanRoute::Board {
                        board_code, page, ..
                    }) => (board_code, page, is_priv),
                    _ => ("g".to_string(), 1, is_priv),
                },
                _ => ("g".to_string(), 1, is_priv),
            }
        })
        .unwrap_or(("g".to_string(), 1, false));
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_board(&repo, is_priv, tab_id, board, page, result),
    );
}

fn send_egui_catalog_loaded(
    shell: &mut BrowserShell,
    tab_id: scry_core::TabId,
    result: Result<scry_plugin_chan::model::api::catalog::CatalogResponse, String>,
) {
    let (board, is_priv) = shell
        .workspace()
        .get_tab(tab_id)
        .map(|n| {
            let is_priv = n.is_private;
            match &n.kind {
                ShellTabKind::View(r) => match r.decode_payload::<scry_plugin_chan::model::tab::ChanRoute>() {
                    Some(scry_plugin_chan::model::tab::ChanRoute::Catalog { board_code, .. }) => {
                        (board_code, is_priv)
                    }
                    _ => ("g".to_string(), is_priv),
                },
                _ => ("g".to_string(), is_priv),
            }
        })
        .unwrap_or(("g".to_string(), false));
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_catalog(&repo, is_priv, tab_id, board, result),
    );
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

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    // Mark #500101 as `(You)` so #500101 renders `(You)` and #500102 renders `↩ (You)`
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::TogglePostYou(500_101)),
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
    let card_500101_tight = scry_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 500_101_u64)),
    )
    .expect("post 500101 card rect in Tight mode");

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::NumericInputChanged {
            field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
            value: "680".to_string(),
        }),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Fixed,
        )),
    );
    let _out_fixed = shell.run_headless_frame(&ctx, frame_input());
    let card_500101_fixed = scry_egui::card_rect_by_id(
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
    let card_500101_expand = scry_egui::card_rect_by_id(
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
            .map(|s| s.focused_idx()),
        Some(1)
    );

    press_key(&mut shell, egui::Key::G, true);
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(39)
    );

    press_key(&mut shell, egui::Key::G, false);
    press_key(&mut shell, egui::Key::G, false);
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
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
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};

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
            ..Default::default()
        }],
    };

    send_egui_board_loaded(&mut shell, board_tab, Ok(index_page));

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
    let op_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_board_thread_card_id(board_tab, 700_001),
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
        Message::Board(scry_plugin_chan::core::BoardMessage::NextPage),
    );
    std::thread::sleep(std::time::Duration::from_millis(15));
    let out_p2 = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_p2, "Page 2"));
}

#[test]
fn test_catalog_grid_renders_2d_wrapping_cards_sort_filter_and_child_background_open() {
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};
    use scry_plugin_chan::model::session::CatalogSort;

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

    send_egui_catalog_loaded(&mut shell, cat_tab, Ok(vec![CatalogPage { page: 1, threads }]));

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
    let r0 = scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_000))
        .expect("catalog card 800000");
    let r1 = scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_001))
        .expect("catalog card 800001");
    let r7 = scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_007))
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
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_002))
            .expect("catalog card 800002 narrow");
    let r0_narrow =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_000))
            .expect("catalog card 800000 narrow");
    assert!(
        r2_narrow.min.y > r0_narrow.min.y + 80.0,
        "narrow viewport must wrap catalog grid to fewer columns"
    );

    // Sort selector: Replies places #800007 (108 replies) first at top-left!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Catalog(scry_plugin_chan::core::CatalogMessage::SortChanged(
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
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_007))
            .expect("card 800007 sorted");
    let r0_sorted =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_000))
            .expect("card 800000 sorted");
    assert!(
        r7_sorted.min.y <= r0_sorted.min.y && r7_sorted.min.x < r0_sorted.min.x + 1.0,
        "Reply Count sort must place highest-reply thread #800007 before #800000"
    );

    // Search filter narrows catalog to matching thread #800005
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Catalog(scry_plugin_chan::core::CatalogMessage::FilterChanged(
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
    let r5 = scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_005))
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
    use scry_plugin_chan::egui_view::ChanEguiView;
    use scry_plugin_chan::model::db::ArchivedThreadRecord;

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
    let archive_tab = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("archive tab id");
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.run_headless_frame(&ctx, frame_input());
        if shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(archive_tab))
            .is_some_and(|s| s.archive_threads().is_some())
        {
            break;
        }
    }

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
        Message::Archive(scry_plugin_chan::core::ArchiveMessage::ToggleFullMediaOnly),
    );
    let out_full = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_full, "24 Threads"));

    // Open Board Picker dropdown -> renders board options ("All Boards", "g", "a")
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Archive(scry_plugin_chan::core::ArchiveMessage::ToggleBoardPicker),
    );
    let out_picker = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_picker, "All Boards"));

    // Select board "g" via BoardSelected
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Archive(scry_plugin_chan::core::ArchiveMessage::BoardSelected(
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
        Message::Archive(scry_plugin_chan::core::ArchiveMessage::RescanArchive),
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _out_rescan = shell.run_headless_frame(&ctx, frame_input());
}

#[test]
fn test_selectable_layout_job_quotes_greentext_urls_nested_replies_jumplist_and_wheel_passthrough() {
    use scry_plugin_chan::egui_view::rich_comment::{RenderedCommentInspection, find_span_screen_rect};
    use scry_plugin_chan::model::api::post::QuoteTarget;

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

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::TogglePostYou(510_001)),
    );

    shell.run_headless_frame(&ctx, frame_input());

    let palette = shell.global_palette();
    let com_id = scry_plugin_chan::egui_view::egui_post_comment_id(tab_id, &[510_002]);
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

    let nested_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(tab_id, &[510_002, 510_000]),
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
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::PostFocused(2)),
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
            .map(|s| s.focused_idx()),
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
            .map(|s| s.focused_idx()),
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
            .map(|s| s.focused_idx()),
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
            d.get_temp::<egui::Rect>(scry_plugin_chan::egui_view::egui_post_number_id(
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
        .map(|s| s.draft().comment.clone())
        .unwrap_or_default();
    assert!(
        draft_com.contains(">>510001"),
        "clicking #post_no must quote >>510001 into draft (got {draft_com:?})"
    );

    // 6. Mouse-wheel scroll over selectable comment passes wheel delta through to stream ScrollArea!
    let scroll_before = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.scroll_y())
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
        .map(|s| s.scroll_y())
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
            d.get_temp::<RenderedCommentInspection>(scry_plugin_chan::egui_view::egui_post_comment_id(
                tab_id,
                &[510_000],
            ))
        })
        .expect("OP comment inspection");
    let com_1 = ctx
        .data(|d| {
            d.get_temp::<RenderedCommentInspection>(scry_plugin_chan::egui_view::egui_post_comment_id(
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
    use scry_core::MediaExpansionMode;
    use scry_egui::ShellCommand;
    use scry_plugin_chan::model::session::ThreadViewMode;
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
    let t1 = Thread::new(t1_posts.clone());
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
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

    send_egui_thread_loaded(&mut shell, thread1_tab, Ok(t1));
    let out_t1 = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_t1, "▶ WEBM"));

    // Expand media (`Thumbnail -> Fit`) -> renders `[1:1]` zoom overlay button!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ToggleExpandMedia(vec![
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
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ToggleZoomMedia(vec![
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
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(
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
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ToggleSelectPost(610_001)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(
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
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(
            ThreadViewMode::Gallery,
        )),
    );
    let out_gal = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_gal, "ultrawide_chart.png"));
    assert!(contains_rendered_substr(&out_gal, "demo_clip.webm"));

    let gal_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_gallery_card_id(thread1_tab, 610_002),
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
            .map(|s| (s.view_mode(), s.focused_idx())),
        Some((ThreadViewMode::All, 2)),
        "right-clicking Gallery card must switch back to All mode and jump to post"
    );

    // Open a second child thread under `container_id`, then switch to `container_id` to verify `PluginMerged`!
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    let thread2_tab = open_url_and_settle(&mut shell, &ctx, screen, "/a/thread/720000");
    send_egui_thread_loaded(&mut shell, thread2_tab, Ok(Thread {
                posts: vec![Post {
                    no: 720_000,
                    resto: 0,
                    time: 1_715_000_010,
                    name: "Anonymous".to_string(),
                    sub: Some("Anime Discussion Thread".to_string()),
                    com: Some("Merged post from /a/ inside container!".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            }));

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
    use scry_plugin_chan::egui_view::ChanEguiView;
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

    let thread = Thread::new(posts);
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan plugin");
        let maint = chan.repo.maintenance();
        let store = maint.archive();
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
        maint.warm_thread_media("g", thread_no, &thread);
        let resolved_thumbs = thread
            .posts
            .iter()
            .filter(|p| {
                chan.repo
                    .peek_media(false, &p.thread_thumb_ref("g", thread_no))
                    .is_some()
            })
            .count();
        assert_eq!(resolved_thumbs, 400);
    }

    send_egui_thread_loaded(&mut shell, thread_tab, Ok(thread));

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

    let op_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, thread_no),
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
        .map(|s| (s.scroll_y(), s.content_height(), s.focused_idx()))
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

#[test]
fn test_egui_reply_backlink_pills_wrap_cleanly_within_card_width() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_reply_backlink_pills_wrap");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 800.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Fixed,
        )),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::NumericInputChanged {
            field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
            value: "500".to_string(),
        }),
    );

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/810000");

    let mut posts = vec![Post {
        no: 810_000,
        resto: 0,
        time: 1_715_810_000,
        name: "Anonymous".to_string(),
        sub: Some("Backlink Wrapping Test".to_string()),
        com: Some("OP post with 18 reply backlinks that must wrap cleanly.".to_string()),
        ..Default::default()
    }];
    for i in 1..=18_u64 {
        let reply_no = 810_000 + i;
        posts.push(Post {
            no: reply_no,
            resto: 810_000,
            time: 1_715_810_000 + i,
            name: "Anonymous".to_string(),
            com: Some(format!("&gt;&gt;810000 Reply #{i}")),
            ..Default::default()
        });
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    shell.run_headless_frame(&ctx, frame_input());
    shell.run_headless_frame(&ctx, frame_input());

    let op_card_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 810_000),
    )
    .expect("OP card rect");

    let mut pill_rects = Vec::new();
    for i in 1..=18_u64 {
        let reply_no = 810_000 + i;
        let bid = scry_plugin_chan::egui_view::egui_post_backlink_id(Some(tab_id), &[810_000], reply_no);
        let r: egui::Rect = ctx
            .data(|d| d.get_temp::<egui::Rect>(bid))
            .unwrap_or_else(|| panic!("expected backlink pill rect for >>{reply_no}"));
        assert!(
            r.max.x <= op_card_rect.max.x + 1.0,
            "reply pill >>{reply_no} overflowed right edge of OP card! pill={r:?}, card={op_card_rect:?}"
        );
        pill_rects.push(r);
    }

    let min_y = pill_rects
        .iter()
        .map(|r| r.min.y)
        .fold(f32::INFINITY, f32::min);
    let max_y = pill_rects
        .iter()
        .map(|r| r.min.y)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max_y - min_y >= 16.0,
        "18 reply pills inside a 500px card must wrap across multiple rows! min_y={min_y:.1}, max_y={max_y:.1}, card={op_card_rect:?}"
    );
}

#[test]
fn test_egui_j_at_bottom_of_thread_stays_at_bottom_without_jumping_or_reselecting() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_j_at_bottom_stays_put");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/820000");

    // Create 120 posts whose wrapped comments + replies make actual laid-out height substantially
    // taller than raw line-count estimates, reproducing real threads!
    let posts: Vec<Post> = (0..120_u64)
        .map(|i| {
            let no = 820_000 + i;
            Post {
                no,
                resto: if i == 0 { 0 } else { 820_000 },
                time: 1_715_820_000 + i,
                name: "Anonymous".to_string(),
                sub: (i % 3 == 0).then(|| format!("Detailed Topic Header For Post #{no}")),
                com: Some(format!(
                    "&gt;&gt;820000 Post #{no} paragraph one with enough prose to wrap across \
                     several lines inside the thread viewport width during layout.<br><br>\
                     Paragraph two with &gt;greentext commentary and additional wrapping words \
                     so actual laid-out card height exceeds coarse estimates.<br><br>\
                     Paragraph three concluding post #{no}."
                )),
                tim: (i % 4 == 0).then_some(1_715_820_000_000 + i),
                filename: (i % 4 == 0).then(|| format!("diagram_{i}")),
                ext: (i % 4 == 0).then(|| ".png".to_string()),
                w: (i % 4 == 0).then_some(1280),
                h: (i % 4 == 0).then_some(800),
                tn_w: (i % 4 == 0).then_some(125),
                tn_h: (i % 4 == 0).then_some(80),
                fsize: (i % 4 == 0).then_some(210_000),
                ..Default::default()
            }
        })
        .collect();

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    shell.run_headless_frame(&ctx, frame_input());

    // Sweep down through the thread so VirtualList measures real card heights down to the tail,
    // then jump to bottom (`G`) and settle completely.
    for step in 0..8 {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(screen.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -3500.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ],
                ..Default::default()
            },
        );
        let _ = step;
    }

    // Press `G` (Shift+G) to focus last post #820119 and snap to bottom
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::G,
                physical_key: Some(egui::Key::G),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    for _ in 0..6 {
        shell.run_headless_frame(&ctx, frame_input());
    }

    let (scroll_at_bottom, focused_at_bottom) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| (s.scroll_y(), s.focused_idx()))
        .expect("thread session at bottom");
    assert_eq!(
        focused_at_bottom, 119,
        "G must focus the last post (119) at the bottom of the thread"
    );
    assert!(
        scroll_at_bottom > 10_000.0,
        "thread must be scrolled to bottom (got {scroll_at_bottom:.1})"
    );

    // Now press `j` while already at the bottom!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::J,
                physical_key: Some(egui::Key::J),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );

    for pass in 0..4 {
        let (scroll_now, focused_now) = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| (s.scroll_y(), s.focused_idx()))
            .expect("thread session after pressing j at bottom");
        assert_eq!(
            focused_now, 119,
            "pressing `j` at bottom of thread changed focused post from 119 to {focused_now} on pass {pass}! \
             (scroll_at_bottom={scroll_at_bottom:.1}, scroll_now={scroll_now:.1})"
        );
        assert!(
            (scroll_now - scroll_at_bottom).abs() < 6.0,
            "pressing `j` at bottom of thread jumped scroll_y from {scroll_at_bottom:.1} to {scroll_now:.1} on pass {pass}!"
        );
        shell.run_headless_frame(&ctx, frame_input());
    }
}

#[test]
fn test_egui_image_expansion_preserves_scroll_and_succeeds_across_repeated_and_async_loads() {
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_image_expand_scroll_and_async");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 820.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/830000");

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 80, image::Rgb([50, 120, 200]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb jpg");
        buf
    };
    let full_png = {
        let img = image::RgbImage::from_pixel(900, 620, image::Rgb([80, 210, 130]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode full png");
        buf
    };

    let op_time = 1_715_830_000_u64;
    let posts: Vec<Post> = (0..90_u64)
        .map(|i| {
            let no = 830_000 + i;
            let has_img = i % 2 == 0;
            Post {
                no,
                resto: if i == 0 { 0 } else { 830_000 },
                time: op_time + i,
                name: "Anonymous".to_string(),
                com: Some(format!(
                    "Post #{no} multi-line discussion body line one with wrapping text.<br>\
                     Second line of commentary for post #{no}.<br>\
                     Third line of commentary for post #{no}."
                )),
                tim: has_img.then_some(1_715_830_000_000 + i),
                filename: has_img.then(|| format!("shot_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(900),
                h: has_img.then_some(620),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(80),
                fsize: has_img.then_some(320_000),
                ..Default::default()
            }
        })
        .collect();

    let thread = Thread::new(posts.clone());
    let async_full_path = {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 830_000, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, 830_000);
        let thumb_dir = tdir.join("thumbnails");
        let img_dir = tdir.join("images");
        std::fs::create_dir_all(&thumb_dir).expect("thumb_dir");
        std::fs::create_dir_all(&img_dir).expect("img_dir");
        for p in posts.iter().filter(|p| p.has_file()) {
            let tim = p.tim.expect("tim");
            std::fs::write(thumb_dir.join(format!("{tim}s.jpg")), &thumb_jpg).expect("write thumb");
        }
        // Write full PNG for #830040 up front, leave #830042 missing initially to test async download!
        std::fs::write(
            img_dir.join(format!("{}shot_40.png", 1_715_830_000_040_u64)),
            &full_png,
        )
        .expect("write full 40");
        // Also write canonical `{tim}.png` filename used by ArchiveStore
        std::fs::write(
            img_dir.join(format!("{}.png", 1_715_830_000_040_u64)),
            &full_png,
        )
        .expect("write canonical full 40");
        store.invalidate_negative_caches();
        img_dir.join(format!("{}.png", 1_715_830_000_042_u64))
    };

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    shell.run_headless_frame(&ctx, frame_input());

    // Scroll smoothly down in wheel increments so posts 0..45 are genuinely laid out in VirtualList
    // and post #830040 sits cleanly near the upper-middle of the viewport (so expanding its 620px
    // image fits without needing a scroll jump!).
    for _ in 0..40 {
        if let Some(r40) = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_040),
        ) && r40.min.y >= 90.0
            && r40.min.y <= 160.0
        {
            break;
        }
        let step_dy = if let Some(r40) = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_040),
        ) {
            -(r40.min.y - 120.0)
        } else {
            -420.0
        };
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(screen.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, step_dy),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, frame_input());
    }
    shell.run_headless_frame(&ctx, frame_input());

    let card_39_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_039),
    )
    .expect("post #830039 mounted above #830040");
    let card_40_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_040),
    )
    .expect("post #830040 mounted");
    let scroll_before = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.scroll_y())
        .expect("scroll_before");

    // Click thumbnail inside post #830040 (below header + file_info sub-header) across two frames
    // with a 2px pointer jitter between press and release.
    let thumb_pt_press = egui::pos2(card_40_before.min.x + 60.0, card_40_before.min.y + 100.0);
    let thumb_pt_release = egui::pos2(thumb_pt_press.x + 2.0, thumb_pt_press.y + 1.5);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(thumb_pt_press),
                egui::Event::PointerButton {
                    pos: thumb_pt_press,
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
            events: vec![
                egui::Event::PointerMoved(thumb_pt_release),
                egui::Event::PointerButton {
                    pos: thumb_pt_release,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());
    shell.run_headless_frame(&ctx, frame_input());

    let is_40_expanded = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .is_some_and(|s| s.media_expansion_mode_at_path(&[830_040]).is_expanded());
    assert!(
        is_40_expanded,
        "clicking thumbnail on #830040 must expand media (card_40_before={card_40_before:?}, thumb_pt_press={thumb_pt_press:?}, scroll_before={scroll_before:.1})"
    );

    let card_40_expanded = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_040),
    )
    .expect("post #830040 still mounted in viewport after expanding!");
    assert!(
        card_40_expanded.height() > card_40_before.height() + 300.0,
        "expanded post #830040 card height must grow for expanded image (before={:.1}, after={:.1})",
        card_40_before.height(),
        card_40_expanded.height()
    );

    // Post #830040 sat at y ~ 120px in an 820px viewport; a ~550px expanded image fits inside the
    // viewport without needing any scroll jump at all — VirtualList MUST NOT reset and teleport scroll_y!
    let scroll_after_expand = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.scroll_y())
        .expect("scroll_after_expand");
    let card_39_after = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_039),
    )
    .expect("post #830039 must remain mounted right above #830040 without scroll jump");
    assert!(
        (scroll_after_expand - scroll_before).abs() < 40.0
            && (card_39_after.min.y - card_39_before.min.y).abs() < 40.0,
        "expanding #830040 broke scroll position! scroll: {scroll_before:.1} -> {scroll_after_expand:.1}, \
         card_39.y: {:.1} -> {:.1}",
        card_39_before.min.y,
        card_39_after.min.y
    );

    // Collapse #830040 via click, then expand it a SECOND time (verifying repeated expand checks work!)
    click_pos(
        &mut shell,
        &ctx,
        screen,
        egui::pos2(card_40_expanded.min.x + 80.0, card_40_expanded.min.y + 100.0),
        egui::PointerButton::Primary,
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| !s.media_expansion_mode_at_path(&[830_040]).is_expanded()),
        "clicking expanded image must collapse #830040"
    );

    let card_40_collapsed = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_040),
    )
    .expect("post #830040 after collapse");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        egui::pos2(card_40_collapsed.min.x + 60.0, card_40_collapsed.min.y + 100.0),
        egui::PointerButton::Primary,
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.media_expansion_mode_at_path(&[830_040]).is_expanded()),
        "re-clicking #830040 thumbnail must expand cleanly a second time"
    );
    // Collapse #830040 again so #830042 is visible right below it
    let card_40_reexpanded = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_040),
    )
    .expect("post #830040 re-expanded");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        egui::pos2(card_40_reexpanded.min.x + 80.0, card_40_reexpanded.min.y + 100.0),
        egui::PointerButton::Primary,
    );
    shell.run_headless_frame(&ctx, frame_input());

    // Now click #830042 whose full PNG is NOT yet downloaded -> expands immediately using thumbnail
    // fallback, then swaps to full PNG when OriginalMediaDownloaded completes!
    let card_42_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_042),
    )
    .expect("post #830042 mounted");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        egui::pos2(card_42_before.min.x + 60.0, card_42_before.min.y + 100.0),
        egui::PointerButton::Primary,
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.media_expansion_mode_at_path(&[830_042]).is_expanded()),
        "clicking #830042 while full media is downloading must still toggle expanded state"
    );

    std::fs::write(&async_full_path, &full_png).expect("write async full 42");
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::OriginalMediaDownloaded {
            tab_id,
            post_no: 830_042,
            result: Ok(scry_core::MediaKey::Disk(async_full_path)),
        },
    );
    shell.run_headless_frame(&ctx, frame_input());
    shell.run_headless_frame(&ctx, frame_input());

    let card_42_after = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 830_042),
    )
    .expect("post #830042 mounted after async download");
    assert!(
        card_42_after.height() > card_42_before.height() + 300.0,
        "#830042 must expand to full image dimensions after OriginalMediaDownloaded"
    );
}

#[test]
fn test_egui_catalog_post_header_wraps_and_never_overflows_card_bounds() {
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_catalog_header_wrapping_bounds");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));

    let cat_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/catalog");

    let threads = vec![
        CatalogThread {
            no: 840_000,
            time: 1_715_840_000,
            sticky: Some(1),
            closed: Some(1),
            sub: Some(
                "VeryLongUnbrokenCatalogPostHeaderTokenWithoutSpaces_0123456789_ABCDEFGHIJKLMNOP"
                    .to_string(),
            ),
            com: Some(
                "https://boards.example.org/g/thread/840000/super_long_unbroken_url_segment_that_would_overflow_card"
                    .to_string(),
            ),
            replies: Some(412),
            images: Some(189),
            ..Default::default()
        },
        CatalogThread {
            no: 840_001,
            time: 1_715_840_100,
            sub: Some(
                "Catalog Header With Many Separate Words One Two Three Four Five Six Seven Eight \
                 Nine Ten Eleven Twelve Thirteen Fourteen Fifteen Sixteen Seventeen Eighteen"
                    .to_string(),
            ),
            com: Some("Normal catalog teaser body below a multi-word subject.".to_string()),
            replies: Some(42),
            images: Some(11),
            ..Default::default()
        },
        CatalogThread {
            no: 840_002,
            time: 1_715_840_200,
            sub: Some("Short Header".to_string()),
            com: Some("Neighbor card on the same grid row.".to_string()),
            replies: Some(8),
            images: Some(2),
            ..Default::default()
        },
    ];

    send_egui_catalog_loaded(&mut shell, cat_tab, Ok(vec![CatalogPage { page: 1, threads }]));

    let out = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );

    let card_0 = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 840_000),
    )
    .expect("catalog card 840000");
    let card_1 = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 840_001),
    )
    .expect("catalog card 840001");
    let card_2 = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 840_002),
    )
    .expect("catalog card 840002");

    for (no, rect) in [(840_000, card_0), (840_001, card_1), (840_002, card_2)] {
        assert!(
            rect.width() <= 187.5,
            "catalog card #{no} overflowed 186px fixed card width! got width={:.1} ({rect:?})",
            rect.width()
        );
    }

    // Collect every Shape::Text whose pos lies inside card_0 or card_1 and verify its Galley width
    // and clip_rect never overflow the card horizontally, and that the long unbroken header wraps!
    fn collect_text_shapes(
        clipped: &[egui::epaint::ClippedShape],
        out: &mut Vec<(egui::Rect, egui::epaint::TextShape)>,
    ) {
        fn walk(
            clip: egui::Rect,
            shape: &egui::epaint::Shape,
            out: &mut Vec<(egui::Rect, egui::epaint::TextShape)>,
        ) {
            match shape {
                egui::epaint::Shape::Text(ts) => out.push((clip, ts.clone())),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk(clip, s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in clipped {
            walk(cs.clip_rect, &cs.shape, out);
        }
    }

    let mut text_shapes = Vec::new();
    collect_text_shapes(&out.shapes, &mut text_shapes);

    let mut found_unbroken_header = false;
    for (clip, ts) in &text_shapes {
        let text_str = ts.galley.text();
        if text_str.starts_with("VeryLongUnbrokenCatalogPostHeader") {
            found_unbroken_header = true;
            assert!(
                ts.galley.size().x <= 170.5,
                "unbroken catalog header galley overflowed 170px inner width! galley_size={:?}, rows={}",
                ts.galley.size(),
                ts.galley.rows.len()
            );
            assert!(
                ts.galley.rows.len() >= 2,
                "long catalog post header must wrap onto >= 2 rows instead of staying on 1 overflowing row!"
            );
            assert!(
                clip.max.x <= card_0.max.x + 1.0,
                "catalog header clip_rect must be bounded by card_0! clip={clip:?}, card_0={card_0:?}"
            );
        }
        if text_str.starts_with("Catalog Header With Many Separate Words") {
            assert!(
                ts.galley.rows.len() <= 3,
                "verbose multi-word catalog header must cap height/rows with ellipsis instead of growing unboundedly (got {} rows)",
                ts.galley.rows.len()
            );
            assert!(
                ts.galley.size().x <= 170.5,
                "multi-word catalog header galley must fit within 170px (got {:?})",
                ts.galley.size()
            );
        }
    }
    assert!(
        found_unbroken_header,
        "expected catalog card #840000 header text shape in frame output"
    );
}

#[test]
fn test_egui_expanding_image_never_loses_selected_post_to_posts_above() {
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_expand_image_keeps_selected_post");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 760.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    // Default Tight mode with a realistic non-uniform 250-post thread:
    // - Posts 0..45 have rich multi-line comments + reply backlinks + images
    // - Posts 46..250 are mostly short 1-line replies (with post #48 having an expandable image)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Tight,
        )),
    );

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/850000");

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 95, image::Rgb([55, 115, 195]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };
    let full_png = {
        let img = image::RgbImage::from_pixel(1400, 1050, image::Rgb([90, 200, 140]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode full png");
        buf
    };

    let op_time = 1_715_850_000_u64;
    let posts: Vec<Post> = (0..250_u64)
        .map(|i| {
            let no = 850_000 + i;
            let has_img = i == 50 || (i < 45 && i % 3 == 0);
            let com = if i < 45 {
                let backlinks = (1..=12)
                    .map(|k| format!("&gt;&gt;{}", 850_000 + ((i + k) % 45)))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(
                    "{backlinks}<br>Post #{no} rich multi-paragraph discussion with several explicit \
                     line breaks<br>Line 2<br>Line 3<br>Line 4<br>Line 5<br>&gt;greentext line 6<br>Line 7"
                )
            } else {
                format!("Short reply #{no}")
            };
            Post {
                no,
                resto: if i == 0 { 0 } else { 850_000 },
                time: op_time + i,
                name: "Anonymous".to_string(),
                sub: (i < 45 && i % 2 == 0).then(|| format!("Detailed Section Topic #{no}")),
                com: Some(com),
                tim: has_img.then_some(1_715_850_000_000 + i),
                filename: has_img.then(|| format!("diagram_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(1400),
                h: has_img.then_some(1050),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(95),
                fsize: has_img.then_some(410_000),
                ..Default::default()
            }
        })
        .collect();

    let thread = Thread::new(posts.clone());
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 850_000, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, 850_000);
        let thumb_dir = tdir.join("thumbnails");
        let img_dir = tdir.join("images");
        std::fs::create_dir_all(&thumb_dir).expect("thumb_dir");
        std::fs::create_dir_all(&img_dir).expect("img_dir");
        for p in posts.iter().filter(|p| p.has_file()) {
            let tim = p.tim.expect("tim");
            std::fs::write(thumb_dir.join(format!("{tim}s.jpg")), &thumb_jpg).expect("thumb");
            std::fs::write(img_dir.join(format!("{tim}.png")), &full_png).expect("full");
        }
        store.invalidate_negative_caches();
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    shell.run_headless_frame(&ctx, frame_input());

    // Step down to post #850050 (`focused_idx == 50`) using `j` so #850050 sits at the bottom of
    // the viewport (the exact natural reading position when stepping down through a thread!).
    for _ in 0..50 {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key: egui::Key::J,
                    physical_key: Some(egui::Key::J),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, frame_input());
    }
    shell.run_headless_frame(&ctx, frame_input());

    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(50),
        "stepping down 50 times must focus post #850050 (idx 50)"
    );

    // Press `e` to expand #850050's tall 1200x980 image (which overflows the bottom of the viewport
    // and triggers ExpandedMedia scroll alignment!).
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::E,
                physical_key: Some(egui::Key::E),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );

    for pass in 0..5 {
        shell.run_headless_frame(&ctx, frame_input());
        let focused_after = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx());
        assert_eq!(
            focused_after,
            Some(50),
            "expanding image on selected post #850050 (idx 50) lost track of selection and jumped to {focused_after:?} on pass {pass}!"
        );
    }

    // Also nudge mouse wheel slightly (-36px) while #850050's expanded card is still filling the viewport:
    // #850050 is still visibly on screen so focus must stay on 50 instead of jumping to a post above!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(screen.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -36.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());
    let focused_after_nudge = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.focused_idx());
    assert_eq!(
        focused_after_nudge,
        Some(50),
        "small scroll nudge while expanded post #850050 is still on screen jumped selection to {focused_after_nudge:?}!"
    );

    // Collapse #850050 via `e`, explicitly focus #850050 via card click (so TabSession has
    // suppress_next_scroll_focus_clamp == false!), then click #850050's thumbnail to expand again!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::E,
                physical_key: Some(egui::Key::E),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());
    shell.run_headless_frame(&ctx, frame_input());

    let card_50_collapsed = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 850_050),
    )
    .expect("post #850050 mounted after collapse");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        egui::pos2(card_50_collapsed.max.x - 16.0, card_50_collapsed.min.y + 14.0),
        egui::PointerButton::Primary,
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(50)
    );

    // Click #850050 thumbnail to expand -> must NEVER jump selection to posts above!
    let card_50_for_thumb = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 850_050),
    )
    .expect("post #850050 before thumb click");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        egui::pos2(card_50_for_thumb.min.x + 60.0, card_50_for_thumb.min.y + 100.0),
        egui::PointerButton::Primary,
    );
    for pass in 0..5 {
        shell.run_headless_frame(&ctx, frame_input());
        let focused_click_exp = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx());
        assert_eq!(
            focused_click_exp,
            Some(50),
            "clicking thumbnail to expand #850050 jumped selection to {focused_click_exp:?} on pass {pass}!"
        );
    }
}

#[test]
fn test_egui_gallery_cards_layout_vertically_wrap_rows_and_fit_within_190px() {
    use scry_plugin_chan::model::session::ThreadViewMode;
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_gallery_cards_wrap_and_fit");
    let wide_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1060.0, 820.0));
    let narrow_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680.0, 820.0));

    let tab_id = open_url_and_settle(&mut shell, &ctx, wide_screen, "/g/thread/860000");

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 90, image::Rgb([70, 140, 210]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };

    let op_time = 1_715_860_000_u64;
    let posts: Vec<Post> = (0..8_u64)
        .map(|i| {
            let no = 860_000 + i;
            Post {
                no,
                resto: if i == 0 { 0 } else { 860_000 },
                time: op_time + i,
                name: if i % 2 == 0 {
                    "VeryLongAuthorDisplayNameExceedingGalleryHeaderWidth".to_string()
                } else {
                    "Anonymous".to_string()
                },
                spoiler: (i % 2 == 0).then_some(1),
                com: Some(format!("Gallery media post #{no}")),
                tim: Some(1_715_860_000_000 + i),
                filename: Some(format!(
                    "171586000{i}_extremely_long_unbroken_gallery_attachment_filename_without_spaces"
                )),
                ext: Some(if i % 3 == 0 {
                    ".webm".to_string()
                } else if i % 3 == 1 {
                    ".gif".to_string()
                } else {
                    ".png".to_string()
                }),
                w: Some(3840),
                h: Some(2160),
                tn_w: Some(125),
                tn_h: Some(90),
                fsize: Some(4_850_000),
                ..Default::default()
            }
        })
        .collect();

    let thread = Thread::new(posts.clone());
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 860_000, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, 860_000);
        let thumb_dir = tdir.join("thumbnails");
        let img_dir = tdir.join("images");
        std::fs::create_dir_all(&thumb_dir).expect("thumb_dir");
        std::fs::create_dir_all(&img_dir).expect("img_dir");
        for p in &posts {
            let tim = p.tim.expect("tim");
            std::fs::write(thumb_dir.join(format!("{tim}s.jpg")), &thumb_jpg).expect("thumb");
            if p.ext.as_deref() == Some(".png") {
                std::fs::write(img_dir.join(format!("{tim}.png")), &thumb_jpg).expect("local");
            }
        }
        store.invalidate_negative_caches();
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(
            ThreadViewMode::Gallery,
        )),
    );

    for scr in [wide_screen, narrow_screen] {
        let out = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(scr),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );
        let mut rects = Vec::new();
        for i in 0..8_u64 {
            let no = 860_000 + i;
            let r = scry_egui::card_rect_by_id(
                &ctx,
                scry_plugin_chan::egui_view::egui_gallery_card_id(tab_id, no),
            )
            .unwrap_or_else(|| panic!("expected gallery card rect for #{no}"));
            assert!(
                (r.width() - 190.0).abs() <= 1.5,
                "gallery card #{no} must be 190px wide (not overflowing horizontally!), got width={:.1} ({r:?})",
                r.width()
            );
            assert!(
                r.height() >= 150.0,
                "gallery card #{no} must stack header, thumbnail, badges, and filename vertically (got height={:.1}, {r:?})",
                r.height()
            );
            assert!(
                r.max.x <= scr.max.x + 1.0,
                "gallery card #{no} overflowed right edge of viewport! card={r:?}, screen={scr:?}"
            );
            rects.push(r);
        }
        let min_y = rects.iter().map(|r| r.min.y).fold(f32::INFINITY, f32::min);
        let max_y = rects
            .iter()
            .map(|r| r.min.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_y - min_y >= 140.0,
            "8 gallery cards must wrap across >= 2 grid rows at width {:.0}!",
            scr.width()
        );
        let _ = out;
    }
}

#[test]
fn test_egui_view_mode_switching_all_images_gallery_preserves_and_scrolls_to_selected_post() {
    use scry_plugin_chan::model::session::ThreadViewMode;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_view_mode_switching_selection");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1080.0, 800.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/870000");

    // 120 posts: every 5th post (0, 5, 10, ..., 115) has an image; others are multi-line text posts
    let posts: Vec<Post> = (0..120_u64)
        .map(|i| {
            let no = 870_000 + i;
            let has_img = i % 5 == 0;
            Post {
                no,
                resto: if i == 0 { 0 } else { 870_000 },
                time: 1_715_870_000 + i,
                name: "Anonymous".to_string(),
                com: Some(format!(
                    "Post #{no} multi-line comment body line 1 with wrapping text.<br>\
                     Line 2 for post #{no}.<br>\
                     Line 3 for post #{no}.<br>\
                     Line 4 for post #{no}."
                )),
                tim: has_img.then_some(1_715_870_000_000 + i),
                filename: has_img.then(|| format!("media_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(1280),
                h: has_img.then_some(800),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(80),
                fsize: has_img.then_some(220_000),
                ..Default::default()
            }
        })
        .collect();

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    shell.run_headless_frame(&ctx, frame_input());

    let switch_mode_and_settle =
        |shell: &mut BrowserShell, ctx: &egui::Context, mode: ThreadViewMode| {
            shell.send_plugin_message::<ChanPlugin>(
                CHAN_PLUGIN_ID,
                Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(mode)),
            );
            for _ in 0..6 {
                shell.run_headless_frame(ctx, frame_input());
            }
        };

    // 1. Focus image post #870085 (`idx = 85`, deep in the thread) in All Posts
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::PostFocused(85)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::SelectPostAndSwitchView {
            post_no: 870_085,
            mode: ThreadViewMode::All,
        }),
    );
    for _ in 0..6 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(85),
        "#870085 (idx 85) must be selected in All Posts"
    );

    // 2. Switch All -> ImagesOnly: selection MUST stay 85 (#870085) and scroll #870085 into view!
    switch_mode_and_settle(&mut shell, &ctx, ThreadViewMode::ImagesOnly);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(85),
        "switching All -> ImagesOnly must keep image post #870085 (idx 85) selected!"
    );
    assert!(
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 870_085))
            .is_some_and(|r| r.max.y > 40.0 && r.min.y < screen.max.y),
        "#870085 must be scrolled into viewport in ImagesOnly mode"
    );

    // 3. Switch ImagesOnly -> Gallery: selection MUST stay 85 (#870085) and scroll gallery to #870085!
    switch_mode_and_settle(&mut shell, &ctx, ThreadViewMode::Gallery);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(85),
        "switching ImagesOnly -> Gallery must keep #870085 (idx 85) selected!"
    );

    // 4. Switch Gallery -> All Posts (with SAME post #870085 still selected!):
    // Previously `pending_scroll_target == last_seen_scroll_target` dropped the alignment AND
    // `ImagesOnly`'s smaller scroll_y overwrote `focused_idx` via `Scrolled`!
    switch_mode_and_settle(&mut shell, &ctx, ThreadViewMode::All);
    let focused_back_in_all = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.focused_idx());
    assert_eq!(
        focused_back_in_all,
        Some(85),
        "switching Gallery -> All Posts lost selection #870085 (idx 85), got {focused_back_in_all:?}!"
    );
    assert!(
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 870_085))
            .is_some_and(|r| r.max.y > 40.0 && r.min.y < screen.max.y),
        "#870085 must be mounted and visible in viewport after switching back to All Posts!"
    );

    // 5. Switch All -> Gallery, scroll Gallery to bottom (so #870115 is in view while #870000 is scrolled off-screen),
    // then switch Gallery -> ImagesOnly -> All Posts: selection must update to a visible bottom gallery post, NOT stay stuck at top!
    switch_mode_and_settle(&mut shell, &ctx, ThreadViewMode::Gallery);
    // Focus #870000 at top first, then wheel-scroll Gallery to the very bottom
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(scry_plugin_chan::model::command::ChanCommand::NavigateTop),
    );
    for _ in 0..3 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    for _ in 0..5 {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(screen.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -1500.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ],
                ..Default::default()
            },
        );
    }
    shell.run_headless_frame(&ctx, frame_input());

    // Switch Gallery -> All Posts after scrolling Gallery to bottom
    switch_mode_and_settle(&mut shell, &ctx, ThreadViewMode::All);
    let focused_after_gallery_scroll = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.focused_idx())
        .unwrap_or(0);
    assert!(
        focused_after_gallery_scroll >= 60,
        "scrolling Gallery to bottom then switching to All Posts must clamp selection to the scrolled gallery region (got idx {focused_after_gallery_scroll})"
    );
}

#[test]
fn test_egui_toggle_all_inline_expand_and_contract_keeps_selected_post_in_view() {
    use scry_plugin_chan::model::session::ThreadViewMode;
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_toggle_all_media_expand_contract_selection");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1080.0, 800.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/880000");

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 95, image::Rgb([60, 125, 205]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };
    let full_png = {
        let img = image::RgbImage::from_pixel(1200, 950, image::Rgb([85, 195, 135]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode full png");
        buf
    };

    let op_time = 1_715_880_000_u64;
    let posts: Vec<Post> = (0..100_u64)
        .map(|i| {
            let no = 880_000 + i;
            let has_img = i % 2 == 0;
            Post {
                no,
                resto: if i == 0 { 0 } else { 880_000 },
                time: op_time + i,
                name: "Anonymous".to_string(),
                com: Some(format!(
                    "Post #{no} comment line 1.<br>Line 2 for #{no}.<br>Line 3 for #{no}."
                )),
                tim: has_img.then_some(1_715_880_000_000 + i),
                filename: has_img.then(|| format!("img_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(1200),
                h: has_img.then_some(950),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(95),
                fsize: has_img.then_some(340_000),
                ..Default::default()
            }
        })
        .collect();

    let thread = Thread::new(posts.clone());
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 880_000, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, 880_000);
        let thumb_dir = tdir.join("thumbnails");
        let img_dir = tdir.join("images");
        std::fs::create_dir_all(&thumb_dir).expect("thumb_dir");
        std::fs::create_dir_all(&img_dir).expect("img_dir");
        for p in posts.iter().filter(|p| p.has_file()) {
            let tim = p.tim.expect("tim");
            std::fs::write(thumb_dir.join(format!("{tim}s.jpg")), &thumb_jpg).expect("thumb");
            std::fs::write(img_dir.join(format!("{tim}.png")), &full_png).expect("full");
        }
        store.invalidate_negative_caches();
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    shell.run_headless_frame(&ctx, frame_input());

    let press_shift_e_and_settle = |shell: &mut BrowserShell, ctx: &egui::Context| {
        shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key: egui::Key::E,
                    physical_key: Some(egui::Key::E),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        shift: true,
                        ..Default::default()
                    },
                }],
                ..Default::default()
            },
        );
        for _ in 0..8 {
            shell.run_headless_frame(ctx, frame_input());
        }
    };

    // Case 1: Focus #880060, then step down 5 posts via `j` to text-only post #880065 (`idx = 65`)
    // so #880065 sits in the lower half of the viewport with multiple image posts in the overscan above!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::SelectPostAndSwitchView {
            post_no: 880_060,
            mode: ThreadViewMode::All,
        }),
    );
    for _ in 0..8 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    for _ in 0..5 {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key: egui::Key::J,
                    physical_key: Some(egui::Key::J),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, frame_input());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(65)
    );

    // Expand ALL media (`Shift+E`): verify all media actually expanded AND #880065's card_rect
    // stays visibly inside the screen viewport (not pushed off the bottom by overscan images)!
    press_shift_e_and_settle(&mut shell, &ctx);
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| !s.is_media_expansion_empty()),
        "Shift+E must expand all inline media"
    );
    let rect_65_after_expand_all = scry_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 880_065_u64)),
    );
    assert!(
        rect_65_after_expand_all
            .is_some_and(|r| r.min.y < screen.max.y - 40.0 && r.max.y > screen.min.y + 60.0),
        "expanding all media (`E`) pushed selected text post #880065 off-screen! card_rect={rect_65_after_expand_all:?}, screen={screen:?}"
    );
    // Two wheel nudges (so any one-shot clamp suppression is consumed!) must keep selection near 65!
    for _ in 0..2 {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(screen.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, 48.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, frame_input());
    }
    let focused_after_exp_all = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.focused_idx())
        .unwrap_or(0);
    assert!(
        (63..=67).contains(&focused_after_exp_all),
        "selected post #880065 (idx 65) was lost after expanding all media (`E`), jumped to idx {focused_after_exp_all}!"
    );

    // Case 2: Navigate to #880065 while ALL media is expanded (so scroll_y is at its true ~25,000px
    // expanded offset!), then press `Shift+E` to CONTRACT ALL media: #880065 MUST stay selected AND
    // visibly inside the screen viewport (never stranded at the bottom of the thread)!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::SelectPostAndSwitchView {
            post_no: 880_065,
            mode: ThreadViewMode::All,
        }),
    );
    for _ in 0..8 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    press_shift_e_and_settle(&mut shell, &ctx);
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.is_media_expansion_empty()),
        "second Shift+E must contract all inline media"
    );
    let rect_65_after_contract_all = scry_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 880_065_u64)),
    );
    assert!(
        rect_65_after_contract_all
            .is_some_and(|r| r.min.y < screen.max.y - 40.0 && r.max.y > screen.min.y + 60.0),
        "contracting all media (`E`) lost selected post #880065 off-screen! card_rect={rect_65_after_contract_all:?}, screen={screen:?}"
    );
    for _ in 0..2 {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(screen.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -32.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, frame_input());
    }
    let focused_after_con_all = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.focused_idx())
        .unwrap_or(0);
    assert!(
        (64..=67).contains(&focused_after_con_all),
        "selected post #880065 (idx 65) was lost after contracting all media (`E`), jumped to idx {focused_after_con_all}!"
    );

    // Case 3: Focus image post #880070 (`idx = 70`), expand all (`E`) and contract all (`E`)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::SelectPostAndSwitchView {
            post_no: 880_070,
            mode: ThreadViewMode::All,
        }),
    );
    for _ in 0..8 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    press_shift_e_and_settle(&mut shell, &ctx);
    let rect_70_exp = scry_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 880_070_u64)),
    );
    assert!(
        rect_70_exp.is_some_and(|r| r.min.y < screen.max.y - 40.0 && r.max.y > screen.min.y + 60.0),
        "expanding all media (`E`) pushed selected image post #880070 off-screen! card_rect={rect_70_exp:?}"
    );

    press_shift_e_and_settle(&mut shell, &ctx);
    let rect_70_con = scry_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 880_070_u64)),
    );
    assert!(
        rect_70_con.is_some_and(|r| r.min.y < screen.max.y - 40.0 && r.max.y > screen.min.y + 60.0),
        "contracting all media (`E`) lost selected image post #880070 off-screen! card_rect={rect_70_con:?}"
    );
}

#[test]
fn test_egui_expanding_all_media_never_pushes_zoomed_in_selected_post_out_of_view() {
    use scry_core::MediaExpansionMode;
    use scry_plugin_chan::model::session::ThreadViewMode;
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_expand_all_zoomed_in_selected_post");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1180.0, 780.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/885000");

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 94, image::Rgb([70, 130, 200]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };
    let hi_res_png = {
        let img = image::RgbImage::from_pixel(1800, 1400, image::Rgb([95, 205, 145]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode hi-res png");
        buf
    };

    // Build a 95-post thread in default `Tight` mode where posts 0..80 have multi-paragraph
    // comments + wide images (so expanded images push text down in Tight mode and headless
    // height estimation differs significantly from real laid-out heights!).
    let op_time = 1_715_885_000_u64;
    let posts: Vec<Post> = (0..95_u64)
        .map(|i| {
            let no = 885_000 + i;
            let has_img = i % 2 == 0;
            let body = (0..14)
                .map(|ln| {
                    format!(
                        "Post #{no} L{ln}: WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW WWWW"
                    )
                })
                .collect::<Vec<_>>()
                .join("<br>");
            Post {
                no,
                resto: if i == 0 { 0 } else { 885_000 },
                time: op_time + i,
                name: "Anonymous".to_string(),
                com: Some(body),
                tim: has_img.then_some(1_715_885_000_000 + i),
                filename: has_img.then(|| format!("hires_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(1800),
                h: has_img.then_some(1400),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(94),
                fsize: has_img.then_some(520_000),
                ..Default::default()
            }
        })
        .collect();

    let thread = Thread::new(posts.clone());
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 885_000, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, 885_000);
        let thumb_dir = tdir.join("thumbnails");
        let img_dir = tdir.join("images");
        std::fs::create_dir_all(&thumb_dir).expect("thumb_dir");
        std::fs::create_dir_all(&img_dir).expect("img_dir");
        for p in posts.iter().filter(|p| p.has_file()) {
            let tim = p.tim.expect("tim");
            std::fs::write(thumb_dir.join(format!("{tim}s.jpg")), &thumb_jpg).expect("thumb");
            std::fs::write(img_dir.join(format!("{tim}.png")), &hi_res_png).expect("full");
        }
        store.invalidate_negative_caches();
    }

    // Case 0: Full 95-post thread, select near-bottom image post #885092 (`idx = 92`), zoom it (`z`),
    // then press `Shift+E` (Expand All) while async `OriginalMediaDownloaded` arrives between Frame 1 and Frame 2!
    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread.clone()));
    shell.run_headless_frame(&ctx, frame_input());
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::SelectPostAndSwitchView {
            post_no: 885_092,
            mode: ThreadViewMode::All,
        }),
    );
    for _ in 0..8 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::Z,
                physical_key: Some(egui::Key::Z),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.run_headless_frame(&ctx, frame_input());
    }
    // Press `Shift+E` (Frame 1) -> sleep 12ms so `OriginalMediaDownloaded` arrives BEFORE Frame 2!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::E,
                physical_key: Some(egui::Key::E),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(12));
        shell.run_headless_frame(&ctx, frame_input());
    }
    let mounted_92 = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_mounted_range(tab_id))
        .expect("mounted range 92");
    let rect_92 = scry_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 885_092_u64)),
    );
    assert!(
        mounted_92.contains(&92)
            && rect_92.is_some_and(|r| r.min.y < screen.max.y - 60.0 && r.max.y > screen.min.y + 60.0),
        "Case 0: expanding all media (`E`) pushed zoomed-in selected post #885092 out of view! mounted={mounted_92:?}, card_rect={rect_92:?}, screen={screen:?}"
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.media_expansion_mode_at_path(&[885_092])),
        Some(MediaExpansionMode::FullResolution),
        "Case 0: Shift+E (Expand All) must preserve 1:1 zoom on selected post #885092"
    );

    // Case B: Full 95-post thread with wide glyphs (where headless height estimates undershoot real
    // laid-out heights by thousands of pixels!): select image post #885080 (`idx = 80`), zoom in (`z`),
    // then press `Shift+E` (Expand All) while async `OriginalMediaDownloaded` arrives BEFORE Frame 2!
    let tab_b = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/886000");
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::NumericInputChanged {
            field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
            value: "440".to_string(),
        }),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Fixed,
        )),
    );
    let posts_b: Vec<Post> = posts
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, mut p)| {
            p.no = 886_000 + (i as u64);
            p.resto = if i == 0 { 0 } else { 886_000 };
            p
        })
        .collect();
    let thread_b = Thread::new(posts_b.clone());
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 886_000, &thread_b)
            .expect("save thread_b");
        let tdir = store.resolve_thread_dir("g", op_time, 886_000);
        let thumb_dir = tdir.join("thumbnails");
        let img_dir = tdir.join("images");
        std::fs::create_dir_all(&thumb_dir).expect("thumb_dir");
        std::fs::create_dir_all(&img_dir).expect("img_dir");
        for p in posts_b.iter().filter(|p| p.has_file()) {
            let tim = p.tim.expect("tim");
            std::fs::write(thumb_dir.join(format!("{tim}s.jpg")), &thumb_jpg).expect("thumb");
            std::fs::write(img_dir.join(format!("{tim}.png")), &hi_res_png).expect("full");
        }
        store.invalidate_negative_caches();
    }
    send_egui_thread_loaded(&mut shell, tab_b, Ok(thread_b));
    shell.run_headless_frame(&ctx, frame_input());
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::SelectPostAndSwitchView {
            post_no: 886_080,
            mode: ThreadViewMode::All,
        }),
    );
    for _ in 0..8 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::Z,
                physical_key: Some(egui::Key::Z),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.run_headless_frame(&ctx, frame_input());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_b))
            .map(|s| s.media_expansion_mode_at_path(&[886_080])),
        Some(MediaExpansionMode::FullResolution),
        "selected post #886080 must be 1:1 zoomed before pressing Shift+E"
    );
    // Press `Shift+E` (Frame 1) -> sleep 12ms so `OriginalMediaDownloaded` arrives BEFORE Frame 2!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::E,
                physical_key: Some(egui::Key::E),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    // Frame 0 after `Shift+E`: `ScrollArea` clamp shift + unmounted walk leaves #80 temporarily at `76..79`!
    shell.run_headless_frame(&ctx, frame_input());
    // Now `OriginalMediaDownloaded` for #886080 arrives right after Frame 0 (realistic ~16ms async completion)!
    let full_disk_key = scry_core::MediaKey::Disk(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive()
            .resolve_thread_dir("g", op_time, 886_000)
            .join("images")
            .join(format!("{}.png", posts_b[80].tim.expect("tim"))),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::OriginalMediaDownloaded {
            tab_id: tab_b,
            post_no: 886_080,
            result: Ok(full_disk_key),
        },
    );
    for _ in 0..8 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    let mounted_80 = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_mounted_range(tab_b))
        .expect("mounted range 80");
    let rect_80 = scry_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_b, 886_080_u64)),
    );
    assert!(
        mounted_80.contains(&80)
            && rect_80.is_some_and(|r| r.min.y < screen.max.y - 60.0 && r.max.y > screen.min.y + 60.0),
        "Case B: expanding all media (`E`) pushed zoomed-in selected post #886080 out of view! mounted={mounted_80:?}, card_rect={rect_80:?}, screen={screen:?}"
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_b))
            .map(|s| s.focused_idx()),
        Some(80)
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_b))
            .map(|s| s.media_expansion_mode_at_path(&[886_080])),
        Some(MediaExpansionMode::FullResolution),
        "Case B: Shift+E (Expand All) must preserve 1:1 zoom on the already-zoomed selected post #886080"
    );
}

#[test]
fn test_egui_scrollbar_drag_hold_still_never_flashes_between_scroll_positions() {
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_scrollbar_hold_still_no_flash");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1080.0, 800.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/890000");

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 95, image::Rgb([60, 125, 205]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };
    let full_png = {
        let img = image::RgbImage::from_pixel(1200, 950, image::Rgb([85, 195, 135]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode full png");
        buf
    };

    let op_time = 1_715_890_000_u64;
    let posts: Vec<Post> = (0..100_u64)
        .map(|i| {
            let no = 890_000 + i;
            let has_img = i % 2 == 0;
            Post {
                no,
                resto: if i == 0 { 0 } else { 890_000 },
                time: op_time + i,
                name: "Anonymous".to_string(),
                com: Some(format!("Post #{no} comment line 1.<br>Line 2.")),
                tim: has_img.then_some(1_715_890_000_000 + i),
                filename: has_img.then(|| format!("sb_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(1200),
                h: has_img.then_some(950),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(95),
                fsize: has_img.then_some(240_000),
                ..Default::default()
            }
        })
        .collect();

    let thread = Thread::new(posts.clone());
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 890_000, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, 890_000);
        let thumb_dir = tdir.join("thumbnails");
        let img_dir = tdir.join("images");
        std::fs::create_dir_all(&thumb_dir).expect("thumb_dir");
        std::fs::create_dir_all(&img_dir).expect("img_dir");
        for p in posts.iter().filter(|p| p.has_file()) {
            let tim = p.tim.expect("tim");
            std::fs::write(thumb_dir.join(format!("{tim}s.jpg")), &thumb_jpg).expect("thumb");
            std::fs::write(img_dir.join(format!("{tim}.png")), &full_png).expect("full");
        }
        store.invalidate_negative_caches();
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    shell.run_headless_frame(&ctx, frame_input());

    // Expand all media (`Shift+E`) so cards are tall (~400px average) and settle at top
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::E,
                physical_key: Some(egui::Key::E),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    for _ in 0..6 {
        shell.run_headless_frame(&ctx, frame_input());
    }

    // Hover over the vertical scrollbar thumb (`x = 1072.0, y = 58.0`), then press and drag!
    let bar_x = screen.max.x - 8.0;
    let grab_pos = egui::pos2(bar_x, 95.0);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerMoved(grab_pos)],
            ..Default::default()
        },
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerButton {
                pos: grab_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );

    // Sweep fine `0.5px` stationary hold positions along the upper-middle scrollbar track (`y = 240..330`),
    // holding the mouse completely still at each position and asserting zero frame-to-frame oscillation!
    let mut max_reached_idx = 0usize;
    for step in 0..160 {
        let hold_y = 240.0 + (step as f32) * 0.5;
        let hold_pos = egui::pos2(bar_x, hold_y);
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::PointerMoved(hold_pos)],
                ..Default::default()
            },
        );
        let mut held_states: Vec<(std::ops::Range<usize>, i32)> = Vec::new();
        for _ in 0..8 {
            shell.run_headless_frame(&ctx, frame_input());
            let mr = shell
                .router()
                .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
                .and_then(|v| v.post_stream_mounted_range(tab_id))
                .unwrap_or(0..0);
            max_reached_idx = max_reached_idx.max(mr.end);
            let top_y = scry_egui::card_rect_by_id(
                &ctx,
                egui::Id::unique(("chan_egui_post_card", tab_id, 890_000 + (mr.start as u64))),
            )
            .map_or(0, |r| r.min.y.round() as i32);
            held_states.push((mr, top_y));
        }
        let steady = &held_states[3..];
        let first = &steady[0];
        assert!(
            steady.iter().all(|s| s.0 == first.0 && (s.1 - first.1).abs() <= 1),
            "holding scrollbar still at y={hold_y} flashed rapidly between two scroll positions! states={held_states:?}"
        );
    }
    assert!(
        max_reached_idx >= 20,
        "scrollbar drag test must actually scroll the thread (got max_reached_idx={max_reached_idx})"
    );
}

#[test]
fn test_egui_expanded_original_never_flashes_back_to_thumbnail_after_loading() {
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    fn painted_user_textures_in_rect(
        ctx: &egui::Context,
        shapes: Vec<egui::epaint::ClippedShape>,
        target_rect: egui::Rect,
    ) -> Vec<egui::TextureId> {
        let prims = ctx.tessellate(shapes, 1.0);
        let mut ids = Vec::new();
        for p in prims {
            if let egui::epaint::Primitive::Mesh(mesh) = p.primitive
                && mesh.texture_id != egui::TextureId::default()
                && mesh.calc_bounds().intersects(target_rect)
                && !ids.contains(&mesh.texture_id)
            {
                ids.push(mesh.texture_id);
            }
        }
        ids
    }

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_original_never_flashes_back_to_thumb");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1180.0, 820.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/910000");
    let op_time = 1_710_910_000_u64;
    let tim = 1_710_910_000_111_u64;
    let thread = Thread {
        posts: vec![Post {
            no: 910_000,
            resto: 0,
            time: op_time,
            name: "Anonymous".to_string(),
            sub: Some("Zero Post-Load Thumbnail Flash".to_string()),
            com: Some("OP attachment post".to_string()),
            tim: Some(tim),
            filename: Some("diagram".to_string()),
            ext: Some(".png".to_string()),
            fsize: Some(96_000),
            w: Some(800),
            h: Some(600),
            tn_w: Some(125),
            tn_h: Some(94),
            ..Default::default()
        }],
        ..Default::default()
    };

    {
        let store = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive()
            .clone();
        store
            .save_thread("g", 910_000, &thread)
            .expect("save thread");
        let thread_dir = store.thread_dir("g", op_time, 910_000);
        let thumbs_dir = store.thread_thumbnails_dir("g", op_time, 910_000);

        let mut thumb_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(125, 94, Rgba([60, 120, 230, 255])))
            .write_to(&mut Cursor::new(&mut thumb_bytes), ImageFormat::Png)
            .expect("encode thumb");
        store
            .write_media_file(&thumbs_dir.join(format!("{tim}s.jpg")), &thumb_bytes)
            .expect("write thumb");

        let mut full_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(800, 600, Rgba([40, 210, 110, 255])))
            .write_to(&mut Cursor::new(&mut full_bytes), ImageFormat::Png)
            .expect("encode full");
        store
            .write_media_file(&thread_dir.join(format!("{tim}.png")), &full_bytes)
            .expect("write full");
        store.invalidate_negative_caches();
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));

    // 1. Warm thumbnail texture in collapsed state
    let mut thumb_tex_id = None;
    for _ in 0..30 {
        let out = shell.run_headless_frame(&ctx, frame_input());
        if let Some(card_rect) =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 910_000))
        {
            let ids = painted_user_textures_in_rect(&ctx, out.shapes, card_rect);
            if let Some(&tid) = ids.first() {
                thumb_tex_id = Some(tid);
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let thumb_tex_id = thumb_tex_id.expect("thumbnail texture must load");

    // 2. Expand `#910000` (`e`), wait until `full_tex_id` (`!= thumb_tex_id`) is painted, and verify
    //    subsequent frames NEVER revert back to `thumb_tex_id` once `full_tex_id` has appeared!
    let press_key = |shell: &mut BrowserShell, key: egui::Key| {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
    };

    press_key(&mut shell, egui::Key::E);
    let mut full_tex_id = None;
    for frame_idx in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let out = shell.run_headless_frame(&ctx, frame_input());
        let card_rect = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 910_000),
        )
        .expect("card rect");
        let ids = painted_user_textures_in_rect(&ctx, out.shapes, card_rect);
        assert!(
            !ids.is_empty(),
            "frame {frame_idx}: expanded post must never paint blank"
        );
        if let Some(expected_full) = full_tex_id {
            assert_eq!(
                ids[0], expected_full,
                "frame {frame_idx}: expanded image flashed back from loaded original ({expected_full:?}) to thumbnail ({:?})!",
                ids[0]
            );
        } else if ids[0] != thumb_tex_id {
            full_tex_id = Some(ids[0]);
        }
    }
    let full_tex_id = full_tex_id.expect("original full-res texture must load");

    // 3. Collapse (`e`) and re-expand (`e`), and toggle `1:1` zoom (`z`): because `full_tex_id` is
    //    already loaded, EVERY expanded frame must stay on `full_tex_id` and NEVER flash `thumb_tex_id`!
    press_key(&mut shell, egui::Key::E);
    let _ = shell.run_headless_frame(&ctx, frame_input());

    press_key(&mut shell, egui::Key::E);
    for pass in 0..15 {
        std::thread::sleep(std::time::Duration::from_millis(3));
        let out = shell.run_headless_frame(&ctx, frame_input());
        let card_rect = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 910_000),
        )
        .expect("card rect on re-expand");
        let ids = painted_user_textures_in_rect(&ctx, out.shapes, card_rect);
        assert_eq!(
            ids.first().copied(),
            Some(full_tex_id),
            "re-expand pass {pass} flashed thumbnail ({ids:?}) over already-loaded original ({full_tex_id:?})!"
        );
    }

    press_key(&mut shell, egui::Key::Z);
    for pass in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(3));
        let out = shell.run_headless_frame(&ctx, frame_input());
        let card_rect = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 910_000),
        )
        .expect("card rect on zoom");
        let ids = painted_user_textures_in_rect(&ctx, out.shapes, card_rect);
        assert_eq!(
            ids.first().copied(),
            Some(full_tex_id),
            "zoom pass {pass} flashed thumbnail ({ids:?}) over already-loaded original ({full_tex_id:?})!"
        );
    }
}

#[test]
fn test_egui_tight_layout_keeps_post_headers_on_single_row_when_viewport_permits() {
    use scry_core::ShellCommand;
    use scry_plugin_chan::core::{BoardMessage, PostStreamMessage, SettingsMessage};
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::QuoteTarget;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_tight_single_row_headers_short_posts");
    let wide_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 950.0));
    let settle_on = |shell: &mut BrowserShell, ctx: &egui::Context, rect: egui::Rect| {
        for _ in 0..4 {
            shell.run_headless_frame(
                ctx,
                egui::RawInput {
                    screen_rect: Some(rect),
                    predicted_dt: 0.016,
                    ..Default::default()
                },
            );
        }
    };

    let wid = shell.workspace().focused_id().expect("wid");

    // Open a container tab first, then open `/g/thread/920000` inside it so we test both Thread and Merged Container views
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let container_tab = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_tab");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    let thread_tab = open_url_and_settle(&mut shell, &ctx, wide_screen, "/g/thread/920000");

    let posts = vec![
        // 1. OP with Sticky + OP badge + Flag + Tripcode + Timestamp + 2-char comment "ok"
        Post {
            no: 920_000,
            resto: 0,
            sticky: Some(1),
            time: 1_700_000_100,
            now: Some("11/14/26(Sat)18:30:32".to_string()),
            name: "Anonymous".to_string(),
            trip: Some("!Ep8pui8Vw2".to_string()),
            country: Some("US".to_string()),
            country_name: Some("United States".to_string()),
            com: Some("ok".to_string()),
            ..Default::default()
        },
        // 2. Reply marked (You) with right-aligned `🗑` delete button + Flag + Timestamp + 1-char comment "k"
        Post {
            no: 920_001,
            resto: 920_000,
            time: 1_700_000_101,
            now: Some("11/14/26(Sat)18:31:05".to_string()),
            name: "Anonymous".to_string(),
            country: Some("JP".to_string()),
            com: Some("k".to_string()),
            ..Default::default()
        },
        // 3. Reply quoting (You) ("↩ (You)") + MATCH highlight + short comment
        Post {
            no: 920_002,
            resto: 920_000,
            time: 1_700_000_102,
            now: Some("11/14/26(Sat)18:32:10".to_string()),
            name: "Anonymous".to_string(),
            com: Some(
                "<a href=\"#p920001\" class=\"quotelink\">&gt;&gt;920001</a> needle".to_string(),
            ),
            ..Default::default()
        },
        // 4. Plain reply with checkbox + #no + Anonymous + Timestamp + 1-char comment "?"
        Post {
            no: 920_003,
            resto: 920_000,
            time: 1_700_000_103,
            now: Some("11/14/26(Sat)18:33:44".to_string()),
            name: "Anonymous".to_string(),
            com: Some("?".to_string()),
            ..Default::default()
        },
    ];
    let thread = Thread::new(posts.clone());

    send_egui_thread_loaded(&mut shell, thread_tab, Ok(thread));
    // Mark #920001 as (You), nest #920001 inside #920002, and enable in-page search highlight (`/` -> "needle" -> Enter -> Esc)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::TogglePostYou(920_001)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![920_002],
            target: QuoteTarget::Local(920_001),
        }),
    );
    shell.execute_shell_command(Some(wid), ShellCommand::OpenSearch);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(wide_screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::Text("needle".to_string()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: Some(egui::Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    let post_nos = [920_000_u64, 920_001, 920_002, 920_003];
    let measure_posts = |shell: &mut BrowserShell,
                         ctx: &egui::Context,
                         tid: scry_core::TabId,
                         rect: egui::Rect|
     -> Vec<(u64, egui::Rect)> {
        settle_on(shell, ctx, rect);
        post_nos
            .iter()
            .map(|&no| {
                let r =
                    scry_egui::card_rect_by_id(ctx, scry_plugin_chan::egui_view::egui_post_card_id(tid, no))
                        .unwrap_or_else(|| panic!("missing card_rect for post #{no}"));
                (no, r)
            })
            .collect()
    };

    // Baseline single-row heights in Expand mode on 1400px window
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Expand,
        )),
    );
    let expand_rects = measure_posts(&mut shell, &ctx, thread_tab, wide_screen);
    let expand_nested_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(thread_tab, &[920_002, 920_001]),
    )
    .expect("nested reply card rect in Expand mode");

    // 1. Tight(0 = Unlimited) and Tight(500 = Default) and Tight(260 = Narrow Cap) on 1400px window:
    // Every post header (and nested reply header) MUST remain on ONE single row (identical height to Expand)!
    for cap_str in ["0", "500", "260"] {
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::Settings(SettingsMessage::PostCardWidthModeSelected(
                PostCardWidthMode::Tight,
            )),
        );
        if cap_str == "0" {
            shell.send_plugin_message::<ChanPlugin>(
                CHAN_PLUGIN_ID,
                Message::Settings(SettingsMessage::SetNumericZero(
                    scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
                )),
            );
        } else {
            shell.send_plugin_message::<ChanPlugin>(
                CHAN_PLUGIN_ID,
                Message::Settings(SettingsMessage::NumericInputChanged {
                    field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
                    value: cap_str.to_string(),
                }),
            );
        }
        let tight_rects = measure_posts(&mut shell, &ctx, thread_tab, wide_screen);
        for ((no, r_exp), (_, r_tight)) in expand_rects.iter().zip(tight_rects.iter()) {
            assert!(
                r_tight.width() < r_exp.width() - 350.0,
                "Post #{no} in Tight({cap_str}) should hug its header ({:.1}px << Expand {:.1}px)",
                r_tight.width(),
                r_exp.width()
            );
            assert!(
                (r_tight.height() - r_exp.height()).abs() <= 1.0,
                "Post #{no} header wrapped onto a second row in Tight({cap_str})! Expected single-row height {:.1}px, got {:.1}px (card width {:.1}px)",
                r_exp.height(),
                r_tight.height(),
                r_tight.width()
            );
        }
        let tight_nested_rect = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_nested_post_card_id(thread_tab, &[920_002, 920_001]),
        )
        .expect("nested reply card rect in Tight mode");
        assert!(
            (tight_nested_rect.height() - expand_nested_rect.height()).abs() <= 1.0,
            "Nested reply card header wrapped in Tight({cap_str})! Expected {:.1}px, got {:.1}px (width {:.1}px)",
            expand_nested_rect.height(),
            tight_nested_rect.height(),
            tight_nested_rect.width()
        );
    }

    // Focusing each post (which switches border_width from 1.0px to 2.0px) must NEVER cause its header to wrap!
    for focus_i in 0..post_nos.len() {
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::PostStream(PostStreamMessage::PostFocused(focus_i)),
        );
        let tight_rects = measure_posts(&mut shell, &ctx, thread_tab, wide_screen);
        let (no, r_tight) = tight_rects[focus_i];
        let r_exp = expand_rects[focus_i].1;
        // Focusing an unfocused card switches its outer Frame stroke from 1.0px to 2.0px (+2.0px total height),
        // while wrapping a header onto a second row adds +22..26px.
        assert!(
            (r_tight.height() - r_exp.height()).abs() <= 2.5,
            "Focusing post #{no} (2px focus border) caused its header to wrap in Tight mode! Expected ~{:.1}px, got {:.1}px",
            r_exp.height(),
            r_tight.height()
        );
    }

    // 2. Merged Container view (adds leading `/g/#920000` button) at 1.3x global egui UI scale (`zoom_factor`)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::SetNumericZero(
            scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
        )),
    );
    for _ in 0..3 {
        shell.execute_shell_command(Some(wid), ShellCommand::IncreaseUiScale);
    }
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_tab)
    );
    shell.execute_shell_command(Some(wid), ShellCommand::OpenSearch);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(wide_screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::Text("needle".to_string()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: Some(egui::Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Expand,
        )),
    );
    let container_exp = measure_posts(&mut shell, &ctx, container_tab, wide_screen);
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Tight,
        )),
    );
    let container_tight = measure_posts(&mut shell, &ctx, container_tab, wide_screen);
    for ((no, r_exp), (_, r_tight)) in container_exp.iter().zip(container_tight.iter()) {
        assert!(
            (r_tight.height() - r_exp.height()).abs() <= 1.0,
            "Container post #{no} at 1.3x UI scale wrapped header in Tight mode! Expected {:.1}px, got {:.1}px (width {:.1}px)",
            r_exp.height(),
            r_tight.height(),
            r_tight.width()
        );
    }

    // 3. Narrow viewport (320px window with sidebar hidden) on `thread_tab` BEFORE opening extra tabs:
    // Switch back to child `thread_tab` via SelectNextTab, hide sidebar, and verify Tight mode wraps cleanly without overflowing!
    shell.execute_shell_command(Some(wid), ShellCommand::ResetUiScale);
    shell.execute_shell_command(Some(wid), ShellCommand::SelectNextTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(thread_tab)
    );
    shell.execute_shell_command(Some(wid), ShellCommand::ToggleSidebar);
    let narrow_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240.0, 950.0));
    let narrow_rects = measure_posts(&mut shell, &ctx, thread_tab, narrow_screen);
    for ((no, r_exp), (_, r_narrow)) in expand_rects.iter().zip(narrow_rects.iter()) {
        assert!(
            r_narrow.width() <= 240.0,
            "Post #{no} in Tight mode on 240px window must not overflow viewport, got {:.1}px",
            r_narrow.width()
        );
        assert!(
            r_narrow.height() > r_exp.height() + 8.0,
            "Post #{no} header should wrap cleanly when viewport is genuinely too narrow (240px), got {:.1}px vs single-row {:.1}px",
            r_narrow.height(),
            r_exp.height()
        );
    }
    shell.execute_shell_command(Some(wid), ShellCommand::ToggleSidebar);

    // 4. Board view sticky OP + preview reply with short comments in Tight mode
    let board_tab = open_url_and_settle(&mut shell, &ctx, wide_screen, "/g/");
    send_egui_board_loaded(&mut shell, board_tab, Ok(IndexPage {
                threads: vec![PageThread {
                    posts: vec![posts[0].clone(), posts[1].clone()],
                    ..Default::default()
                }],
            }));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Board(BoardMessage::TogglePostYou(920_000)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Expand,
        )),
    );
    settle_on(&mut shell, &ctx, wide_screen);
    let board_op_exp = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_board_thread_card_id(board_tab, 920_000),
    )
    .expect("board OP rect in Expand");
    let board_reply_exp = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(board_tab, &[920_000, 920_001]),
    )
    .expect("board preview reply rect in Expand");

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Tight,
        )),
    );
    settle_on(&mut shell, &ctx, wide_screen);
    let board_op_tight = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_board_thread_card_id(board_tab, 920_000),
    )
    .expect("board OP rect in Tight");
    let board_reply_tight = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(board_tab, &[920_000, 920_001]),
    )
    .expect("board preview reply rect in Tight");
    assert!(
        (board_op_tight.height() - board_op_exp.height()).abs() <= 1.0,
        "Board sticky OP card header wrapped in Tight mode! Expected {:.1}px, got {:.1}px (width {:.1}px)",
        board_op_exp.height(),
        board_op_tight.height(),
        board_op_tight.width()
    );
    assert!(
        (board_reply_tight.height() - board_reply_exp.height()).abs() <= 1.0,
        "Board preview reply header wrapped in Tight mode! Expected {:.1}px, got {:.1}px (width {:.1}px)",
        board_reply_exp.height(),
        board_reply_tight.height(),
        board_reply_tight.width()
    );
}

#[test]
fn test_egui_post_selection_includes_post_number_skips_replies_label_and_post_font_size_updates_stream_heights()
{
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_post_select_and_pt_heights");
    scry_egui::install_scry_fonts(&ctx);
    shell.install_loaders(&ctx);

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280.0, 860.0));
    let base_raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let settle_frames = |shell: &mut BrowserShell, ctx: &egui::Context| {
        for _ in 0..3 {
            let _ = shell.run_headless_frame(ctx, base_raw());
        }
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/550001");

    let mut posts = vec![
        Post {
            no: 550_001,
            resto: 0,
            sub: Some("Selection Subject".to_string()),
            name: "Anonymous".to_string(),
            now: Some("11/20/26(Fri)04:15:00".to_string()),
            com: Some("Multi-line selectable body line one.<br>Line two of OP comment.".to_string()),
            ..Default::default()
        },
        Post {
            no: 550_002,
            resto: 550_001,
            name: "Anonymous".to_string(),
            now: Some("11/20/26(Fri)04:16:00".to_string()),
            com: Some("<a href=\"#p550001\" class=\"quotelink\">&gt;&gt;550001</a> Quoted reply".to_string()),
            ..Default::default()
        },
    ];
    for i in 3..=110 {
        posts.push(Post {
            no: 550_000 + i,
            resto: 550_001,
            name: "Anonymous".to_string(),
            com: Some(
                " filler word filler word filler word filler word filler word filler word filler word filler word filler word filler word"
                    .to_string(),
            ),
            ..Default::default()
        });
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    settle_frames(&mut shell, &ctx);

    let op_card_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 550_001),
    )
    .expect("OP card rect");
    let num_rect: egui::Rect = ctx
        .data(|d| {
            d.get_temp(scry_plugin_chan::egui_view::egui_post_number_id(
                Some(tab_id),
                550_001,
                false,
            ))
        })
        .expect("OP #post_no rect");

    // 1. Drag-select from before `#550001` in the header down through the Replies row and comment body, then Copy!
    let drag_start = egui::Pos2::new(num_rect.min.x - 2.0, num_rect.center().y);
    let drag_end = egui::Pos2::new(op_card_rect.max.x - 16.0, op_card_rect.max.y - 4.0);

    let mut down = base_raw();
    down.events.push(egui::Event::PointerMoved(drag_start));
    down.events.push(egui::Event::PointerButton {
        pos: drag_start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, down);

    let mut drag_mid = base_raw();
    drag_mid.events.push(egui::Event::PointerMoved(drag_end));
    let _ = shell.run_headless_frame(&ctx, drag_mid);

    let mut up_and_copy = base_raw();
    up_and_copy.events.push(egui::Event::PointerButton {
        pos: drag_end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    up_and_copy.events.push(egui::Event::Copy);
    let copy_out = shell.run_headless_frame(&ctx, up_and_copy);

    let copied_text = copy_out
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            egui::OutputCommand::CopyText(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default();

    assert!(
        copied_text.contains("#550001"),
        "Drag-selecting across a post must include post number '#550001', got: {copied_text:?}"
    );
    assert!(
        copied_text.contains("Multi-line selectable body line one."),
        "Drag-selecting across a post must include comment body, got: {copied_text:?}"
    );
    assert!(
        !copied_text.contains("Replies:"),
        "Drag-selecting across a post must skip 'Replies:' label, got: {copied_text:?}"
    );

    // 2. Single-clicking `#550001` still opens Quick Reply and inserts `>>550001`
    let click_pos = num_rect.center();
    let mut click_down = base_raw();
    click_down.events.push(egui::Event::PointerMoved(click_pos));
    click_down.events.push(egui::Event::PointerButton {
        pos: click_pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, click_down);
    let mut click_up = base_raw();
    click_up.events.push(egui::Event::PointerButton {
        pos: click_pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, click_up);

    let draft_com = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().comment.clone())
        .unwrap_or_default();
    assert!(
        draft_com.contains(">>550001"),
        "Clicking selectable #post_no label must still quote >>550001, got: {draft_com:?}"
    );

    // 3. Changing `Post Font Size` (`13pt -> 22pt`) invalidates virtual stream heights immediately
    let h_13pt = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 550_001),
    )
    .expect("OP card 13pt")
    .height();
    let content_h_13pt = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.content_height())
        .unwrap_or(0.0);

    for _ in 0..9 {
        shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
            scry_runtime::ShellSettingsMessage::IncreasePostFontSize,
            false,
        ));
    }
    settle_frames(&mut shell, &ctx);

    let h_22pt = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 550_001),
    )
    .expect("OP card 22pt")
    .height();
    let content_h_22pt = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.content_height())
        .unwrap_or(0.0);
    assert!(
        h_22pt > h_13pt + 12.0 && content_h_22pt > content_h_13pt + 400.0,
        "Increasing Post Font Size from 13pt to 22pt must invalidate VirtualList and grow card ({h_13pt:.1} -> {h_22pt:.1}) & stream height ({content_h_13pt:.1} -> {content_h_22pt:.1})"
    );
}

#[test]
fn test_egui_post_header_and_filename_compact_spacing_on_you_and_search_match_posts() {
    use scry_core::ShellCommand;
    use scry_plugin_chan::core::{PostStreamMessage, SettingsMessage};
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_compact_header_filename_you_match");
    let wid = shell.workspace().focused_id().expect("primary window");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 950.0));
    let base_raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let settle = |shell: &mut BrowserShell, ctx: &egui::Context| {
        for _ in 0..4 {
            let _ = shell.run_headless_frame(ctx, base_raw());
        }
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/960000");

    let make_file_post = |no: u64, resto: u64, com: &str| Post {
        no,
        resto,
        now: Some("11/20/26(Fri)04:44:26".to_string()),
        name: "Anonymous".to_string(),
        com: Some(com.to_string()),
        tim: Some(1_760_000_000_000 + no),
        filename: Some("sample_wallpaper".to_string()),
        ext: Some(".png".to_string()),
        fsize: Some(245_760),
        w: Some(1920),
        h: Some(1080),
        tn_w: Some(120),
        tn_h: Some(90),
        ..Default::default()
    };

    let posts = vec![
        make_file_post(960_000, 0, "Short body text."),
        make_file_post(960_001, 960_000, "Short body text."),
        make_file_post(960_002, 960_000, "Short needle text."),
        make_file_post(960_003, 960_000, "Short needle text."),
    ];

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    // Mark #960001 and #960003 as `(You)` (adds `(You)` pill + right-side `🗑` delete button + 2px border)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::TogglePostYou(960_001)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::TogglePostYou(960_003)),
    );

    // Activate search highlight for `"needle"` (marks #960002 and #960003 as `MATCH` + 2px border)
    shell.execute_shell_command(Some(wid), ShellCommand::OpenSearch);
    let _ = shell.run_headless_frame(&ctx, base_raw());
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::Text("needle".to_string()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: Some(egui::Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);
    // Focus OP #960000 so we compare unfocused/focused/You/Match cleanly; move focus to a non-target or check all 4
    // Let's add a 5th focus sink or just note OP #960000 is focused (2px border) unless we focus #960000:
    // Actually when search submitted `"needle"`, focus moved to #960002 (`MATCH`), leaving #960000 unfocused (1px border)!
    settle(&mut shell, &ctx);

    for mode in [PostCardWidthMode::Tight, PostCardWidthMode::Expand] {
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::Settings(SettingsMessage::PostCardWidthModeSelected(mode)),
        );
        settle(&mut shell, &ctx);

        let r_plain =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 960_000))
                .expect("plain post #960000");
        let r_you =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 960_001))
                .expect("(You) post #960001");
        let r_match =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 960_002))
                .expect("MATCH post #960002");
        let r_you_match =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 960_003))
                .expect("(You)+MATCH post #960003");

        // Thumbnail is 200x150 (scaled from 120x90 to max_thumb_box=200 -> 200x150).
        // Header (~16px) + 1px + file_info (~14px) + 6px + 150px thumb + 16px v_pad + border (2..4px) ~= 205px!
        // Previously `(You)` posts inflated header to 48px (+32px bloat -> ~246px) and `MATCH` wrapped/bloated!
        assert!(
            r_plain.height() <= 214.0,
            "Plain post with filename has excessive vertical header/filename spacing in {mode:?}: height={:.1}px",
            r_plain.height()
        );
        for (label, r) in [
            ("(You)", r_you),
            ("MATCH", r_match),
            ("(You)+MATCH", r_you_match),
        ] {
            // Only difference allowed vs unfocused plain post is 2px vs 1px outer border (+2px total height)
            assert!(
                (r.height() - r_plain.height()).abs() <= 3.0,
                "{label} post in {mode:?} inflated header/filename spacing! plain={:.1}px vs {label}={:.1}px (width={:.1}px)",
                r_plain.height(),
                r.height(),
                r.width()
            );
        }
    }
}

#[test]
fn test_egui_comment_galleys_never_corrupt_atlas_uvs_across_scaling_and_style_updates() {
    use scry_core::ShellCommand;
    use scry_runtime::{SettingsEvent, ShellSettingsMessage};
    use scry_plugin_chan::egui_view::rich_comment::{RenderedCommentInspection, build_comment_layout_job};

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_comment_galley_uv_corruption_repro");
    let wid = shell.workspace().focused_id().expect("primary window");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/110389700");

    let posts = vec![
        Post {
            no: 110_389_700,
            resto: 0,
            now: Some("11/20/26(Fri)17:55:00".to_string()),
            name: "Anonymous".to_string(),
            com: Some("Opening thread post with standard prose.".to_string()),
            ..Default::default()
        },
        Post {
            no: 110_389_708,
            resto: 110_389_700,
            now: Some("11/20/26(Fri)17:57:24".to_string()),
            name: "Anonymous".to_string(),
            com: Some(
                "<a href=\"#p110389700\" class=\"quotelink\">&gt;&gt;110389700</a><br>\
                 <span class=\"quote\">&gt;first greentext line of reply</span><br>\
                 <span class=\"quote\">&gt;second greentext line with more letters abcdefghijklmnop</span><br>\
                 <span class=\"quote\">&gt;third greentext line testing glyph atlas uv stability</span>"
                    .to_string(),
            ),
            ..Default::default()
        },
    ];

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    let _ = shell.run_headless_frame(&ctx, raw());
    let _ = shell.run_headless_frame(&ctx, raw());

    let check_uvs = |ctx: &egui::Context, stage: &str| {
        let atlas_img = ctx.fonts(|f| f.image());
        let cid = scry_plugin_chan::egui_view::egui_post_comment_id(tab_id, &[110_389_708]);
        let inspected: RenderedCommentInspection = ctx
            .data(|d| d.get_temp(cid))
            .unwrap_or_else(|| panic!("[{stage}] missing RenderedCommentInspection"));
        let cached_galley = &inspected.galley;
        let palette = scry_egui::DARK_PALETTE;
        let (fresh_job, _) = build_comment_layout_job(
            cached_galley.text(),
            cached_galley.job.wrap.max_width,
            cached_galley
                .job
                .sections
                .first()
                .map_or(13.0, |s| s.format.font_id.size),
            palette.text_primary,
            &palette,
        );
        let fresh_galley = ctx.fonts_mut(|f| f.layout_job(fresh_job));
        for (row_i, (c_row, f_row)) in cached_galley
            .rows
            .iter()
            .zip(fresh_galley.rows.iter())
            .enumerate()
        {
            for (g_i, (cg, fg)) in c_row.glyphs.iter().zip(f_row.glyphs.iter()).enumerate() {
                if cg.uv_rect.is_nothing() && fg.uv_rect.is_nothing() {
                    continue;
                }
                assert_eq!(
                    (cg.uv_rect.min, cg.uv_rect.max),
                    (fg.uv_rect.min, fg.uv_rect.max),
                    "[{stage}] GARBLED TEXT ATLAS UV MISMATCH on row {row_i} glyph {g_i} ('{}'): \
                     cached uv=({:?}..{:?}) vs live atlas uv=({:?}..{:?}) (atlas size={:?})",
                    cg.chr,
                    cg.uv_rect.min,
                    cg.uv_rect.max,
                    fg.uv_rect.min,
                    fg.uv_rect.max,
                    atlas_img.resolution()
                );
            }
        }
    };

    check_uvs(&ctx, "baseline");

    // Minimised Repro 1 (`TextOptions` atlas wipe): Pin `ChanPlugin` to Dark theme override so its
    // `palette_sig` stays constant, then toggle global shell theme to Light (flipping
    // `FontColorTransferFunction::DARK_MODE_DEFAULT -> LIGHT_MODE_DEFAULT` in `Fonts::begin_pass`,
    // which wipes `GlyphAtlas` & `epaint::GalleyCache` in a single frame!).
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            theme: Some("dark".to_string()),
        },
        false,
    ));
    let _ = shell.run_headless_frame(&ctx, raw());
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetGlobalTheme("light".to_string()),
        false,
    ));
    let _ = shell.run_headless_frame(&ctx, raw());
    // Render sidebar/chrome text so new glyphs populate different atlas slots
    let _ = shell.run_headless_frame(&ctx, raw());
    check_uvs(&ctx, "after_global_theme_transfer_fn_atlas_reset");

    // Minimised Repro 2 (Scaling / `fill_ratio() > 0.8` atlas wipe): Step through global post font
    // sizes & UI scales until `GlyphAtlas` exceeds 80% fill and resets at `begin_pass`, then return
    // to `13pt` `1.0x`!
    for step in 0..22_u32 {
        let msg = if (step / 10).is_multiple_of(2) {
            ShellSettingsMessage::IncreasePostFontSize
        } else {
            ShellSettingsMessage::DecreasePostFontSize
        };
        shell.apply_settings_event(SettingsEvent::ui(msg, false));
        shell.execute_shell_command(Some(wid), ShellCommand::IncreaseUiScale);
        ctx.fonts_mut(|f| {
            let sample: String = (0..96_u32)
                .filter_map(|k| char::from_u32(0x0021 + ((step * 37 + k) % 0x0240)))
                .collect();
            let _ = f.layout_no_wrap(
                sample,
                egui::FontId::proportional(48.0 + (step % 6) as f32),
                egui::Color32::WHITE,
            );
        });
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    shell.execute_shell_command(Some(wid), ShellCommand::ResetUiScale);
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::ResetPostFontSize,
        false,
    ));
    let _ = shell.run_headless_frame(&ctx, raw());
    let _ = shell.run_headless_frame(&ctx, raw());
    check_uvs(&ctx, "after_scaling_atlas_overflow_reset");
}

fn visible_clipped_texts(output: &egui::FullOutput) -> Vec<String> {
    fn walk(shape: &egui::epaint::Shape, clip: egui::Rect, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                if rect.intersects(clip) && clip.width() > 0.0 && clip.height() > 0.0 {
                    out.push(t.galley.text().to_string());
                }
            }
            egui::epaint::Shape::Vec(shapes) => {
                for s in shapes {
                    walk(s, clip, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

#[test]
fn test_egui_gallery_and_catalog_j_at_last_item_never_flashes_blank_frame() {
    use scry_runtime::{SettingsEvent, ShellSettingsMessage};
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};
    use scry_plugin_chan::model::session::ThreadViewMode;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_gallery_catalog_j_last_flash");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let press_key_ev = |shell: &mut BrowserShell,
                        ctx: &egui::Context,
                        key: egui::Key,
                        shift: bool| {
        shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        shift,
                        ..Default::default()
                    },
                }],
                ..Default::default()
            },
        )
    };

    // 0. Minimised 1-item Gallery & 1-item Catalog (`max_scroll == 0`): pressing `j` once on the
    //    sole item immediately emits `ScrollOp::SnapBottom` and must NEVER shift the sole card
    //    off-screen (`-999,000px`) or produce a negative scroll offset!
    let single_gal_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/969000");
    send_egui_thread_loaded(&mut shell, single_gal_tab, Ok(Thread {
                posts: vec![Post {
                    no: 969_000,
                    resto: 0,
                    time: 1_715_000_000,
                    name: "Anonymous".to_string(),
                    tim: Some(1_715_000_000_000),
                    filename: Some("sole_pic".to_string()),
                    ext: Some(".png".to_string()),
                    w: Some(800),
                    h: Some(600),
                    tn_w: Some(125),
                    tn_h: Some(94),
                    fsize: Some(64_000),
                    ..Default::default()
                }],
                ..Default::default()
            }));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)),
    );
    let _ = shell.run_headless_frame(&ctx, raw());
    let single_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_gallery_card_id(single_gal_tab, 969_000),
    )
    .expect("sole gallery card rect");
    let out_single_gal = press_key_ev(&mut shell, &ctx, egui::Key::J, false);
    let single_during = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_gallery_card_id(single_gal_tab, 969_000),
    )
    .expect("sole gallery card rect on j");
    assert!(
        (single_during.min.y - single_before.min.y).abs() < 1.0
            && visible_clipped_texts(&out_single_gal)
                .iter()
                .any(|t| t.contains("sole_pic")),
        "1-item Gallery must stay stationary on `j` without flashing blank: before={single_before:?} during={single_during:?}"
    );

    // 1. Multi-row Gallery Mode (24 image posts, taller than viewport): step `j` to `#970023`, then
    //    press `j` at the end and `G` (`SnapBottom`), under both instant and smooth keyboard scrolling!
    let gal_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/970000");
    let posts: Vec<Post> = (0..24_u64)
        .map(|i| Post {
            no: 970_000 + i,
            resto: if i == 0 { 0 } else { 970_000 },
            time: 1_715_000_000 + i,
            name: "Anonymous".to_string(),
            com: Some(format!("Gallery post #{i}")),
            tim: Some(1_715_000_000_000 + i),
            filename: Some(format!("pic_{i:02}")),
            ext: Some(".png".to_string()),
            w: Some(800),
            h: Some(600),
            tn_w: Some(125),
            tn_h: Some(94),
            fsize: Some(80_000),
            ..Default::default()
        })
        .collect();
    send_egui_thread_loaded(&mut shell, gal_tab, Ok(Thread::new(posts)));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)),
    );
    let _ = shell.run_headless_frame(&ctx, raw());
    let _ = shell.run_headless_frame(&ctx, raw());

    for _ in 0..23 {
        let _ = press_key_ev(&mut shell, &ctx, egui::Key::J, false);
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let before_gal_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_gallery_card_id(gal_tab, 970_023),
    )
    .expect("last gallery card rect before j at end");
    assert!(
        before_gal_rect.intersects(screen),
        "Precondition: last gallery card #970023 must be on-screen before pressing j at end; got {before_gal_rect:?}"
    );

    // Press `j` while ALREADY at the last gallery picture (#970023):
    let out_gal_j_end = press_key_ev(&mut shell, &ctx, egui::Key::J, false);
    let during_gal_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_gallery_card_id(gal_tab, 970_023),
    )
    .expect("last gallery card rect on frame j pressed at end");
    let vis_gal_texts = visible_clipped_texts(&out_gal_j_end);
    assert!(
        during_gal_rect.intersects(screen) && vis_gal_texts.iter().any(|t| t.contains("pic_23")),
        "Gallery flashed blank on `j` at last picture! before={before_gal_rect:?}, during={during_gal_rect:?}"
    );

    // 2. Multi-row Catalog View (24 catalog threads): step `j` to `#980023`, then press `j` at the
    //    end (both instant AND with `smooth_keyboard_scrolling = true` across animation frames!)
    let cat_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/catalog");
    let threads: Vec<CatalogThread> = (0..24_u64)
        .map(|i| CatalogThread {
            no: 980_000 + i,
            time: 1_715_100_000 + i * 60,
            sub: Some(format!("CatTopic_{i:02}")),
            com: Some(format!("Catalog teaser #{i}")),
            replies: Some(10),
            images: Some(3),
            ..Default::default()
        })
        .collect();
    send_egui_catalog_loaded(&mut shell, cat_tab, Ok(vec![CatalogPage { page: 1, threads }]));
    let _ = shell.run_headless_frame(&ctx, raw());
    let _ = shell.run_headless_frame(&ctx, raw());

    for _ in 0..23 {
        let _ = press_key_ev(&mut shell, &ctx, egui::Key::J, false);
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let before_cat_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 980_023),
    )
    .expect("last catalog card rect before j at end");
    assert!(
        before_cat_rect.intersects(screen),
        "Precondition: last catalog card #980023 must be on-screen before pressing j at end; got {before_cat_rect:?}"
    );

    // Press `j` while ALREADY at the last catalog card (#980023):
    let out_cat_j_end = press_key_ev(&mut shell, &ctx, egui::Key::J, false);
    let during_cat_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 980_023),
    )
    .expect("last catalog card rect on frame j pressed at end");
    let vis_cat_texts = visible_clipped_texts(&out_cat_j_end);
    assert!(
        during_cat_rect.intersects(screen)
            && vis_cat_texts.iter().any(|t| t.contains("CatTopic_23")),
        "Catalog flashed blank on `j` at last thread! before={before_cat_rect:?}, during={during_cat_rect:?}"
    );

    // Enable smooth keyboard scrolling, jump top (`g`), jump bottom (`G`), and press `j` at end:
    // every intermediate animation frame must keep catalog cards visible (zero black overshoot)!
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::ToggleSmoothKeyboardScrolling(true),
        false,
    ));
    let mut mono_t = ctx.input(|i| i.time) + 0.05;
    let _ = press_key_ev(&mut shell, &ctx, egui::Key::G, false);
    for step in 0..8 {
        mono_t += 0.05;
        let out_step = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(mono_t),
                predicted_dt: 0.05,
                ..Default::default()
            },
        );
        assert!(
            visible_clipped_texts(&out_step)
                .iter()
                .any(|t| t.starts_with("CatTopic_")),
            "Smooth `g` frame {step} must never flash empty catalog"
        );
    }
    let out_smooth_big_g = press_key_ev(&mut shell, &ctx, egui::Key::G, true);
    assert!(
        visible_clipped_texts(&out_smooth_big_g)
            .iter()
            .any(|t| t.starts_with("CatTopic_")),
        "Smooth `G` (`SnapBottom`) initial frame must never flash empty catalog"
    );
    for step in 0..10 {
        mono_t += 0.05;
        let out_step = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(mono_t),
                predicted_dt: 0.05,
                ..Default::default()
            },
        );
        assert!(
            visible_clipped_texts(&out_step)
                .iter()
                .any(|t| t.starts_with("CatTopic_")),
            "Smooth `G` animation frame {step} must never overshoot max_scroll_y into blank space"
        );
    }
    let out_smooth_j_end = press_key_ev(&mut shell, &ctx, egui::Key::J, false);
    let smooth_end_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 980_023),
    )
    .expect("last catalog card rect after smooth G + j");
    let smooth_end_texts = visible_clipped_texts(&out_smooth_j_end);
    assert!(
        smooth_end_rect.intersects(screen)
            && smooth_end_texts.iter().any(|t| t.contains("CatTopic_23")),
        "Smooth `j` at last catalog thread must keep #980023 visible without flashing blank: rect={smooth_end_rect:?}"
    );
}

#[test]
fn test_egui_expanding_bottom_image_in_thread_fits_image_in_screen() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_bottom_image_expand_fits");
    shell.install_loaders(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let press_key_ev = |shell: &mut BrowserShell,
                        ctx: &egui::Context,
                        key: egui::Key,
                        shift: bool| {
        shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        shift,
                        ..Default::default()
                    },
                }],
                ..Default::default()
            },
        )
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/990000");
    let run_reactive_until_idle =
        |shell: &mut BrowserShell, ctx: &egui::Context, mut last_out: egui::FullOutput| {
            let mut frames = 0usize;
            while last_out
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .is_some_and(|vp| vp.repaint_delay.is_zero())
                && frames < 16
            {
                last_out = shell.run_headless_frame(ctx, raw());
                frames += 1;
            }
            frames
        };

    let posts: Vec<Post> = (0..50_u64)
        .map(|i| {
            let no = 990_000 + i;
            let has_img = i == 0 || i == 49;
            Post {
                no,
                resto: if i == 0 { 0 } else { 990_000 },
                time: 1_716_000_000 + i,
                name: "Anonymous".to_string(),
                com: Some(
                    "Post body line 1<br>line 2<br>line 3<br>line 4<br>line 5<br>line 6<br>line 7<br>line 8"
                        .to_string(),
                ),
                tim: has_img.then_some(1_716_000_000_000 + i),
                filename: has_img.then(|| format!("bottom_img_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(1920),
                h: has_img.then_some(1440),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(94),
                fsize: has_img.then_some(240_000),
                ..Default::default()
            }
        })
        .collect();
    let thread_data = Thread::new(posts);
    {
        let mut thumb_buf = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            125,
            94,
            image::Rgb([40, 120, 200]),
        ))
        .write_to(
            &mut std::io::Cursor::new(&mut thumb_buf),
            image::ImageFormat::Jpeg,
        )
        .expect("encode thumb");
        let mut full_buf = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            32,
            24,
            image::Rgb([90, 200, 120]),
        ))
        .write_to(
            &mut std::io::Cursor::new(&mut full_buf),
            image::ImageFormat::Png,
        )
        .expect("encode full png");

        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 990_000, &thread_data)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", 1_716_000_000, 990_000);
        std::fs::create_dir_all(tdir.join("thumbnails")).expect("mkdir thumbnails");
        std::fs::write(tdir.join("thumbnails/1716000000049s.jpg"), &thumb_buf)
            .expect("write thumb 49");
        std::fs::write(tdir.join("1716000000049.png"), &full_buf).expect("write full 49");
        store.invalidate_negative_caches();
    }
    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread_data));
    let init_out = shell.run_headless_frame(&ctx, raw());
    let _ = run_reactive_until_idle(&mut shell, &ctx, init_out);

    // Jump to bottom (`G`) so bottom post #990049 sits at the bottom of the screen
    let out_g = press_key_ev(&mut shell, &ctx, egui::Key::G, true);
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_g);

    let before_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 990_049),
    )
    .expect("bottom post #990049 mounted at bottom");

    // Scenario A: Press Enter (`o`) on focused bottom post #990049 (reactive loop ONLY!)
    let out_a = press_key_ev(&mut shell, &ctx, egui::Key::Enter, false);
    let frames_a = run_reactive_until_idle(&mut shell, &ctx, out_a);
    let after_a_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 990_049),
    )
    .expect("bottom post #990049 after Enter expand");

    // Collapse #990049, focus #990048 (`k`), and CLICK #990049's thumbnail with the mouse (reactive loop ONLY!)
    let out_col = press_key_ev(&mut shell, &ctx, egui::Key::Enter, false);
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_col);
    let out_k = press_key_ev(&mut shell, &ctx, egui::Key::K, false);
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_k);

    let collapsed_49 = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 990_049),
    )
    .expect("collapsed #990049 before click");
    let thumb_click_pt = egui::pos2(collapsed_49.min.x + 50.0, collapsed_49.min.y + 85.0);
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(thumb_click_pt),
                egui::Event::PointerButton {
                    pos: thumb_click_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let out_click_release = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(thumb_click_pt),
                egui::Event::PointerButton {
                    pos: thumb_click_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let frames_b = run_reactive_until_idle(&mut shell, &ctx, out_click_release);
    let after_b_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 990_049),
    )
    .expect("bottom post #990049 after click expand");

    // Scenario C: Collapse #990049 via click, then CLICK #990049's thumbnail a SECOND time once
    // both disk file and egui TextureManager cache are warm (zero async tasks, zero loader repaints)!
    let collapse_pt = egui::pos2(after_b_rect.min.x + 120.0, after_b_rect.min.y + 120.0);
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(collapse_pt),
                egui::Event::PointerButton {
                    pos: collapse_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let out_col_click = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(collapse_pt),
                egui::Event::PointerButton {
                    pos: collapse_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_col_click);
    // Force one frame if collapse itself starved, then click thumbnail at bottom with warm texture cache!
    let _ = shell.run_headless_frame(&ctx, raw());
    let _ = shell.run_headless_frame(&ctx, raw());

    let collapsed_c = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 990_049),
    )
    .expect("collapsed #990049 before warm-cache click");
    let warm_click_pt = egui::pos2(collapsed_c.min.x + 50.0, collapsed_c.min.y + 85.0);
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(warm_click_pt),
                egui::Event::PointerButton {
                    pos: warm_click_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let out_warm_release = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(warm_click_pt),
                egui::Event::PointerButton {
                    pos: warm_click_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let frames_c = run_reactive_until_idle(&mut shell, &ctx, out_warm_release);
    let after_c_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 990_049),
    )
    .expect("bottom post #990049 after warm-cache click");

    let (_, vp_y, vp_h, _) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| (s.scroll_y(), s.viewport_y(), s.viewport_height(), s.content_height()))
        .expect("session viewport");
    let vp_bottom = vp_y + vp_h;

    assert!(
        after_a_rect.height() > before_rect.height() + 300.0
            && after_a_rect.min.y >= vp_y - 2.0
            && after_a_rect.min.y + 687.0 <= vp_bottom + 40.0,
        "Expanding focused bottom image via Enter must fit image in viewport [{vp_y:.1}..{vp_bottom:.1}], got before={before_rect:?} after_a={after_a_rect:?} (frames_a={frames_a})"
    );
    assert!(
        after_b_rect.height() > collapsed_49.height() + 300.0
            && after_b_rect.min.y >= vp_y - 2.0
            && after_b_rect.min.y + 687.0 <= vp_bottom + 40.0,
        "Clicking bottom image in reactive mode must expand AND scroll image into viewport [{vp_y:.1}..{vp_bottom:.1}] without hanging on mouse release! got collapsed={collapsed_49:?} after_b={after_b_rect:?} (frames_b={frames_b})"
    );
    assert!(
        after_c_rect.height() > collapsed_c.height() + 300.0
            && after_c_rect.min.y >= vp_y - 2.0
            && after_c_rect.min.y + 687.0 <= vp_bottom + 40.0,
        "Warm-cache click on bottom image must expand AND fit image in viewport [{vp_y:.1}..{vp_bottom:.1}]! got collapsed={collapsed_c:?} after_c={after_c_rect:?} (frames_c={frames_c})"
    );

    let media_c_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(tab_id, 990_049, None))
        .expect("media_rect for #990049");
    assert!(
        media_c_rect.min.y >= vp_y - 1.0 && media_c_rect.max.y <= vp_bottom + 1.0,
        "Warm-cache media_rect {media_c_rect:?} must fit strictly inside [{vp_y:.1}..{vp_bottom:.1}]"
    );

    // Scenario D: Short 2-post thread (initially fits in 1 screen, `scroll_y == 0`) -> click bottom image!
    let short_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/991000");
    send_egui_thread_loaded(&mut shell, short_tab, Ok(Thread {
                posts: vec![
                    Post {
                        no: 991_000,
                        resto: 0,
                        time: 1_716_100_000,
                        name: "Anonymous".to_string(),
                        com: Some("OP line 1<br>line 2<br>line 3<br>line 4<br>line 5<br>line 6<br>line 7<br>line 8<br>line 9<br>line 10<br>line 11<br>line 12<br>line 13<br>line 14<br>line 15".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 991_001,
                        resto: 991_000,
                        time: 1_716_100_001,
                        name: "Anonymous".to_string(),
                        com: Some("Bottom reply in short thread".to_string()),
                        tim: Some(1_716_100_000_001),
                        filename: Some("tall_short_thread".to_string()),
                        ext: Some(".png".to_string()),
                        w: Some(1200),
                        h: Some(2400),
                        tn_w: Some(62),
                        tn_h: Some(125),
                        fsize: Some(180_000),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }));
    let out_short_init = shell.run_headless_frame(&ctx, raw());
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_short_init);
    let short_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(short_tab, 991_001),
    )
    .expect("short thread bottom post #991001");
    let short_pt = egui::pos2(short_before.min.x + 40.0, short_before.min.y + 85.0);
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(short_pt),
                egui::Event::PointerButton {
                    pos: short_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let out_short_rel = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(short_pt),
                egui::Event::PointerButton {
                    pos: short_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let frames_d = run_reactive_until_idle(&mut shell, &ctx, out_short_rel);
    let media_d_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(short_tab, 991_001, None))
        .expect("media_rect for #991001");
    assert!(
        media_d_rect.min.y >= vp_y - 1.0 && media_d_rect.max.y <= vp_bottom + 1.0,
        "Short-thread bottom image media_rect {media_d_rect:?} must fit strictly inside [{vp_y:.1}..{vp_bottom:.1}] (frames_d={frames_d})"
    );

    // Scenario E: Smaller window (`1024x500`) + increased `ui_scale` (`effective logical height ~380px`)!
    let small_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 500.0));
    for _ in 0..3 {
        shell.execute_shell_command(None, scry_core::ShellCommand::IncreaseUiScale);
    }
    for _ in 0..3 {
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(small_screen),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );
    }
    let (_, _sm_vp_y, sm_vp_h, _) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(short_tab))
        .map(|s| (s.scroll_y(), s.viewport_y(), s.viewport_height(), s.content_height()))
        .expect("small screen session vp");
    let media_e_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(short_tab, 991_001, None))
        .expect("media_rect on small scaled screen");
    assert!(
        media_e_rect.height() <= sm_vp_h + 1.0,
        "Expanded image height ({:.1}) must fit inside scaled viewport height ({sm_vp_h:.1})! media_e_rect={media_e_rect:?}",
        media_e_rect.height()
    );

    // Reset UI scale back to 1.0
    shell.execute_shell_command(None, scry_core::ShellCommand::ResetUiScale);
    let _ = shell.run_headless_frame(&ctx, raw());

    // Scenario F: 200-post thread, scroll to bottom via MouseWheel (NOT `G`), bottom post #992199 has `com: None`!
    let wheel_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/992000");
    let wheel_posts: Vec<Post> = (0..200_u64)
        .map(|i| {
            let no = 992_000 + i;
            let has_img = i == 0 || i == 198 || i == 199;
            Post {
                no,
                resto: if i == 0 { 0 } else { 992_000 },
                time: 1_716_200_000 + i,
                name: "Anonymous".to_string(),
                com: if i == 199 {
                    Some("&gt;&gt;992000".to_string())
                } else if i == 198 {
                    Some((1..=28).map(|l| format!("Long post line {l}")).collect::<Vec<_>>().join("<br>"))
                } else {
                    Some("Normal reply line 1<br>line 2<br>line 3<br>line 4<br>line 5".to_string())
                },
                tim: has_img.then_some(1_716_200_000_000 + i),
                filename: has_img.then(|| format!("wheel_img_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(if i == 198 { 500 } else { 1920 }),
                h: has_img.then_some(if i == 198 { 680 } else { 1440 }),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(94),
                fsize: has_img.then_some(200_000),
                ..Default::default()
            }
        })
        .collect();
    send_egui_thread_loaded(&mut shell, wheel_tab, Ok(Thread::new(wheel_posts)));
    let out_wheel_init = shell.run_headless_frame(&ctx, raw());
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_wheel_init);

    // Scroll all the way to the bottom using MouseWheel events ONLY
    let center_pt = egui::pos2(640.0, 500.0);
    for _ in 0..40 {
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(center_pt),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -1500.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ],
                ..Default::default()
            },
        );
    }
    let out_wheel_settle = shell.run_headless_frame(&ctx, raw());
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_wheel_settle);

    let wheel_focused_before = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(wheel_tab))
        .map(|s| s.focused_idx())
        .expect("wheel_tab session");
    assert!(
        wheel_focused_before < 199,
        "wheel scroll to bottom keeps focus near viewport center rather than #992199"
    );
    let wheel_199_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(wheel_tab, 992_199),
    )
    .expect("#992199 visible after wheel scroll to bottom");

    let f_click_pt = egui::pos2(wheel_199_before.min.x + 50.0, wheel_199_before.min.y + 85.0);
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(f_click_pt),
                egui::Event::PointerButton {
                    pos: f_click_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let out_f_rel = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(f_click_pt),
                egui::Event::PointerButton {
                    pos: f_click_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let _ = run_reactive_until_idle(&mut shell, &ctx, out_f_rel);
    let media_f_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(wheel_tab, 992_199, None))
        .expect("media_rect for #992199");

    // Scenario H: Enable `smooth_keyboard_scrolling = true` and test expanding bottom image with monotonic wall-clock time!
    shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ToggleSmoothKeyboardScrolling(true),
        false,
    ));
    // Collapse #992199 first, then re-expand at bottom with smooth_keyboard_scrolling = true!
    let run_timed = |shell: &mut BrowserShell, events: Vec<egui::Event>| {
        let next_t = ctx.input(|i| i.time) + 0.02;
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(next_t),
                predicted_dt: 0.016,
                events,
                ..Default::default()
            },
        )
    };
    let run_timed_until_idle = |shell: &mut BrowserShell, mut last_out: egui::FullOutput| {
        let mut n = 0usize;
        while last_out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|vp| vp.repaint_delay.is_zero())
            && n < 40
        {
            last_out = run_timed(shell, Vec::new());
            n += 1;
        }
        n
    };

    // Collapse #992199 via click
    let col_f_pt = egui::pos2(media_f_rect.min.x + 80.0, media_f_rect.min.y + 80.0);
    let _ = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(col_f_pt),
            egui::Event::PointerButton {
                pos: col_f_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let out_h_col = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(col_f_pt),
            egui::Event::PointerButton {
                pos: col_f_pt,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_timed_until_idle(&mut shell, out_h_col);

    // Scroll back to bottom via G and settle
    let out_h_g = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::G,
            physical_key: Some(egui::Key::G),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_h_g);

    // Expand #992199 via Enter with `smooth_keyboard_scrolling = true`!
    let out_h_enter = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_h_enter);
    let media_h_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(wheel_tab, 992_199, None))
        .expect("media_rect for #992199 under smooth_keyboard_scrolling");

    // Scenario I: Nested reply at bottom of #992199 (`c` to expand >>992000 inline, `J` to focus nested reply, `Enter` to expand nested image)!
    let out_h_col2 = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_h_col2);
    shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ToggleSmoothKeyboardScrolling(false),
        false,
    ));
    let out_i_c = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::C,
            physical_key: Some(egui::Key::C),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_i_c);
    let out_i_j = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::J,
            physical_key: Some(egui::Key::J),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_i_j);
    let out_i_enter = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_i_enter);
    for _ in 0..3 {
        let _ = run_timed(&mut shell, vec![]);
    }
    let media_i_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| {
            v.post_stream_media_rect(wheel_tab, 992_199, Some(vec![992_199, 992_000]))
        });

    assert!(
        media_f_rect.min.y >= vp_y - 1.0 && media_f_rect.max.y <= vp_bottom + 1.0,
        "Wheel-scrolled bottom image media_f_rect {media_f_rect:?} must fit inside [{vp_y:.1}..{vp_bottom:.1}]"
    );
    assert!(
        media_h_rect.min.y >= vp_y - 1.0 && media_h_rect.max.y <= vp_bottom + 1.0,
        "Smooth-scrolled bottom image media_h_rect {media_h_rect:?} must fit inside [{vp_y:.1}..{vp_bottom:.1}]"
    );
    if let Some(mi) = media_i_rect {
        assert!(
            mi.min.y >= vp_y - 1.0 && mi.max.y <= vp_bottom + 1.0,
            "Nested bottom image media_i_rect {mi:?} must fit inside [{vp_y:.1}..{vp_bottom:.1}]"
        );
    }

    // Scenario J: Smooth keyboard scrolling + MOUSE CLICK on bottom image + `com: None` image-only bottom post!
    let img_only_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/993000");
    let img_only_posts: Vec<Post> = (0..30_u64)
        .map(|i| {
            let no = 993_000 + i;
            let has_img = i == 0 || i == 29;
            Post {
                no,
                resto: if i == 0 { 0 } else { 993_000 },
                time: 1_716_300_000 + i,
                name: "Anonymous".to_string(),
                com: if i == 29 {
                    None
                } else {
                    Some("Line 1<br>Line 2<br>Line 3<br>Line 4<br>Line 5<br>Line 6".to_string())
                },
                tim: has_img.then_some(1_716_300_000_000 + i),
                filename: has_img.then(|| format!("imgonly_{i}")),
                ext: has_img.then(|| ".png".to_string()),
                w: has_img.then_some(1920),
                h: has_img.then_some(1080),
                tn_w: has_img.then_some(125),
                tn_h: has_img.then_some(70),
                fsize: has_img.then_some(210_000),
                ..Default::default()
            }
        })
        .collect();
    send_egui_thread_loaded(&mut shell, img_only_tab, Ok(Thread::new(img_only_posts)));
    let out_j_init = run_timed(&mut shell, Vec::new());
    let _ = run_timed_until_idle(&mut shell, out_j_init);
    shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ToggleSmoothKeyboardScrolling(true),
        false,
    ));
    let out_j_g = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::G,
            physical_key: Some(egui::Key::G),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_j_g);
    let j_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(img_only_tab, 993_029),
    )
    .expect("#993029 image-only bottom card");
    let j_click_pt = egui::pos2(j_before.min.x + 50.0, j_before.min.y + 75.0);
    let _ = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(j_click_pt),
            egui::Event::PointerButton {
                pos: j_click_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let out_j_rel = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(j_click_pt),
            egui::Event::PointerButton {
                pos: j_click_pt,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_timed_until_idle(&mut shell, out_j_rel);
    let media_j_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(img_only_tab, 993_029, None))
        .expect("media_rect for #993029");

    // Scenario L: Both `smooth_wheel_scrolling = true` AND `smooth_keyboard_scrolling = true` in Thread view:
    // wheel-scroll to bottom (`MouseWheelUnit::Line`), then immediately click bottom image while wheel tail is still decaying!
    shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ToggleSmoothWheelScrolling(true),
        false,
    ));
    shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ToggleSmoothKeyboardScrolling(true),
        false,
    ));
    // Collapse #993029 first, scroll up slightly, wheel-scroll down to bottom, and immediately click #993029!
    let out_l_col = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::E,
            physical_key: Some(egui::Key::E),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_l_col);
    for _ in 0..8 {
        let _ = run_timed(
            &mut shell,
            vec![
                egui::Event::PointerMoved(center_pt),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -6.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
        );
    }
    // Immediately click #993029's thumbnail right as the user finishes wheel-scrolling to the bottom!
    let l_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(img_only_tab, 993_029),
    )
    .expect("#993029 at bottom after smooth wheel scroll");
    let l_click_pt = egui::pos2(l_before.min.x + 50.0, l_before.min.y + 75.0);
    let _ = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(l_click_pt),
            egui::Event::PointerButton {
                pos: l_click_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let out_l_rel = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(l_click_pt),
            egui::Event::PointerButton {
                pos: l_click_pt,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_timed_until_idle(&mut shell, out_l_rel);
    let media_l_rect = shell
        .router()
        .plugin_view::<scry_plugin_chan::egui_view::ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(img_only_tab, 993_029, None))
        .expect("media_rect for #993029 after smooth wheel + click");
    shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ToggleSmoothWheelScrolling(false),
        false,
    ));

    // Scenario K: Board View (`/g/`) — expanding bottom preview reply image in a thread AND bottom thread OP image!
    shell.apply_settings_event(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ToggleSmoothKeyboardScrolling(false),
        false,
    ));
    let board_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/");
    let board_threads: Vec<scry_plugin_chan::model::api::PageThread> = (0..5_u64)
        .map(|ti| {
            let op_no = 994_000 + ti * 10;
            scry_plugin_chan::model::api::PageThread {
                posts: vec![
                    Post {
                        no: op_no,
                        resto: 0,
                        time: 1_716_400_000 + ti * 10,
                        name: "Anonymous".to_string(),
                        sub: Some(format!("Board Thread {ti}")),
                        com: Some("OP body line 1<br>line 2<br>line 3<br>line 4".to_string()),
                        tim: Some(1_716_400_000_000 + ti * 10),
                        filename: Some(format!("board_op_{ti}")),
                        ext: Some(".png".to_string()),
                        w: Some(1920),
                        h: Some(1440),
                        tn_w: Some(125),
                        tn_h: Some(94),
                        fsize: Some(200_000),
                        omitted_posts: Some(12),
                        replies: Some(14),
                        images: Some(4),
                        ..Default::default()
                    },
                    Post {
                        no: op_no + 1,
                        resto: op_no,
                        time: 1_716_400_001 + ti * 10,
                        name: "Anonymous".to_string(),
                        com: Some("First preview reply line 1<br>line 2<br>line 3".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: op_no + 2,
                        resto: op_no,
                        time: 1_716_400_002 + ti * 10,
                        name: "Anonymous".to_string(),
                        com: Some("Bottom preview reply in thread".to_string()),
                        tim: Some(1_716_400_000_002 + ti * 10),
                        filename: Some(format!("board_reply_{ti}")),
                        ext: Some(".png".to_string()),
                        w: Some(1920),
                        h: Some(1440),
                        tn_w: Some(90),
                        tn_h: Some(68),
                        fsize: Some(180_000),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }
        })
        .collect();
    send_egui_board_loaded(&mut shell, board_tab, Ok(scry_plugin_chan::model::api::IndexPage {
                threads: board_threads,
            }));
    let out_k_init = run_timed(&mut shell, Vec::new());
    let _ = run_timed_until_idle(&mut shell, out_k_init);
    // Jump to bottom of board index (`G`)
    let out_k_g = run_timed(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::G,
            physical_key: Some(egui::Key::G),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        }],
    );
    let _ = run_timed_until_idle(&mut shell, out_k_g);
    let board_reply_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(board_tab, &[994_040, 994_042]),
    )
    .expect("bottom preview reply #994042 on board");
    let k_click_pt = egui::pos2(board_reply_before.min.x + 40.0, board_reply_before.min.y + 70.0);
    let _ = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(k_click_pt),
            egui::Event::PointerButton {
                pos: k_click_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let out_k_rel = run_timed(
        &mut shell,
        vec![
            egui::Event::PointerMoved(k_click_pt),
            egui::Event::PointerButton {
                pos: k_click_pt,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_timed_until_idle(&mut shell, out_k_rel);
    let board_reply_after = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(board_tab, &[994_040, 994_042]),
    )
    .expect("bottom preview reply #994042 after expand");

    assert!(
        media_j_rect.min.y >= vp_y - 1.0
            && media_j_rect.max.y <= vp_bottom + 1.0
            && media_j_rect.max.x <= screen.max.x - 12.0,
        "Smooth+click+com:None bottom image media_j_rect {media_j_rect:?} must fit inside [{vp_y:.1}..{vp_bottom:.1}] x [..{}]",
        screen.max.x - 12.0
    );
    assert!(
        media_l_rect.min.y >= vp_y - 1.0
            && media_l_rect.max.y <= vp_bottom + 1.0
            && media_l_rect.max.x <= screen.max.x - 12.0,
        "Smooth-wheel + smooth-kb bottom image media_l_rect {media_l_rect:?} must fit inside [{vp_y:.1}..{vp_bottom:.1}] x [..{}]",
        screen.max.x - 12.0
    );
    assert!(
        board_reply_after.height() > board_reply_before.height() + 300.0
            && board_reply_after.min.y >= vp_y - 20.0
            && board_reply_after.max.y <= vp_bottom + 40.0,
        "Board bottom preview reply expanded image must fit in screen [{vp_y:.1}..{vp_bottom:.1}], got before={board_reply_before:?} after={board_reply_after:?}"
    );
}

#[test]
fn test_egui_selecting_or_highlighting_post_never_shifts_inner_contents_across_views() {
    use scry_core::ShellCommand;
    use scry_plugin_chan::core::{PostStreamMessage, SettingsMessage};
    use scry_plugin_chan::egui_view::ChanEguiView;
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};
    use scry_plugin_chan::model::db::ArchivedThreadRecord;
    use scry_plugin_chan::model::session::ThreadViewMode;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    fn card_text_layout_snapshot(
        output: &egui::FullOutput,
        card_rect: egui::Rect,
    ) -> Vec<(String, egui::Pos2, egui::Vec2)> {
        fn walk(
            shape: &egui::epaint::Shape,
            clip: egui::Rect,
            card_rect: egui::Rect,
            out: &mut Vec<(String, egui::Pos2, egui::Vec2)>,
        ) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    let txt = t.galley.text();
                    if txt == "☐" || txt == "✓" {
                        return;
                    }
                    let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                    if rect.intersects(clip) && card_rect.contains(rect.center()) {
                        out.push((txt.to_string(), (t.pos - card_rect.min).to_pos2(), t.galley.size()));
                    }
                }
                egui::epaint::Shape::Vec(shapes) => {
                    for s in shapes {
                        walk(s, clip, card_rect, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, clipped.clip_rect, card_rect, &mut out);
        }
        out
    }

    fn assert_zero_card_shift(
        label: &str,
        rect_before: egui::Rect,
        texts_before: &[(String, egui::Pos2, egui::Vec2)],
        rect_after: egui::Rect,
        texts_after: &[(String, egui::Pos2, egui::Vec2)],
    ) {
        assert_eq!(
            (rect_before.min.x, rect_before.size()),
            (rect_after.min.x, rect_after.size()),
            "[{label}] card horizontal origin or size shifted on focus/selection: before={rect_before:?} after={rect_after:?}"
        );
        assert!(
            !texts_before.is_empty(),
            "[{label}] expected non-empty inner text shapes inside {rect_before:?}"
        );
        assert_eq!(
            texts_before, texts_after,
            "[{label}] inner text positions or sizes shifted on focus/selection!\nbefore={texts_before:#?}\nafter={texts_after:#?}"
        );
    }

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_zero_layout_shift_on_focus_and_select");
    let wid = shell.workspace().focused_id().expect("primary window");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 960.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let settle = |shell: &mut BrowserShell, ctx: &egui::Context| -> egui::FullOutput {
        let mut last = shell.run_headless_frame(ctx, raw());
        for _ in 0..2 {
            last = shell.run_headless_frame(ctx, raw());
        }
        last
    };
    let press_key = |shell: &mut BrowserShell,
                     ctx: &egui::Context,
                     key: egui::Key,
                     shift: bool|
     -> egui::FullOutput {
        let _ = shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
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
        settle(shell, ctx)
    };

    // Open a Container tab first, then open `/g/thread/995000` inside it so we test both Thread and Merged Container views!
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let container_tab = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_tab");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    let thread_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/995000");
    let posts = vec![
        Post {
            no: 995_000,
            resto: 0,
            time: 1_717_000_000,
            now: Some("11/21/26(Sat)16:00:00".to_string()),
            name: "Anonymous".to_string(),
            sub: Some("Zero Shift Thread".to_string()),
            com: Some("Opening post body with prose that stays completely still.".to_string()),
            tim: Some(1_717_000_000_000),
            filename: Some("op_sample".to_string()),
            ext: Some(".png".to_string()),
            w: Some(800),
            h: Some(600),
            tn_w: Some(120),
            tn_h: Some(90),
            fsize: Some(96_000),
            ..Default::default()
        },
        Post {
            no: 995_001,
            resto: 995_000,
            time: 1_717_000_010,
            now: Some("11/21/26(Sat)16:00:10".to_string()),
            name: "Anonymous".to_string(),
            com: Some(
                "<a href=\"#p995000\" class=\"quotelink\">&gt;&gt;995000</a><br>\
                 First reply body testing focus highlight and checkbox selection."
                    .to_string(),
            ),
            tim: Some(1_717_000_000_001),
            filename: Some("reply_one".to_string()),
            ext: Some(".png".to_string()),
            w: Some(800),
            h: Some(600),
            tn_w: Some(120),
            tn_h: Some(90),
            fsize: Some(84_000),
            ..Default::default()
        },
        Post {
            no: 995_002,
            resto: 995_000,
            time: 1_717_000_020,
            now: Some("11/21/26(Sat)16:00:20".to_string()),
            name: "Anonymous".to_string(),
            com: Some("Second reply below #995001 to verify zero neighbor push-down.".to_string()),
            tim: Some(1_717_000_000_002),
            filename: Some("reply_two".to_string()),
            ext: Some(".png".to_string()),
            w: Some(800),
            h: Some(600),
            tn_w: Some(120),
            tn_h: Some(90),
            fsize: Some(72_000),
            ..Default::default()
        },
    ];
    send_egui_thread_loaded(&mut shell, thread_tab, Ok(Thread::new(posts)));

    // 1. Thread View (`Tight` and `Expand` modes): focusing (`j`/`k`), multi-selecting (`☐` -> `✓`), and inline nested reply focusing (`c` + `J`/`K`)!
    for mode in [PostCardWidthMode::Tight, PostCardWidthMode::Expand] {
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::Settings(SettingsMessage::PostCardWidthModeSelected(mode)),
        );
        // Ensure focus starts at OP (#995000)
        let out_op_focused = press_key(&mut shell, &ctx, egui::Key::G, false);

        let r0_focused =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, 995_000))
                .expect("OP card");
        let r1_unfocused =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, 995_001))
                .expect("reply 1 card unfocused");
        let r2_unfocused =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, 995_002))
                .expect("reply 2 card unfocused");
        let num1_unfocused = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_number_id(Some(thread_tab), 995_001, false),
        )
        .expect("#995001 number rect unfocused");
        let media1_unfocused = shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .and_then(|v| v.post_stream_media_rect(thread_tab, 995_001, None))
            .expect("#995001 media rect unfocused");
        let t0_focused = card_text_layout_snapshot(&out_op_focused, r0_focused);
        let t1_unfocused = card_text_layout_snapshot(&out_op_focused, r1_unfocused);
        let t2_unfocused = card_text_layout_snapshot(&out_op_focused, r2_unfocused);

        // Press `j` -> unfocuses #995000 and focuses #995001!
        let out_r1_focused = press_key(&mut shell, &ctx, egui::Key::J, false);
        let r0_unfocused =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, 995_000))
                .expect("OP card unfocused");
        let r1_focused =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, 995_001))
                .expect("reply 1 card focused");
        let r2_after_j =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, 995_002))
                .expect("reply 2 card after j");
        let num1_focused = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_number_id(Some(thread_tab), 995_001, false),
        )
        .expect("#995001 number rect focused");
        let media1_focused = shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .and_then(|v| v.post_stream_media_rect(thread_tab, 995_001, None))
            .expect("#995001 media rect focused");

        assert_zero_card_shift(
            &format!("Thread {mode:?} OP unfocus"),
            r0_focused,
            &t0_focused,
            r0_unfocused,
            &card_text_layout_snapshot(&out_r1_focused, r0_unfocused),
        );
        assert_zero_card_shift(
            &format!("Thread {mode:?} #995001 focus"),
            r1_unfocused,
            &t1_unfocused,
            r1_focused,
            &card_text_layout_snapshot(&out_r1_focused, r1_focused),
        );
        assert_zero_card_shift(
            &format!("Thread {mode:?} #995002 neighbor stability"),
            r2_unfocused,
            &t2_unfocused,
            r2_after_j,
            &card_text_layout_snapshot(&out_r1_focused, r2_after_j),
        );
        assert_eq!(num1_unfocused, num1_focused, "Thread {mode:?} #post_no rect shifted on focus");
        assert_eq!(media1_unfocused, media1_focused, "Thread {mode:?} media_rect shifted on focus");

        // Multi-select #995001 (`☐` -> `✓`) and deselect (`✓` -> `☐`)!
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::PostStream(PostStreamMessage::ToggleSelectPost(995_001)),
        );
        let out_r1_selected = settle(&mut shell, &ctx);
        let r1_selected =
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(thread_tab, 995_001))
                .expect("reply 1 card selected");
        let num1_selected = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_number_id(Some(thread_tab), 995_001, false),
        )
        .expect("#995001 number rect selected");
        assert_zero_card_shift(
            &format!("Thread {mode:?} #995001 checkbox select"),
            r1_focused,
            &t1_unfocused,
            r1_selected,
            &card_text_layout_snapshot(&out_r1_selected, r1_selected),
        );
        assert_eq!(
            num1_focused, num1_selected,
            "Thread {mode:?} #post_no rect shifted when toggling selection checkbox `☐` -> `✓`"
        );
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::PostStream(PostStreamMessage::ToggleSelectPost(995_001)),
        );
        let _ = settle(&mut shell, &ctx);

        // Expand inline nested reply on #995001 (`c`), then focus nested reply (`J`) and unfocus (`K`)!
        let out_nested_unfocused = press_key(&mut shell, &ctx, egui::Key::C, false);
        let nested_id = scry_plugin_chan::egui_view::egui_nested_post_card_id(thread_tab, &[995_001, 995_000]);
        let rn_unfocused =
            scry_egui::card_rect_by_id(&ctx, nested_id).expect("nested card unfocused");
        let tn_unfocused = card_text_layout_snapshot(&out_nested_unfocused, rn_unfocused);

        let out_nested_focused = press_key(&mut shell, &ctx, egui::Key::J, true);
        let rn_focused =
            scry_egui::card_rect_by_id(&ctx, nested_id).expect("nested card focused");
        assert_zero_card_shift(
            &format!("Thread {mode:?} inline nested reply focus (`J`)"),
            rn_unfocused,
            &tn_unfocused,
            rn_focused,
            &card_text_layout_snapshot(&out_nested_focused, rn_focused),
        );
        // Collapse inline nested reply (`C`)
        let _ = press_key(&mut shell, &ctx, egui::Key::C, true);
    }

    // 2. Gallery Mode: focusing (`j`) and multi-selecting (`☐` -> `✓`)!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)),
    );
    let out_gal_0 = press_key(&mut shell, &ctx, egui::Key::G, false);
    let g0_focused =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_gallery_card_id(thread_tab, 995_000))
            .expect("gallery card 0 focused");
    let g1_unfocused =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_gallery_card_id(thread_tab, 995_001))
            .expect("gallery card 1 unfocused");
    let tg0_focused = card_text_layout_snapshot(&out_gal_0, g0_focused);
    let tg1_unfocused = card_text_layout_snapshot(&out_gal_0, g1_unfocused);

    let out_gal_1 = press_key(&mut shell, &ctx, egui::Key::J, false);
    let g0_unfocused =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_gallery_card_id(thread_tab, 995_000))
            .expect("gallery card 0 unfocused");
    let g1_focused =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_gallery_card_id(thread_tab, 995_001))
            .expect("gallery card 1 focused");
    assert_zero_card_shift(
        "Gallery #995000 unfocus",
        g0_focused,
        &tg0_focused,
        g0_unfocused,
        &card_text_layout_snapshot(&out_gal_1, g0_unfocused),
    );
    assert_zero_card_shift(
        "Gallery #995001 focus",
        g1_unfocused,
        &tg1_unfocused,
        g1_focused,
        &card_text_layout_snapshot(&out_gal_1, g1_focused),
    );

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleSelectPost(995_001)),
    );
    let out_gal_1_sel = settle(&mut shell, &ctx);
    let g1_selected =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_gallery_card_id(thread_tab, 995_001))
            .expect("gallery card 1 selected");
    assert_zero_card_shift(
        "Gallery #995001 checkbox select",
        g1_focused,
        &tg1_unfocused,
        g1_selected,
        &card_text_layout_snapshot(&out_gal_1_sel, g1_selected),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleSelectPost(995_001)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::All)),
    );
    let _ = settle(&mut shell, &ctx);

    // 3. Container Merged Stream View: switch to parent `container_tab`, test focusing (`j`) and multi-selecting!
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_tab)
    );
    let out_cont_0 = press_key(&mut shell, &ctx, egui::Key::G, false);
    let c1_unfocused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(container_tab, 995_001),
    )
    .expect("container card #995001 unfocused");
    let tc1_unfocused = card_text_layout_snapshot(&out_cont_0, c1_unfocused);

    let out_cont_1 = press_key(&mut shell, &ctx, egui::Key::J, false);
    let c1_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(container_tab, 995_001),
    )
    .expect("container card #995001 focused");
    assert_zero_card_shift(
        "Container Merged #995001 focus",
        c1_unfocused,
        &tc1_unfocused,
        c1_focused,
        &card_text_layout_snapshot(&out_cont_1, c1_focused),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleSelectPost(995_001)),
    );
    let out_cont_1_sel = settle(&mut shell, &ctx);
    let c1_selected = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(container_tab, 995_001),
    )
    .expect("container card #995001 selected");
    assert_zero_card_shift(
        "Container Merged #995001 checkbox select",
        c1_focused,
        &tc1_unfocused,
        c1_selected,
        &card_text_layout_snapshot(&out_cont_1_sel, c1_selected),
    );

    // 4. Board Index View: OP focus (`j`) and preview reply focus (`J`)!
    let board_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/");
    let board_threads = (0..2_u64)
        .map(|ti| {
            let op_no = 996_000 + ti * 10;
            scry_plugin_chan::model::api::PageThread {
                posts: vec![
                    Post {
                        no: op_no,
                        resto: 0,
                        time: 1_717_100_000 + ti * 10,
                        now: Some("11/21/26(Sat)16:10:00".to_string()),
                        name: "Anonymous".to_string(),
                        sub: Some(format!("Board Topic {ti}")),
                        com: Some(format!("Board OP body #{ti} with invariant layout.")),
                        replies: Some(5),
                        images: Some(1),
                        ..Default::default()
                    },
                    Post {
                        no: op_no + 1,
                        resto: op_no,
                        time: 1_717_100_001 + ti * 10,
                        now: Some("11/21/26(Sat)16:10:05".to_string()),
                        name: "Anonymous".to_string(),
                        com: Some(format!("Preview reply body #{ti}.")),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }
        })
        .collect();
    send_egui_board_loaded(&mut shell, board_tab, Ok(scry_plugin_chan::model::api::IndexPage {
                threads: board_threads,
            }));
    let out_brd_0 = press_key(&mut shell, &ctx, egui::Key::G, false);
    let bop0_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_board_thread_card_id(board_tab, 996_000),
    )
    .expect("board OP 0 focused");
    let brep0_unfocused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(board_tab, &[996_000, 996_001]),
    )
    .expect("board preview reply 0 unfocused");
    let bop1_unfocused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_board_thread_card_id(board_tab, 996_010),
    )
    .expect("board OP 1 unfocused");
    let tbop0_focused = card_text_layout_snapshot(&out_brd_0, bop0_focused);
    let tbrep0_unfocused = card_text_layout_snapshot(&out_brd_0, brep0_unfocused);
    let tbop1_unfocused = card_text_layout_snapshot(&out_brd_0, bop1_unfocused);

    // Press `J` -> focuses preview reply #996001!
    let out_brd_rep = press_key(&mut shell, &ctx, egui::Key::J, true);
    let bop0_after_big_j = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_board_thread_card_id(board_tab, 996_000),
    )
    .expect("board OP 0 after J");
    let brep0_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_nested_post_card_id(board_tab, &[996_000, 996_001]),
    )
    .expect("board preview reply 0 focused");
    assert_zero_card_shift(
        "Board OP #996000 unfocus on `J`",
        bop0_focused,
        &tbop0_focused,
        bop0_after_big_j,
        &card_text_layout_snapshot(&out_brd_rep, bop0_after_big_j),
    );
    assert_zero_card_shift(
        "Board Preview Reply #996001 focus on `J`",
        brep0_unfocused,
        &tbrep0_unfocused,
        brep0_focused,
        &card_text_layout_snapshot(&out_brd_rep, brep0_focused),
    );

    // Press `j` -> focuses next thread OP #996010!
    let out_brd_1 = press_key(&mut shell, &ctx, egui::Key::J, false);
    let bop1_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_board_thread_card_id(board_tab, 996_010),
    )
    .expect("board OP 1 focused");
    assert_zero_card_shift(
        "Board OP #996010 focus on `j`",
        bop1_unfocused,
        &tbop1_unfocused,
        bop1_focused,
        &card_text_layout_snapshot(&out_brd_1, bop1_focused),
    );

    // 5. Catalog View: focusing (`j`)!
    let cat_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/catalog");
    let cat_threads = (0..4_u64)
        .map(|i| CatalogThread {
            no: 997_000 + i,
            time: 1_717_200_000 + i * 60,
            sub: Some(format!("Catalog Card {i}")),
            com: Some(format!("Catalog teaser prose for item #{i}.")),
            replies: Some(12),
            images: Some(4),
            ..Default::default()
        })
        .collect();
    send_egui_catalog_loaded(&mut shell, cat_tab, Ok(vec![CatalogPage {
                page: 1,
                threads: cat_threads,
            }]));
    let out_cat_0 = press_key(&mut shell, &ctx, egui::Key::G, false);
    let cat0_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 997_000),
    )
    .expect("catalog card 0 focused");
    let cat1_unfocused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 997_001),
    )
    .expect("catalog card 1 unfocused");
    let tcat0_focused = card_text_layout_snapshot(&out_cat_0, cat0_focused);
    let tcat1_unfocused = card_text_layout_snapshot(&out_cat_0, cat1_unfocused);

    let out_cat_1 = press_key(&mut shell, &ctx, egui::Key::J, false);
    let cat0_unfocused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 997_000),
    )
    .expect("catalog card 0 unfocused");
    let cat1_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 997_001),
    )
    .expect("catalog card 1 focused");
    assert_zero_card_shift(
        "Catalog #997000 unfocus",
        cat0_focused,
        &tcat0_focused,
        cat0_unfocused,
        &card_text_layout_snapshot(&out_cat_1, cat0_unfocused),
    );
    assert_zero_card_shift(
        "Catalog #997001 focus",
        cat1_unfocused,
        &tcat1_unfocused,
        cat1_focused,
        &card_text_layout_snapshot(&out_cat_1, cat1_focused),
    );

    // 6. Archive Explorer View: focusing (`j`)!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::OpenArchive { board_code: None },
    );
    let _ = settle(&mut shell, &ctx);
    let archive_tab = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("archive tab");
    let records: Vec<ArchivedThreadRecord> = (0..3_u64)
        .map(|i| ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 998_000 + i,
            op_time: 1_717_300_000 + i * 60,
            last_modified: 1_717_310_000 + i * 60,
            subject: Some(format!("Archived Topic #{i}")),
            comment: Some(format!("Archived body summary #{i} staying motionless.")),
            author: Some("Anonymous".to_string()),
            replies_count: 20 + i as u32,
            images_count: 5,
            is_fully_archived: true,
            folder_path: format!("g/2026-11/{}", 998_000 + i),
            ..Default::default()
        })
        .collect();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::ArchiveThreadsLoaded {
            tab_id: archive_tab,
            result: Ok((records, vec!["g".to_string()])),
        },
    );
    let out_arc_0 = press_key(&mut shell, &ctx, egui::Key::G, false);
    let arc0_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_archive_card_id(archive_tab, 998_000),
    )
    .expect("archive card 0 focused");
    let arc1_unfocused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_archive_card_id(archive_tab, 998_001),
    )
    .expect("archive card 1 unfocused");
    let tarc0_focused = card_text_layout_snapshot(&out_arc_0, arc0_focused);
    let tarc1_unfocused = card_text_layout_snapshot(&out_arc_0, arc1_unfocused);

    let out_arc_1 = press_key(&mut shell, &ctx, egui::Key::J, false);
    let arc0_unfocused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_archive_card_id(archive_tab, 998_000),
    )
    .expect("archive card 0 unfocused");
    let arc1_focused = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_archive_card_id(archive_tab, 998_001),
    )
    .expect("archive card 1 focused");
    assert_zero_card_shift(
        "Archive #998000 unfocus",
        arc0_focused,
        &tarc0_focused,
        arc0_unfocused,
        &card_text_layout_snapshot(&out_arc_1, arc0_unfocused),
    );
    assert_zero_card_shift(
        "Archive #998001 focus",
        arc1_unfocused,
        &tarc1_unfocused,
        arc1_focused,
        &card_text_layout_snapshot(&out_arc_1, arc1_focused),
    );
}

#[test]
fn test_egui_settings_4chan_x_filters_active_rules_pill_wraps_cleanly_inside_card() {
    use scry_runtime::{SettingsEvent, ShellSettingsMessage};

    fn find_text_rect(output: &egui::FullOutput, needle: &str) -> Option<(egui::Rect, usize)> {
        fn walk(
            shape: &egui::epaint::Shape,
            clip: egui::Rect,
            needle: &str,
        ) -> Option<(egui::Rect, usize)> {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    if t.galley.text().contains(needle) {
                        let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                        if rect.intersects(clip) {
                            return Some((rect, t.galley.rows.len()));
                        }
                    }
                    None
                }
                egui::epaint::Shape::Vec(shapes) => {
                    for s in shapes {
                        if let Some(found) = walk(s, clip, needle) {
                            return Some(found);
                        }
                    }
                    None
                }
                _ => None,
            }
        }
        for clipped in &output.shapes {
            if let Some(found) = walk(&clipped.shape, clipped.clip_rect, needle) {
                return Some(found);
            }
        }
        None
    }

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_settings_4chan_x_active_rules_pill_wrap");
    let _ = open_url_and_settle(
        &mut shell,
        &ctx,
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 720.0)),
        "scry://settings",
    );
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection(format!("{CHAN_PLUGIN_ID}:filters")),
        false,
    ));

    // Test across widths where category buttons + `↺ Clear Category` fill row 1 and force
    // `"0 total active rules"` to wrap onto the next row (`760px`, `860px`, `900px`, and narrow `520px`).
    for width in [520.0_f32, 760.0_f32, 860.0_f32, 900.0_f32] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 760.0));
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );
        let out = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );

        let (subject_rect, _) = find_text_rect(&out, "Subject")
            .unwrap_or_else(|| panic!("missing 'Subject' button at width {width}"));
        let (pill_rect, pill_rows) = find_text_rect(&out, "total active rules")
            .unwrap_or_else(|| panic!("missing 'total active rules' pill at width {width}"));

        // 1. The pill text itself must stay on 1 intact horizontal line (never squished word-per-line at row end).
        assert_eq!(
            pill_rows, 1,
            "Active rules pill squished into {pill_rows} vertical lines instead of wrapping whole pill at width {width}: {pill_rect:?}"
        );
        // 2. Pill must stay strictly inside the settings viewport/card right boundary (16px outer + 16px card margin).
        assert!(
            pill_rect.max.x <= width - 20.0,
            "Active rules pill overflowed card right edge at width {width}: pill_rect={pill_rect:?}"
        );
        // 3. When wrapped to a subsequent row (`pill_rect.min.y > subject_rect.max.y`), it must wrap back to the left edge!
        if pill_rect.min.y > subject_rect.max.y - 2.0 {
            assert!(
                pill_rect.min.x <= subject_rect.max.x + 40.0,
                "Wrapped active rules pill did not start near row left at width {width}: subject={subject_rect:?}, pill={pill_rect:?}"
            );
        }
    }
}

#[test]
fn test_egui_middle_mouse_click_toggles_autoscroll_and_hold_drag_exits_on_release() {
    use scry_plugin_chan::egui_view::ChanEguiView;
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_middle_click_toggle_vs_hold_drag_autoscroll");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let mut sim_time = 1.0_f64;
    let mut run_events = |shell: &mut BrowserShell, events: Vec<egui::Event>| {
        sim_time += 0.04;
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                predicted_dt: 0.04,
                events,
                ..Default::default()
            },
        )
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/999000");
    let posts: Vec<Post> = (0..60_u64)
        .map(|i| Post {
            no: 999_000 + i,
            resto: if i == 0 { 0 } else { 999_000 },
            time: 1_718_000_000 + i,
            name: "Anonymous".to_string(),
            com: Some(format!(
                "Post #{i} line 1<br>line 2<br>line 3<br>line 4<br>line 5"
            )),
            ..Default::default()
        })
        .collect();
    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    let _ = run_events(&mut shell, Vec::new());
    let _ = run_events(&mut shell, Vec::new());

    let origin = egui::pos2(640.0, 300.0);
    let drag_down = egui::pos2(640.0, 480.0);

    // 1. Just clicking middle mouse (press on frame A, release on frame B without dragging):
    //    toggles auto-scroll ON, scrolls when moving mouse, and clicking middle mouse again toggles it OFF!
    let _ = run_events(
        &mut shell,
        vec![
            egui::Event::PointerMoved(origin),
            egui::Event::PointerButton {
                pos: origin,
                button: egui::PointerButton::Middle,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(
        shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .is_some_and(|v| v.is_post_stream_autoscroll_active(tab_id)),
        "Middle mouse press must activate auto-scroll"
    );

    // Release middle mouse within small wheel-click jitter (2px <= 6px threshold) -> stays latched ON!
    let slight_jitter = egui::pos2(origin.x + 1.0, origin.y + 2.0);
    let _ = run_events(
        &mut shell,
        vec![
            egui::Event::PointerMoved(slight_jitter),
            egui::Event::PointerButton {
                pos: slight_jitter,
                button: egui::PointerButton::Middle,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(
        shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .is_some_and(|v| v.is_post_stream_autoscroll_active(tab_id)),
        "Releasing a plain middle-click without dragging must keep auto-scroll latched ON"
    );

    // Move pointer downward without holding any button -> scrolls!
    for _ in 0..6 {
        let _ = run_events(&mut shell, vec![egui::Event::PointerMoved(drag_down)]);
    }
    let toggled_scroll_y = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map_or(0.0, |s| s.scroll_y());
    assert!(
        toggled_scroll_y > 80.0,
        "Toggled auto-scroll must scroll as pointer moves (got {toggled_scroll_y})"
    );

    // Click middle mouse a second time -> toggles auto-scroll OFF!
    let _ = run_events(
        &mut shell,
        vec![egui::Event::PointerButton {
            pos: drag_down,
            button: egui::PointerButton::Middle,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = run_events(
        &mut shell,
        vec![egui::Event::PointerButton {
            pos: drag_down,
            button: egui::PointerButton::Middle,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(
        !shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .is_some_and(|v| v.is_post_stream_autoscroll_active(tab_id)),
        "Second middle-click must toggle auto-scroll OFF"
    );

    // 2. Click-and-hold middle mouse + drag -> scrolls while held, and EXITS as soon as middle mouse is released!
    let before_hold_drag_y = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map_or(0.0, |s| s.scroll_y());

    let _ = run_events(
        &mut shell,
        vec![
            egui::Event::PointerMoved(origin),
            egui::Event::PointerButton {
                pos: origin,
                button: egui::PointerButton::Middle,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    // Hold middle mouse down and drag downward across several frames
    for _ in 0..6 {
        let _ = run_events(&mut shell, vec![egui::Event::PointerMoved(drag_down)]);
    }
    assert!(
        shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .is_some_and(|v| v.is_post_stream_autoscroll_active(tab_id)),
        "Auto-scroll must remain active while middle mouse is held and dragged"
    );
    let during_hold_drag_y = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map_or(0.0, |s| s.scroll_y());
    assert!(
        during_hold_drag_y > before_hold_drag_y + 80.0,
        "Hold-and-drag must scroll while middle mouse is held ({before_hold_drag_y} -> {during_hold_drag_y})"
    );

    // Even if user moves back near origin while STILL holding middle mouse, releasing exits!
    let _ = run_events(&mut shell, vec![egui::Event::PointerMoved(origin)]);
    let _ = run_events(
        &mut shell,
        vec![egui::Event::PointerButton {
            pos: origin,
            button: egui::PointerButton::Middle,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(
        !shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .is_some_and(|v| v.is_post_stream_autoscroll_active(tab_id)),
        "Releasing middle mouse after holding and dragging must immediately exit auto-scroll"
    );

    // Moving pointer further downward after release must NOT scroll!
    let settled_y = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map_or(0.0, |s| s.scroll_y());
    for _ in 0..4 {
        let _ = run_events(&mut shell, vec![egui::Event::PointerMoved(drag_down)]);
    }
    let post_release_y = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map_or(0.0, |s| s.scroll_y());
    assert_eq!(
        settled_y, post_release_y,
        "Scroll offset must stay completely stationary after hold-drag release"
    );

    // 3. Catalog view: exiting toggled auto-scroll by middle-clicking over a catalog card must NOT open a background tab!
    let cat_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/catalog");
    let cat_threads: Vec<CatalogThread> = (0..24_u64)
        .map(|i| CatalogThread {
            no: 999_500 + i,
            time: 1_718_100_000 + i * 60,
            sub: Some(format!("CatAuto_{i}")),
            com: Some("Teaser".to_string()),
            ..Default::default()
        })
        .collect();
    send_egui_catalog_loaded(&mut shell, cat_tab, Ok(vec![CatalogPage {
                page: 1,
                threads: cat_threads,
            }]));
    let _ = run_events(&mut shell, Vec::new());
    let tabs_before = shell.focused_tree().map_or(0, |t| t.nodes.len());
    let cat_card_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 999_500),
    )
    .expect("catalog card 0");
    let margin_pt = egui::pos2(cat_card_rect.min.x - 8.0, cat_card_rect.center().y);

    // Toggle auto-scroll ON in catalog margin
    let _ = run_events(
        &mut shell,
        vec![
            egui::Event::PointerMoved(margin_pt),
            egui::Event::PointerButton {
                pos: margin_pt,
                button: egui::PointerButton::Middle,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: margin_pt,
                button: egui::PointerButton::Middle,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    // Now middle-click directly over `cat_card_rect` to exit auto-scroll -> must NOT open background tab!
    let card_center = cat_card_rect.center();
    let _ = run_events(
        &mut shell,
        vec![
            egui::Event::PointerMoved(card_center),
            egui::Event::PointerButton {
                pos: card_center,
                button: egui::PointerButton::Middle,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_events(
        &mut shell,
        vec![egui::Event::PointerButton {
            pos: card_center,
            button: egui::PointerButton::Middle,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let tabs_after = shell.focused_tree().map_or(0, |t| t.nodes.len());
    assert_eq!(
        tabs_before, tabs_after,
        "Middle-clicking over a catalog card to exit active auto-scroll must not open a background thread"
    );
}

#[test]
fn test_egui_url_visited_thread_auto_default_title_matches_catalog_and_board_index() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_url_thread_auto_default_title");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(
        &mut shell,
        &ctx,
        screen,
        "https://boards.4chan.org/g/thread/720000",
    );
    let op = Post {
        no: 720_000,
        resto: 0,
        time: 1_716_000_000,
        name: "Anonymous".to_string(),
        sub: Some("Systems & Compilers General".to_string()),
        com: Some("Welcome to /scg/".to_string()),
        ..Default::default()
    };
    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(vec![op.clone()])));
    shell.run_headless_frame(&ctx, frame_input());

    let title_now = shell
        .focused_tree()
        .and_then(|t| t.get_node(tab_id))
        .map(|n| n.title.clone())
        .unwrap_or_default();
    assert_eq!(
        title_now,
        format!("/g/ - {}", op.tab_title()),
        "egui URL-visited thread must adopt the same untruncated auto default title as Catalog and Board Index"
    );
    assert!(!title_now.ends_with('…'));
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.get_node(tab_id))
            .and_then(|n| n.parent_id),
        None,
        "Initial Blank tab replaced by URL stays at root"
    );

    // Submitting a second URL while `tab_id` (a root View tab) is active must open as a sibling (`parent_id == None`), not a child!
    let sibling_tid = open_url_and_settle(
        &mut shell,
        &ctx,
        screen,
        "https://boards.4chan.org/v/thread/720999",
    );
    assert_ne!(sibling_tid, tab_id);
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.get_node(sibling_tid))
            .and_then(|n| n.parent_id),
        None,
        "egui URL submitted from a root View tab must open as a root sibling, not a child"
    );
}

#[test]
fn test_egui_returning_to_main_post_from_many_nested_posts_scrolls_main_content_into_view() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_return_to_main_post_from_nested");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/930000");

    // Post #930000 has a normal-height OP body (~140px), quoted by 18 multi-line replies
    // (#930001..=#930018) so expanding nested replies makes #930000's outer card > 2,200px tall
    // (over 3x the 720px viewport height!), plus a trailing post #930019 below it.
    let mut posts = vec![Post {
        no: 930_000,
        resto: 0,
        time: 1_716_930_000,
        name: "Anonymous".to_string(),
        sub: Some("Main Post Content Anchor".to_string()),
        com: Some(
            "OP main post line 1.<br>OP main post line 2.<br>OP main post line 3.".to_string(),
        ),
        ..Default::default()
    }];
    for i in 1..=18_u64 {
        let no = 930_000 + i;
        posts.push(Post {
            no,
            resto: 930_000,
            time: 1_716_930_000 + i,
            name: "Anonymous".to_string(),
            com: Some(format!(
                "&gt;&gt;930000 Nested reply #{i} line 1.<br>\
                 Nested reply #{i} line 2.<br>\
                 Nested reply #{i} line 3.<br>\
                 Nested reply #{i} line 4.<br>\
                 Nested reply #{i} line 5."
            )),
            ..Default::default()
        });
    }
    posts.push(Post {
        no: 930_019,
        resto: 930_000,
        time: 1_716_930_019,
        name: "Anonymous".to_string(),
        com: Some("Trailing unquoted post #930019.".to_string()),
        ..Default::default()
    });

    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    shell.run_headless_frame(&ctx, frame_input());

    let press_key = |shell: &mut BrowserShell, key: egui::Key, shift: bool| {
        let modifiers = egui::Modifiers {
            shift,
            ..Default::default()
        };
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
        );
        for _ in 0..4 {
            shell.run_headless_frame(&ctx, frame_input());
        }
    };

    // Expand all 18 nested replies under #930000 with `c`
    press_key(&mut shell, egui::Key::C, false);
    let op_outer_rect =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 930_000))
            .expect("OP outer card mounted");
    assert!(
        op_outer_rect.height() > 1600.0,
        "18 expanded nested posts must make #930000 outer card much taller than viewport (got {:.1}px)",
        op_outer_rect.height()
    );

    // 1. Step `J` (`NavigateNextNested`) onto first nested post `[930000, 930001]`, then press `K`
    // (`NavigatePrevNested`) to return to main post #930000 (`sub_focus == None`):
    // Must keep #930000's main post content at the top of the viewport instead of scrolling to the
    // bottom of the 18 nested posts!
    press_key(&mut shell, egui::Key::J, true);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.focused_nested_path().map(<[u64]>::to_vec)),
        Some(vec![930_000, 930_001])
    );
    press_key(&mut shell, egui::Key::K, true);
    {
        let sess = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab session");
        assert_eq!(sess.focused_nested_path(), None);
        let op_rect_after_k = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 930_000),
        )
        .expect("OP mounted after K");
        assert!(
            op_rect_after_k.min.y >= 20.0 && op_rect_after_k.min.y < 260.0,
            "stepping K back to main post must keep main post content in view near top (got op_rect.min.y={:.1}, scroll_y={:.1})!",
            op_rect_after_k.min.y,
            sess.scroll_y()
        );
    }

    // 2. Step `J` 18 times down to the very last nested post `[930000, 930018]` (scrolling main post
    // content > 1,000px above the top of the viewport), then press `J` once more to wrap back to
    // main post #930000 (`sub_focus == None`): must scroll back UP to put main post content in view!
    for _ in 0..18 {
        press_key(&mut shell, egui::Key::J, true);
    }
    {
        let sess = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab session at bottom nested");
        assert_eq!(sess.focused_nested_path(), Some(&[930_000, 930_018][..]));
        assert!(
            sess.scroll_y() > 800.0,
            "navigating to 18th nested post must scroll deep down into nested posts (got scroll_y={:.1})",
            sess.scroll_y()
        );
    }
    press_key(&mut shell, egui::Key::J, true);
    {
        let sess = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab session after J wrap to main post");
        assert_eq!(sess.focused_nested_path(), None);
        let op_rect_after_wrap = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 930_000),
        )
        .expect("OP mounted after J wrap");
        assert!(
            op_rect_after_wrap.min.y >= 20.0 && op_rect_after_wrap.min.y < 260.0,
            "wrapping J from bottom nested post back to main post must scroll main post content into view (got op_rect.min.y={:.1}, scroll_y={:.1})!",
            op_rect_after_wrap.min.y,
            sess.scroll_y()
        );
    }

    // 3. Also test when focus is on `[930000, 930001]` while user manually scrolled to the bottom of
    // the nested posts, then presses `K` to return to main post #930000: must scroll UP to put main
    // post content in view!
    press_key(&mut shell, egui::Key::J, true);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.focused_nested_path().map(<[u64]>::to_vec)),
        Some(vec![930_000, 930_001])
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::NestedPostFocused(vec![
            930_000, 930_001,
        ])),
    );
    // Step `h` back to root #930000, then `j` to root post #930001 below #930000, then `k`
    // (`NavigatePrev`) back onto #930000: must scroll UP to put main post content in view!
    press_key(&mut shell, egui::Key::H, false);
    press_key(&mut shell, egui::Key::J, false);
    {
        let sess = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab session on #930001");
        assert_eq!(sess.focused_idx(), 1);
        assert!(
            sess.scroll_y() > 800.0,
            "stepping j past 18-nested-reply OP to #930001 must scroll past OP's nested replies (got scroll_y={:.1})",
            sess.scroll_y()
        );
    }
    press_key(&mut shell, egui::Key::K, false);
    {
        let sess = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab session after k back to #930000");
        assert_eq!(sess.focused_idx(), 0);
        assert_eq!(sess.focused_nested_path(), None);
        let op_rect_after_prev = scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 930_000),
        )
        .expect("OP mounted after k");
        assert!(
            op_rect_after_prev.min.y >= 20.0 && op_rect_after_prev.min.y < 260.0,
            "stepping k onto main post #930000 must put main post content in view instead of scrolling to bottom of nested posts (got op_rect.min.y={:.1}, scroll_y={:.1})!",
            op_rect_after_prev.min.y,
            sess.scroll_y()
        );
    }
}

#[test]
fn test_egui_one_to_one_expanded_image_2d_middle_click_autoscroll() {
    use scry_core::MediaExpansionMode;
    use scry_plugin_chan::egui_view::ChanEguiView;
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_1to1_expanded_image_2d_autoscroll");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 760.0));
    let mut sim_time = 1.0_f64;
    let mut run_events = |shell: &mut BrowserShell, events: Vec<egui::Event>| {
        sim_time += 0.04;
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                predicted_dt: 0.04,
                events,
                ..Default::default()
            },
        )
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/950000");

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 95, image::Rgb([55, 115, 195]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };
    // Oversized 1500x1200 image: overflows BOTH horizontally (1500 > ~732) and vertically (1200 > 760)!
    let full_png = {
        use image::ImageEncoder as _;
        let img = image::RgbImage::from_pixel(1500, 1200, image::Rgb([90, 200, 140]));
        let mut buf = Vec::new();
        let enc = image::codecs::png::PngEncoder::new_with_quality(
            &mut buf,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::NoFilter,
        );
        enc.write_image(
            img.as_raw(),
            1500,
            1200,
            image::ExtendedColorType::Rgb8,
        )
        .expect("encode fast png");
        buf
    };

    let op_time = 1_717_950_000_u64;
    let tim = 1_717_950_000_001_u64;
    let posts = vec![
        Post {
            no: 950_000,
            resto: 0,
            time: op_time,
            name: "Anonymous".to_string(),
            com: Some("1:1 2D autoscroll OP".to_string()),
            tim: Some(tim),
            filename: Some("huge_diagram".to_string()),
            ext: Some(".png".to_string()),
            w: Some(1500),
            h: Some(1200),
            tn_w: Some(125),
            tn_h: Some(95),
            fsize: Some(640_000),
            ..Default::default()
        },
        Post {
            no: 950_001,
            resto: 950_000,
            time: op_time + 1,
            name: "Anonymous".to_string(),
            com: Some("Reply below".to_string()),
            ..Default::default()
        },
    ];
    let thread = Thread::new(posts);
    {
        let store = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").repo.maintenance().archive().clone();
        store
            .save_thread("g", 950_000, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, 950_000);
        std::fs::create_dir_all(tdir.join("thumbnails")).expect("thumb dir");
        std::fs::write(tdir.join("thumbnails").join(format!("{tim}s.jpg")), &thumb_jpg)
            .expect("write thumb");
        std::fs::write(tdir.join(format!("{tim}.png")), &full_png).expect("write full");
        store.invalidate_negative_caches();
    }

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    let _ = run_events(&mut shell, Vec::new());

    // Press `z` (`ToggleMediaZoom`) to expand #950000 directly into 1:1 `FullResolution` mode
    let _ = run_events(
        &mut shell,
        vec![egui::Event::Key {
            key: egui::Key::Z,
            physical_key: Some(egui::Key::Z),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    for _ in 0..4 {
        let _ = run_events(&mut shell, Vec::new());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.media_expansion_mode_at_path(&[950_000])),
        Some(MediaExpansionMode::FullResolution)
    );

    let op_card =
        scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_post_card_id(tab_id, 950_000))
            .expect("OP card rect");
    let img_origin = egui::pos2(op_card.min.x + 220.0, op_card.min.y + 220.0);

    // Middle-click (press + release) inside the 1:1 expanded image -> latches 2D autoscroll ON!
    let _ = run_events(
        &mut shell,
        vec![
            egui::Event::PointerMoved(img_origin),
            egui::Event::PointerButton {
                pos: img_origin,
                button: egui::PointerButton::Middle,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let _ = run_events(
        &mut shell,
        vec![egui::Event::PointerButton {
            pos: img_origin,
            button: egui::PointerButton::Middle,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );

    let hscroll_id = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_autoscroll_hscroll_id(tab_id))
        .expect("middle-click inside 1:1 expanded image must bind target_hscroll_id");
    assert_eq!(scry_egui::media_hscroll_offset_by_id_hash(&ctx, hscroll_id), 0.0);

    // Move pointer diagonally right + down -> BOTH horizontal image scroll_x AND vertical stream scroll_y advance!
    let diag_pt = egui::pos2(img_origin.x + 180.0, img_origin.y + 160.0);
    for _ in 0..6 {
        let _ = run_events(&mut shell, vec![egui::Event::PointerMoved(diag_pt)]);
    }

    let scroll_x = scry_egui::media_hscroll_offset_by_id_hash(&ctx, hscroll_id);
    let scroll_y = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map_or(0.0, |s| s.scroll_y());
    assert!(
        scroll_x > 80.0,
        "2D autoscroll inside 1:1 expanded image must pan horizontally (got scroll_x={scroll_x:.1})"
    );
    assert!(
        scroll_y > 60.0,
        "2D autoscroll inside 1:1 expanded image must also scroll vertically (got scroll_y={scroll_y:.1})"
    );

    // Move pointer purely left (`dy == 0`, `dx < 0`) -> pans back left horizontally without collapsing image!
    let left_pt = egui::pos2(img_origin.x - 180.0, img_origin.y);
    for _ in 0..4 {
        let _ = run_events(&mut shell, vec![egui::Event::PointerMoved(left_pt)]);
    }
    let scroll_x_after_left = scry_egui::media_hscroll_offset_by_id_hash(&ctx, hscroll_id);
    assert!(
        scroll_x_after_left < scroll_x - 30.0,
        "moving pointer left of autoscroll origin must pan 1:1 image back left ({scroll_x:.1} -> {scroll_x_after_left:.1})"
    );

    // Click middle mouse again -> cancels autoscroll cleanly without collapsing the 1:1 image!
    let _ = run_events(
        &mut shell,
        vec![
            egui::Event::PointerButton {
                pos: left_pt,
                button: egui::PointerButton::Middle,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: left_pt,
                button: egui::PointerButton::Middle,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(
        !shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .is_some_and(|v| v.is_post_stream_autoscroll_active(tab_id)),
        "second middle-click must exit 1:1 autoscroll"
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.media_expansion_mode_at_path(&[950_000])),
        Some(MediaExpansionMode::FullResolution),
        "exiting autoscroll must keep 1:1 expanded image open"
    );
}

#[test]
fn test_egui_post_110426552_media_expand_ui_scale_and_collapse_dimensions() {
    use scry_core::{MediaKey, ShellCommand};
    use scry_plugin_chan::egui_view::ChanEguiView;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_post_110426552_expand_scale_collapse");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1920.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/110413134");
    let thread = Thread::new(vec![
        Post {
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
        },
        Post {
            no: 110_426_552,
            resto: 110_413_134,
            time: 1_795_568_224,
            name: "Anonymous".to_string(),
            com: Some("Reply #110426552 with 759x508 png".to_string()),
            tim: Some(1_795_568_224_387_961),
            filename: Some("reply_759x508".to_string()),
            ext: Some(".png".to_string()),
            w: Some(759),
            h: Some(508),
            tn_w: Some(125),
            tn_h: Some(83),
            fsize: Some(536_855),
            ..Default::default()
        },
    ]);

    let store = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .maintenance()
        .archive()
        .clone();
    store
        .save_thread("g", 110_413_134, &thread)
        .expect("save thread");
    let tdir = store.resolve_thread_dir("g", 1_795_456_923, 110_413_134);
    std::fs::create_dir_all(tdir.join("thumbnails")).expect("mkdir thumbnails");
    image::RgbImage::from_pixel(125, 83, image::Rgb([20, 90, 230]))
        .save(tdir.join("thumbnails/1795568224387961s.jpg"))
        .expect("write thumb");
    store.invalidate_negative_caches();

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(4));
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let thumb_rect = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(tab_id, 110_426_552, None))
        .expect("initial thumb rect");
    assert!(
        (thumb_rect.width() - 200.0).abs() < 2.0 && (thumb_rect.height() - 133.0).abs() < 2.0,
        "Initial egui #110426552 thumbnail must be 200x133, got {:?}",
        thumb_rect.size()
    );

    // Expand while missing on disk, then deliver OriginalMediaDownloaded
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ToggleExpandMedia(vec![
            110_426_552,
        ])),
    );
    let _ = shell.run_headless_frame(&ctx, raw());

    let orig_path = tdir.join("1795568224387961.png");
    {
        use image::ImageEncoder as _;
        let img = image::RgbImage::from_pixel(759, 508, image::Rgb([10, 220, 70]));
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new_with_quality(
            &mut buf,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::NoFilter,
        )
        .write_image(img.as_raw(), 759, 508, image::ExtendedColorType::Rgb8)
        .expect("encode png");
        std::fs::write(&orig_path, buf).expect("write orig png");
    }
    store.invalidate_negative_caches();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::OriginalMediaDownloaded {
            tab_id,
            post_no: 110_426_552,
            result: Ok(MediaKey::Disk(orig_path)),
        },
    );
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(4));
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let exp_rect = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(tab_id, 110_426_552, None))
        .expect("expanded media rect");
    assert!(
        (exp_rect.width() - 759.0).abs() < 2.0 && (exp_rect.height() - 508.0).abs() < 2.0,
        "Expanded egui #110426552 must be 759x508, got {:?}",
        exp_rect.size()
    );

    // Step UI scale up to 1.4x and verify expanded media stays bounded inside viewport height
    for _ in 0..4 {
        shell.execute_shell_command(None, ShellCommand::IncreaseUiScale);
    }
    for _ in 0..4 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let vp_h_1_4x = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map_or(0.0, |s| s.viewport_height());
    let scaled_rect = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(tab_id, 110_426_552, None))
        .expect("scaled media rect");
    assert!(
        scaled_rect.width() <= 759.5 && scaled_rect.height() <= vp_h_1_4x - 80.0,
        "Scaled egui #110426552 ({:?}) must fit inside scaled viewport height ({vp_h_1_4x:.1})",
        scaled_rect.size()
    );

    // Collapse back to thumbnail -> must restore 200x133
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ToggleExpandMedia(vec![
            110_426_552,
        ])),
    );
    for _ in 0..4 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let col_rect = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(tab_id, 110_426_552, None))
        .expect("collapsed media rect");
    assert!(
        (col_rect.width() - thumb_rect.width()).abs() < 2.0
            && (col_rect.height() - thumb_rect.height()).abs() < 2.0,
        "Collapsed egui #110426552 must return to 200x133, got {:?}",
        col_rect.size()
    );
}

#[test]
fn test_egui_gallery_tight_vs_fixed_layout_and_pill_size_spacing_invariance() {
    use scry_plugin_chan::egui_view::egui_gallery_card_id;
    use scry_plugin_chan::model::session::ThreadViewMode;
    use scry_plugin_chan::model::settings::{GalleryLayoutMode, SettingsMessage};

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_gallery_tight_fixed_pills");
    // Viewport wide enough for 4 columns (`4 * 190 + 3 * 12 + 32 = 828px` + sidebar `250px` -> `1180px`)
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1180.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/770000");

    let make_post = |no: u64, tim: u64, ext: &str, tn_w: u32, tn_h: u32, spoiler: bool| Post {
        no,
        resto: if no == 770_000 { 0 } else { 770_000 },
        time: 1_720_000_000,
        name: "Anonymous".to_string(),
        tim: Some(tim),
        filename: Some(format!("clip_{no}")),
        ext: Some(ext.to_string()),
        w: Some(tn_w * 8),
        h: Some(tn_h * 8),
        tn_w: Some(tn_w),
        tn_h: Some(tn_h),
        fsize: Some(1_500_000),
        spoiler: spoiler.then_some(1),
        ..Default::default()
    };

    let thread = Thread::new(vec![
        make_post(770_000, 1_720_000_000_000, ".jpg", 125, 70, false),
        make_post(770_001, 1_720_000_001_000, ".gif", 125, 70, false),
        make_post(770_002, 1_720_000_002_000, ".webm", 125, 70, false),
        make_post(770_003, 1_720_000_003_000, ".mp4", 125, 70, true),
        make_post(770_004, 1_720_000_004_000, ".png", 70, 125, false),
        make_post(770_005, 1_720_000_005_000, ".webm", 70, 125, false),
    ]);

    let store = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .maintenance()
        .archive()
        .clone();
    store
        .save_thread("g", 770_000, &thread)
        .expect("save thread");
    let tdir = store.resolve_thread_dir("g", 1_720_000_000, 770_000);
    // Seed local MP4 & WEBM originals via `write_media_file` so #770003 and #770005 render `💾 Local` pills!
    store
        .write_media_file(
            &tdir.join("1720000003000.mp4"),
            b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom",
        )
        .expect("write local mp4");
    store
        .write_media_file(
            &tdir.join("1720000005000.webm"),
            b"\x1A\x45\xDF\xA3\x01\x00\x00\x00\x00\x00\x00\x1Fwebm",
        )
        .expect("write local webm");

    send_egui_thread_loaded(&mut shell, tab_id, Ok(thread));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(
            ThreadViewMode::Gallery,
        )),
    );
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let card_rect = |c: &egui::Context, no: u64| -> egui::Rect {
        c.data(|d| d.get_temp::<egui::Rect>(egui_gallery_card_id(tab_id, no)))
            .unwrap_or_else(|| panic!("expected egui gallery card rect for #{no}"))
    };

    // 1. Default `GalleryLayoutMode::Tight`:
    //    - Row 0 has #770000 (.jpg), #770001 (.gif), #770002 (.webm), #770003 (.mp4 + spoiler + Local)
    //    - All 4 cards MUST have identical width (190.0) and identical height despite extra pills!
    let r0 = card_rect(&ctx, 770_000);
    let r1 = card_rect(&ctx, 770_001);
    let r2 = card_rect(&ctx, 770_002);
    let r3 = card_rect(&ctx, 770_003);
    let r4_portrait = card_rect(&ctx, 770_004);
    let r5_portrait_pills = card_rect(&ctx, 770_005);

    for (no, r) in [(770_001, r1), (770_002, r2), (770_003, r3)] {
        assert!(
            (r.width() - r0.width()).abs() < 0.1 && (r.height() - r0.height()).abs() < 0.1,
            "Gallery card #{no} with pills changed size! got {:?} vs plain jpg {:?}",
            r.size(),
            r0.size()
        );
    }
    assert!(
        (r5_portrait_pills.size() - r4_portrait.size()).length() < 0.1,
        "Portrait card with WEBM + Local pills must match plain portrait card size! {:?} vs {:?}",
        r5_portrait_pills.size(),
        r4_portrait.size()
    );
    assert!(
        r0.height() < r4_portrait.height() - 40.0,
        "Tight gallery mode must keep landscape cards shorter than portrait cards ({:?} vs {:?})",
        r0.size(),
        r4_portrait.size()
    );
    // Horizontal spacing = 12px, vertical row spacing = 12px
    assert!((r1.min.x - r0.max.x - 12.0).abs() < 0.5);
    assert!((r2.min.x - r1.max.x - 12.0).abs() < 0.5);
    assert!((r4_portrait.min.y - r0.max.y - 12.0).abs() < 0.5);

    // 2. Switch to `GalleryLayoutMode::Fixed` via plugin settings message:
    //    - Every card (landscape, portrait, 0 pills, 3 pills) has exact uniform width & height!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::GalleryLayoutModeSelected(
            GalleryLayoutMode::Fixed,
        )),
    );
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let f0 = card_rect(&ctx, 770_000);
    let f3 = card_rect(&ctx, 770_003);
    let f4 = card_rect(&ctx, 770_004);
    let f5 = card_rect(&ctx, 770_005);
    for (no, fr) in [(770_003, f3), (770_004, f4), (770_005, f5)] {
        assert!(
            (fr.width() - f0.width()).abs() < 0.1 && (fr.height() - f0.height()).abs() < 0.1,
            "Fixed gallery mode card #{no} must match uniform fixed size! got {:?} vs {:?}",
            fr.size(),
            f0.size()
        );
    }
}

#[test]
fn test_egui_catalog_tight_vs_fixed_layout_and_title_ratio_invariance() {
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};
    use scry_plugin_chan::model::settings::{GalleryLayoutMode, SettingsMessage};

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_catalog_tight_fixed_title_ratio");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let cat_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/catalog");

    let long_body = "Line one of catalog teaser comment with plenty of text for wrapping. \
        Line two continues across the card width cleanly. \
        Line three keeps going with >greentext and details. \
        Line four adds even more commentary beyond six rows. \
        Line five overflows any normal catalog preview box. \
        Line six and seven ensure ellipsis truncation kicks in.";

    let threads = vec![
        // #780000: 16:9 landscape, NO title, full long comment
        CatalogThread {
            no: 780_000,
            time: 1_715_200_000,
            tim: Some(1_715_200_000_000),
            ext: Some(".jpg".to_string()),
            tn_w: Some(150),
            tn_h: Some(84),
            w: Some(1920),
            h: Some(1080),
            sub: None,
            com: Some(long_body.to_string()),
            replies: Some(14),
            images: Some(4),
            ..Default::default()
        },
        // #780001: 16:9 landscape, WITH multi-line title + sticky + closed, full long comment
        CatalogThread {
            no: 780_001,
            time: 1_715_200_060,
            tim: Some(1_715_200_001_000),
            ext: Some(".png".to_string()),
            tn_w: Some(150),
            tn_h: Some(84),
            w: Some(1920),
            h: Some(1080),
            sticky: Some(1),
            closed: Some(1),
            sub: Some("Multi-word Catalog Subject Header Line".to_string()),
            com: Some(long_body.to_string()),
            replies: Some(250),
            images: Some(88),
            ..Default::default()
        },
        // #780002: 16:9 landscape, short 1-line comment, no title
        CatalogThread {
            no: 780_002,
            time: 1_715_200_120,
            tim: Some(1_715_200_002_000),
            ext: Some(".jpg".to_string()),
            tn_w: Some(150),
            tn_h: Some(84),
            w: Some(1920),
            h: Some(1080),
            sub: None,
            com: Some("Short teaser".to_string()),
            replies: Some(2),
            images: Some(1),
            ..Default::default()
        },
        // #780003: 1:1 square, title only, empty comment
        CatalogThread {
            no: 780_003,
            time: 1_715_200_180,
            tim: Some(1_715_200_003_000),
            ext: Some(".webp".to_string()),
            tn_w: Some(150),
            tn_h: Some(150),
            w: Some(800),
            h: Some(800),
            sub: Some("Square Image Thread".to_string()),
            com: None,
            replies: Some(9),
            images: Some(3),
            ..Default::default()
        },
        // #780004 (row 1): 9:16 portrait, 3-line title, long comment, sticky + closed
        CatalogThread {
            no: 780_004,
            time: 1_715_200_240,
            tim: Some(1_715_200_004_000),
            ext: Some(".png".to_string()),
            tn_w: Some(84),
            tn_h: Some(150),
            w: Some(1080),
            h: Some(1920),
            sticky: Some(1),
            closed: Some(1),
            sub: Some(
                "Verbose Three Line Catalog Subject Header With Plenty Of Words Here".to_string(),
            ),
            com: Some(long_body.to_string()),
            replies: Some(500),
            images: Some(210),
            ..Default::default()
        },
        // #780005 (row 1): text-only OP (no file), empty title, empty comment
        CatalogThread {
            no: 780_005,
            time: 1_715_200_300,
            sub: None,
            com: None,
            replies: Some(0),
            images: Some(0),
            ..Default::default()
        },
    ];

    {
        let store = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .repo
            .maintenance()
            .archive()
            .clone();
        let thumbs_dir = store.thread_thumbnails_dir("g", 1_715_200_000, 780_000);
        let mut thumb_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            150,
            84,
            image::Rgba([40, 120, 220, 255]),
        ))
        .write_to(
            &mut std::io::Cursor::new(&mut thumb_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode catalog thumb");
        store
            .write_media_file(&thumbs_dir.join("1715200000000s.jpg"), &thumb_bytes)
            .expect("write catalog thumb");
    }

    send_egui_catalog_loaded(&mut shell, cat_tab, Ok(vec![CatalogPage { page: 1, threads }]));
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let cat_rect = |ctx: &egui::Context, no: u64| {
        scry_egui::card_rect_by_id(ctx, scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, no))
            .unwrap_or_else(|| panic!("expected catalog card rect for #{no}"))
    };

    // 1. Default `GalleryLayoutMode::Tight`:
    //    - Full-teaser 16:9 card WITH title + sticky/closed (#780001) has exact same size as WITHOUT title (#780000).
    //    - Short 1-line comment card (#780002) shrinks tighter than 6-row teaser card (#780000).
    //    - 16:9 landscape card (#780000) hugs 84px thumbnail height vs 150px portrait card (#780004).
    let t0 = cat_rect(&ctx, 780_000);
    let t1 = cat_rect(&ctx, 780_001);
    let t2_short = cat_rect(&ctx, 780_002);
    let t4_portrait = cat_rect(&ctx, 780_004);

    assert!(
        (t0.width() - 186.0).abs() < 0.5 && (t1.width() - 186.0).abs() < 0.5,
        "Catalog cards must stay 186px wide: {:?}, {:?}",
        t0.size(),
        t1.size()
    );
    assert!(
        (t0.height() - t1.height()).abs() < 0.1,
        "Having a multi-line title + sticky/closed must not inflate full-teaser card height in Tight mode! {:?} vs {:?}",
        t0.size(),
        t1.size()
    );
    assert!(
        t2_short.height() < t0.height() - 30.0,
        "Tight catalog mode must shrink around 1-line comments ({:?} vs {:?})",
        t2_short.size(),
        t0.size()
    );
    assert!(
        t0.height() < t4_portrait.height() - 40.0,
        "Tight catalog mode must hug 16:9 thumbnail height vs 9:16 portrait ({:?} vs {:?})",
        t0.size(),
        t4_portrait.size()
    );
    assert!((t1.min.x - t0.max.x - 12.0).abs() < 0.5);

    // 2. Switch to `GalleryLayoutMode::Fixed`:
    //    - Every single card (16:9, 1:1, 9:16, no-file, title/no-title, empty/short/long comment)
    //      has 100% identical width & height and uniform 12px horizontal & vertical grid spacing!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::GalleryLayoutModeSelected(
            GalleryLayoutMode::Fixed,
        )),
    );
    let mut out_fixed = shell.run_headless_frame(&ctx, raw());
    for _ in 0..3 {
        out_fixed = shell.run_headless_frame(&ctx, raw());
    }

    let f0 = cat_rect(&ctx, 780_000);
    let f1 = cat_rect(&ctx, 780_001);
    let f2 = cat_rect(&ctx, 780_002);
    let f3 = cat_rect(&ctx, 780_003);
    let f4 = cat_rect(&ctx, 780_004);
    let f5 = cat_rect(&ctx, 780_005);

    // Verify Fixed catalog mode paints NO background fill box (`bg_input`) in the 150x150 media
    // slot / letterbox spacing of loaded thumbnail card #780000!
    let bg_input = shell.content_palette().bg_input;
    let slot_zone = egui::Rect::from_min_max(
        egui::pos2(f0.min.x + 4.0, f0.min.y + 4.0),
        egui::pos2(f0.max.x - 4.0, f0.min.y + 160.0),
    );
    fn has_untextured_bg_input_rect_in_slot(
        shapes: &[egui::epaint::ClippedShape],
        zone: egui::Rect,
        bg_input: egui::Color32,
    ) -> bool {
        fn walk(
            shape: &egui::epaint::Shape,
            zone: egui::Rect,
            bg_input: egui::Color32,
        ) -> bool {
            match shape {
                egui::epaint::Shape::Rect(r) => {
                    r.brush.is_none() && r.fill == bg_input && zone.contains_rect(r.rect)
                }
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| walk(s, zone, bg_input)),
                _ => false,
            }
        }
        shapes.iter().any(|c| walk(&c.shape, zone, bg_input))
    }
    assert!(
        !has_untextured_bg_input_rect_in_slot(&out_fixed.shapes, slot_zone, bg_input),
        "Fixed catalog card with loaded thumbnail must NOT paint a background color in the 150x150 image slot/spacing!"
    );

    for (no, fr) in [
        (780_001, f1),
        (780_002, f2),
        (780_003, f3),
        (780_004, f4),
        (780_005, f5),
    ] {
        assert!(
            (fr.width() - f0.width()).abs() < 0.1 && (fr.height() - f0.height()).abs() < 0.1,
            "Fixed catalog mode card #{no} must match uniform fixed size! got {:?} vs {:?}",
            fr.size(),
            f0.size()
        );
    }
    assert!((f1.min.x - f0.max.x - 12.0).abs() < 0.5);
    assert!((f4.min.y - f0.max.y - 12.0).abs() < 0.5);
    assert!((f5.min.y - f1.max.y - 12.0).abs() < 0.5);
}

#[test]
fn test_thread_toolbar_all_posts_filter_stays_on_single_row_when_room_exists() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_thread_toolbar_all_posts_no_early_wrap");
    let wide_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1700.0, 860.0));
    let raw_for = |rect: egui::Rect| egui::RawInput {
        screen_rect: Some(rect),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, wide_screen, "/g/thread/790100");
    let posts = vec![
        Post {
            no: 790_100,
            resto: 0,
            time: 1_710_500_000,
            now: Some("03/15/24(Fri)10:00:00".to_string()),
            name: "Anonymous".to_string(),
            com: Some("Toolbar layout test OP".to_string()),
            tim: Some(1_710_500_000_000),
            filename: Some("test".to_string()),
            ext: Some(".png".to_string()),
            w: Some(800),
            h: Some(600),
            tn_w: Some(125),
            tn_h: Some(94),
            fsize: Some(42_000),
            ..Default::default()
        },
        Post {
            no: 790_101,
            resto: 790_100,
            time: 1_710_500_010,
            now: Some("03/15/24(Fri)10:00:10".to_string()),
            name: "Anonymous".to_string(),
            com: Some("Toolbar layout test reply".to_string()),
            ..Default::default()
        },
    ];
    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));

    fn find_text_rect_substr(
        shapes: &[egui::epaint::ClippedShape],
        needle: &str,
    ) -> Option<egui::Rect> {
        fn walk(shape: &egui::epaint::Shape, needle: &str) -> Option<egui::Rect> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text().contains(needle) => {
                    Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
                _ => None,
            }
        }
        shapes.iter().find_map(|c| walk(&c.shape, needle))
    }

    // 1. 1700px window (sidebar open): ALL left & right toolbar controls (including 💾 Archive + ⬇ Archive Full) fit on Row 0
    //    (previously 55%/45% capped right_ui to ~545px and wrapped "All Posts" onto Row 2!).
    let out_wide = shell.run_headless_frame(&ctx, raw_for(wide_screen));
    let shot_wide = find_text_rect_substr(&out_wide.shapes, "📸 Thread").expect("📸 Thread");
    let all_wide = find_text_rect_substr(&out_wide.shapes, "All Posts").expect("All Posts");
    let auto_wide = find_text_rect_substr(&out_wide.shapes, "⏱ Auto").expect("⏱ Auto");
    assert!(
        (all_wide.center().y - shot_wide.center().y).abs() < 3.0
            && (auto_wide.center().y - shot_wide.center().y).abs() < 3.0,
        "At 1700px, All Posts ({all_wide:?}) and ⏱ Auto ({auto_wide:?}) must share Row 0 with 📸 Thread ({shot_wide:?})"
    );
    assert!(all_wide.min.x > shot_wide.max.x);
    assert!(auto_wide.max.x > 1660.0, "Rightmost toolbar control must be right-aligned: {auto_wide:?}");

    // 2. 1560px window (sidebar open): ⏱ Auto wraps to Row 2, while All Posts, 📷 Images,
    //    🖼 Gallery, ✓ Selected, Filter, and ↻ Refresh all fit and stay right-aligned on Row 0!
    let med_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1560.0, 860.0));
    let out_med = shell.run_headless_frame(&ctx, raw_for(med_screen));
    let shot_med = find_text_rect_substr(&out_med.shapes, "📸 Thread").expect("📸 Thread");
    let all_med = find_text_rect_substr(&out_med.shapes, "All Posts").expect("All Posts");
    let images_med = find_text_rect_substr(&out_med.shapes, "📷 Images").expect("📷 Images");
    let gallery_med = find_text_rect_substr(&out_med.shapes, "🖼 Gallery").expect("🖼 Gallery");
    let refresh_med = find_text_rect_substr(&out_med.shapes, "↻ Refresh").expect("↻ Refresh");
    for (label, rect) in [
        ("All Posts", all_med),
        ("📷 Images", images_med),
        ("🖼 Gallery", gallery_med),
        ("↻ Refresh", refresh_med),
    ] {
        assert!(
            (rect.center().y - shot_med.center().y).abs() < 3.0,
            "At 1360px, {label} ({rect:?}) wrapped early instead of staying on Row 0 with 📸 Thread ({shot_med:?})"
        );
    }
    assert!(all_med.min.x > shot_med.max.x);
    assert!(refresh_med.max.x > 1520.0, "Fitting Row 0 controls must stay right-aligned: {refresh_med:?}");

    // 3. 1160px window (sidebar open): only All Posts + 📷 Images fit after
    //    📸 Thread (with 💾 Archive + ⬇ Archive Full), and All Posts MUST still stay on Row 0 while rightmost controls wrap!
    let narrow_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1160.0, 860.0));
    let out_narrow = shell.run_headless_frame(&ctx, raw_for(narrow_screen));
    let shot_narrow = find_text_rect_substr(&out_narrow.shapes, "📸 Thread").expect("📸 Thread");
    let all_narrow = find_text_rect_substr(&out_narrow.shapes, "All Posts").expect("All Posts");
    let refresh_narrow = find_text_rect_substr(&out_narrow.shapes, "↻ Refresh").expect("↻ Refresh");
    assert!(
        (all_narrow.center().y - shot_narrow.center().y).abs() < 3.0,
        "At 1160px, All Posts ({all_narrow:?}) wrapped early despite room after 📸 Thread ({shot_narrow:?})"
    );
    assert!(all_narrow.min.x > shot_narrow.max.x);
    assert!(
        refresh_narrow.center().y > shot_narrow.center().y + 15.0,
        "At 1160px, rightmost ↻ Refresh ({refresh_narrow:?}) should wrap onto Row 2"
    );
}

#[test]
fn test_egui_container_child_refresh_never_flashes_blank_or_loses_selected_post_and_scroll() {
    use scry_egui::ShellCommand;
    use scry_plugin_chan::egui_view::ChanEguiView;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_container_child_refresh_stability");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let wid = shell.workspace().focused_id().expect("wid");
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    // Create 2 interleaved child threads (700 + 700 = 1,400 merged posts > VirtualList's 1,000-row limit).
    let child1_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/810000");
    let t1_posts: Vec<Post> = (0..700_u64)
        .map(|i| {
            let no = 810_000 + i;
            Post {
                no,
                resto: if i == 0 { 0 } else { 810_000 },
                time: 1_720_000_000 + i * 20,
                name: "Anonymous".to_string(),
                sub: (i == 0).then(|| "Child Thread Alpha".to_string()),
                com: Some(format!(
                    "container-alpha-marker-{no} discussion line one<br>second line of post {no}"
                )),
                ..Default::default()
            }
        })
        .collect();
    let t1 = Thread::new(t1_posts.clone());
    {
        let store = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .repo
            .maintenance()
            .archive()
            .clone();
        store.save_thread("g", 810_000, &t1).expect("save t1");
    }
    send_egui_thread_loaded(&mut shell, child1_tab, Ok(t1.clone()));
    shell.run_headless_frame(&ctx, frame_input());

    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    let child2_tab = open_url_and_settle(&mut shell, &ctx, screen, "/a/thread/820000");
    let t2_posts: Vec<Post> = (0..700_u64)
        .map(|i| {
            let no = 820_000 + i;
            Post {
                no,
                resto: if i == 0 { 0 } else { 820_000 },
                time: 1_720_000_010 + i * 20,
                name: "Anonymous".to_string(),
                sub: (i == 0).then(|| "Child Thread Beta".to_string()),
                com: Some(format!(
                    "container-beta-marker-{no} discussion line one<br>second line of post {no}"
                )),
                ..Default::default()
            }
        })
        .collect();
    let t2 = Thread::new(t2_posts.clone());
    {
        let store = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .repo
            .maintenance()
            .archive()
            .clone();
        store.save_thread("a", 820_000, &t2).expect("save t2");
    }
    send_egui_thread_loaded(&mut shell, child2_tab, Ok(t2.clone()));
    shell.run_headless_frame(&ctx, frame_input());

    // Switch to `container_id` -> 1,400 merged posts!
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    for _ in 0..4 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(container_id))
            .map(|s| s.merged_posts().len()),
        Some(1400)
    );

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

    // Jump to bottom (`G`) past post #1,000, then step up 5 posts (`k`) so the selected post sits mid-viewport.
    press_key(&mut shell, egui::Key::G, true);
    for _ in 0..4 {
        shell.run_headless_frame(&ctx, frame_input());
    }
    for _ in 0..5 {
        press_key(&mut shell, egui::Key::K, false);
        shell.run_headless_frame(&ctx, frame_input());
    }
    for _ in 0..3 {
        shell.run_headless_frame(&ctx, frame_input());
    }

    let (focused_idx_before, scroll_y_before, selected_post_no, selected_marker) = {
        let tabs = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs");
        let sess = tabs.get(container_id).expect("container session");
        let f_idx = sess.focused_idx();
        assert!(
            f_idx > 1300,
            "Selected post index ({f_idx}) must be well past VirtualList's 1,000-row threshold"
        );
        let mp = &sess.merged_posts()[f_idx];
        let marker = if mp.board_code == "g" {
            format!("container-alpha-marker-{}", mp.post.no)
        } else {
            format!("container-beta-marker-{}", mp.post.no)
        };
        (f_idx, sess.scroll_y(), mp.post.no, marker)
    };
    assert!(
        scroll_y_before > 50_000.0,
        "Container scroll_y ({scroll_y_before}) must be deep in the 1,400-post stream"
    );
    let card_rect_before = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(container_id, selected_post_no),
    )
    .expect("selected post card rect before child refresh");

    // --- Subtest A: Background/in-place child refresh with 0 new posts while viewing Container ---
    send_egui_thread_loaded(&mut shell, child1_tab, Ok(t1.clone()));
    // Run ONE single frame: must NEVER flash an empty/black viewport, lose scroll_y, or move focused_idx!
    let out_unchanged = shell.run_headless_frame(&ctx, frame_input());
    let mounted_after_unchanged = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_mounted_range(container_id))
        .expect("mounted range on immediate frame after unchanged child refresh");
    assert!(
        !mounted_after_unchanged.is_empty(),
        "Immediate frame after 0-new-post child refresh flashed blank (mounted_range = {mounted_after_unchanged:?})"
    );
    assert!(
        contains_rendered_substr(&out_unchanged, &selected_marker),
        "Immediate frame after 0-new-post child refresh must render selected post ({selected_marker})"
    );
    let (focused_idx_a, scroll_y_a) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(container_id))
        .map(|s| (s.focused_idx(), s.scroll_y()))
        .expect("container session after Subtest A");
    assert_eq!(
        focused_idx_a, focused_idx_before,
        "0-new-post child refresh must not change container focused_idx"
    );
    assert!(
        (scroll_y_a - scroll_y_before).abs() < 1.0,
        "0-new-post child refresh shifted scroll_y from {scroll_y_before} to {scroll_y_a}"
    );
    let card_rect_a = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(container_id, selected_post_no),
    )
    .expect("selected post card rect after Subtest A");
    assert!(
        (card_rect_a.min.y - card_rect_before.min.y).abs() < 1.0,
        "Selected post on-screen Y jumped from {} to {} on 0-new-post child refresh",
        card_rect_before.min.y,
        card_rect_a.min.y
    );

    // --- Subtest B: Switch to child tab -> refresh child with 0 new posts -> switch back to Container ---
    let child1_row = scry_egui::sidebar_tab_row_rect(&ctx, wid, child1_tab)
        .expect("child1 sidebar row rect");
    let child1_click = egui::pos2(child1_row.min.x + 60.0, child1_row.center().y);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(child1_click),
                egui::Event::PointerButton {
                    pos: child1_click,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: child1_click,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(child1_tab)
    );
    shell.run_headless_frame(&ctx, frame_input());
    send_egui_thread_loaded(&mut shell, child1_tab, Ok(t1.clone()));
    shell.run_headless_frame(&ctx, frame_input());

    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    let out_return = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_return, &selected_marker),
        "Immediate frame on returning to Container after child refresh flashed blank / missed {selected_marker}"
    );
    // Run one more frame to verify no delayed PostStreamMessage::Scrolled clobbers focus or scroll
    let out_return_2 = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_return_2, &selected_marker));
    let (focused_idx_b, scroll_y_b) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(container_id))
        .map(|s| (s.focused_idx(), s.scroll_y()))
        .expect("container session after Subtest B");
    assert_eq!(
        focused_idx_b, focused_idx_before,
        "Switching to child, refreshing (0 new posts), and returning must preserve focused_idx"
    );
    assert!(
        (scroll_y_b - scroll_y_before).abs() < 1.0,
        "Switching to child, refreshing (0 new posts), and returning shifted scroll_y from {scroll_y_before} to {scroll_y_b}"
    );

    // --- Subtest C: Child refresh with an earlier-timestamp interleaved post + a new tail post ---
    let mut t1_grown = t1_posts.clone();
    // Insert a post whose timestamp places it ABOVE `selected_post_no` in the chronological merge,
    // plus a brand-new post at the very bottom of the container.
    t1_grown.push(Post {
        no: 810_700,
        resto: 810_000,
        time: 1_720_005_005,
        name: "Anonymous".to_string(),
        com: Some("interleaved-above-selected-post".to_string()),
        ..Default::default()
    });
    t1_grown.push(Post {
        no: 810_701,
        resto: 810_000,
        time: 1_720_099_999,
        name: "Anonymous".to_string(),
        com: Some("new-tail-below-selected-post".to_string()),
        ..Default::default()
    });
    let t1_updated = Thread::new(t1_grown);
    send_egui_thread_loaded(&mut shell, child1_tab, Ok(t1_updated.clone()));
    let out_grown = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_grown, &selected_marker),
        "Immediate frame after child refresh with new interleaved + tail posts flashed blank / missed {selected_marker}"
    );
    let out_grown_2 = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_grown_2, &selected_marker));

    let (focused_idx_c, focused_no_c, total_merged_c) = {
        let tabs = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs");
        let sess = tabs.get(container_id).expect("container session");
        let f_idx = sess.focused_idx();
        (f_idx, sess.merged_posts()[f_idx].post.no, sess.merged_posts().len())
    };
    assert_eq!(total_merged_c, 1402);
    assert_eq!(
        focused_no_c, selected_post_no,
        "Container focused post must stay locked on #{selected_post_no} when a child inserts chronological posts above it"
    );
    assert_eq!(focused_idx_c, focused_idx_before + 1);
    let card_rect_c = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(container_id, selected_post_no),
    )
    .expect("selected post card rect after Subtest C");
    assert!(
        (card_rect_c.min.y - card_rect_before.min.y).abs() < 4.0,
        "Selected post on-screen Y jumped from {} to {} after interleaved child refresh",
        card_rect_before.min.y,
        card_rect_c.min.y
    );

    // --- Subtest D: Child refresh mutating an existing post (`deleted = Some(1)`, bumping `comments_epoch`) ---
    let mut t1_mutated_posts = t1_updated.posts.clone();
    t1_mutated_posts[5].deleted = Some(1);
    let t1_mutated = Thread::new(t1_mutated_posts);
    send_egui_thread_loaded(&mut shell, child1_tab, Ok(t1_mutated));
    let out_mutated = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_mutated, &selected_marker),
        "Immediate frame after child post mutation (`comments_epoch` bump past row 1,000) flashed blank / missed {selected_marker}"
    );
    let (focused_idx_d, focused_no_d) = {
        let tabs = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs");
        let sess = tabs.get(container_id).expect("container session");
        let f_idx = sess.focused_idx();
        (f_idx, sess.merged_posts()[f_idx].post.no)
    };
    assert_eq!(focused_idx_d, focused_idx_c);
    assert_eq!(focused_no_d, selected_post_no);
}

#[test]
fn test_active_only_bottom_autoscroll_and_egui_mouse_post_and_text_selection_parity() {
    use scry_egui::ShellCommand;
    use scry_plugin_chan::model::command::ChanCommand;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_active_autoscroll_and_mouse_selection");
    scry_egui::install_scry_fonts(&ctx);
    shell.install_loaders(&ctx);

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));
    let base_raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let settle_frames = |shell: &mut BrowserShell, ctx: &egui::Context, n: usize| {
        for _ in 0..n {
            let _ = shell.run_headless_frame(ctx, base_raw());
        }
    };

    // --- Part 1: Background tabs at bottom NEVER auto-scroll; ONLY active tab at bottom auto-scrolls ---
    let tab_a = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/910000");
    let make_posts = |base_no: u64, count: usize, tag: &str| -> Vec<Post> {
        (0..count)
            .map(|i| {
                let no = base_no + i as u64;
                Post {
                    no,
                    resto: if i == 0 { 0 } else { base_no },
                    time: 1_735_000_000 + i as u64,
                    name: "Anonymous".to_string(),
                    com: Some(format!(
                        "{tag}-post-{no} distinct selectable paragraph text line one.<br>Second line of {tag}-post-{no}."
                    )),
                    ..Default::default()
                }
            })
            .collect()
    };

    let a_initial = make_posts(910_000, 60, "alpha");
    send_egui_thread_loaded(&mut shell, tab_a, Ok(Thread::new(a_initial.clone())));
    settle_frames(&mut shell, &ctx, 3);

    // Jump Tab A to bottom (`G`) while it is active
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateBottom),
    );
    settle_frames(&mut shell, &ctx, 4);
    let (a_bottom_idx, a_bottom_scroll_y) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .map(|s| (s.focused_idx(), s.scroll_y()))
        .expect("tab_a at bottom");
    assert_eq!(a_bottom_idx, 59);
    assert!(a_bottom_scroll_y > 500.0);

    // Open Tab B in a new tab (becomes active; Tab A is now in the background at bottom!)
    let wid = shell.workspace().focused_id().expect("wid");
    let fx_new = shell.workspace_mut().modify_tab(
        wid,
        scry_core::TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: false,
            select: true,
        },
    );
    shell.commit(fx_new);
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);
    let tab_b = open_url_and_settle(&mut shell, &ctx, screen, "/v/thread/920000");
    assert_ne!(tab_a, tab_b);
    let b_initial = make_posts(920_000, 60, "beta");
    send_egui_thread_loaded(&mut shell, tab_b, Ok(Thread::new(b_initial)));
    settle_frames(&mut shell, &ctx, 3);

    // Jump active Tab B to bottom (`G`)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateBottom),
    );
    settle_frames(&mut shell, &ctx, 4);
    let (b_bottom_idx, b_bottom_scroll_y) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_b))
        .map(|s| (s.focused_idx(), s.scroll_y()))
        .expect("tab_b at bottom");
    assert_eq!(b_bottom_idx, 59);

    // 1A: Refresh BACKGROUND Tab A with +10 new posts -> MUST NOT auto-scroll!
    let a_grown = make_posts(910_000, 70, "alpha");
    send_egui_thread_loaded(&mut shell, tab_a, Ok(Thread::new(a_grown)));
    settle_frames(&mut shell, &ctx, 3);
    let (a_after_bg_idx, a_after_bg_scroll, a_unread) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .map(|s| (s.focused_idx(), s.scroll_y(), s.unread_count()))
        .expect("tab_a after background refresh");
    assert_eq!(
        a_after_bg_idx, 59,
        "Background thread at bottom must NOT advance focused_idx when new posts arrive"
    );
    assert!(
        (a_after_bg_scroll - a_bottom_scroll_y).abs() < 1.0,
        "Background thread must preserve scroll_y ({a_bottom_scroll_y} vs {a_after_bg_scroll})"
    );
    assert_eq!(a_unread, 10);

    // 1B: Refresh ACTIVE Tab B with +10 new posts -> MUST auto-scroll to new bottom (#69)!
    let b_grown = make_posts(920_000, 70, "beta");
    send_egui_thread_loaded(&mut shell, tab_b, Ok(Thread::new(b_grown)));
    settle_frames(&mut shell, &ctx, 4);
    let (b_after_act_idx, b_after_act_scroll, b_unread) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_b))
        .map(|s| (s.focused_idx(), s.scroll_y(), s.unread_count()))
        .expect("tab_b after active refresh");
    assert_eq!(
        b_after_act_idx, 69,
        "Active thread at bottom MUST follow new posts to #69"
    );
    assert_eq!(b_unread, 0);
    assert!(
        b_after_act_scroll > b_bottom_scroll_y + 200.0,
        "Active thread at bottom MUST auto-scroll viewport down ({b_bottom_scroll_y:.1} -> {b_after_act_scroll:.1})"
    );

    // Switching back to Tab A preserves its pre-refresh position at #59 (does NOT jump to #69)
    let fx_sel = shell
        .workspace_mut()
        .modify_tab(wid, scry_core::TabModifyOp::Select(tab_a));
    shell.commit(fx_sel);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(tab_a)
    );
    settle_frames(&mut shell, &ctx, 3);
    let a_switched_idx = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .map(|s| s.focused_idx())
        .expect("tab_a switched");
    assert_eq!(a_switched_idx, 59);

    // 1C: Enable `auto_scroll_background_at_bottom` -> jump Tab A to bottom (#69), switch to Tab B,
    // refresh background Tab A with +10 more posts (80 total), then switch back to Tab A -> now follows to #79!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateBottom),
    );
    settle_frames(&mut shell, &ctx, 4);
    let a_scroll_at_69 = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .map(|s| s.scroll_y())
        .expect("tab_a scroll at 69");

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::ToggleAutoScrollBackgroundAtBottom),
    );
    let fx_sel_b = shell
        .workspace_mut()
        .modify_tab(wid, scry_core::TabModifyOp::Select(tab_b));
    shell.commit(fx_sel_b);
    settle_frames(&mut shell, &ctx, 2);

    let a_grown_80 = make_posts(910_000, 80, "alpha");
    send_egui_thread_loaded(&mut shell, tab_a, Ok(Thread::new(a_grown_80)));
    settle_frames(&mut shell, &ctx, 2);
    let (a_bg_followed_idx, a_bg_followed_unread) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .map(|s| (s.focused_idx(), s.unread_count()))
        .expect("tab_a bg followed");
    assert_eq!(
        a_bg_followed_idx, 79,
        "With Auto-Scroll Background Threads at Bottom enabled, background tab at bottom must follow to #79"
    );
    assert_eq!(a_bg_followed_unread, 0);

    // Switch back to Tab A and verify its viewport also snaps down to the new bottom (> a_scroll_at_69)!
    let fx_back_a = shell
        .workspace_mut()
        .modify_tab(wid, scry_core::TabModifyOp::Select(tab_a));
    shell.commit(fx_back_a);
    settle_frames(&mut shell, &ctx, 4);
    let a_scroll_at_79 = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .map(|s| s.scroll_y())
        .expect("tab_a scroll at 79");
    assert!(
        a_scroll_at_79 > a_scroll_at_69 + 200.0,
        "Switching back to background-followed Tab A must snap viewport to new bottom ({a_scroll_at_69:.1} -> {a_scroll_at_79:.1})"
    );

    // 1D: Disable `auto_scroll_at_bottom` -> even ACTIVE Tab A at bottom (#79) stops auto-scrolling on refresh,
    // AND `auto_scroll_background_at_bottom` control in settings spec becomes disabled (`enabled == false`)!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::ToggleAutoScrollAtBottom),
    );
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        assert!(!chan.settings.auto_scroll_at_bottom);
        let spec = scry_egui::PluginCore::settings_section_spec(chan, "general");
        let bg_toggle_enabled = spec
            .cards
            .iter()
            .flat_map(|c| &c.controls)
            .find_map(|ctrl| match ctrl {
                scry_runtime::SettingsControlSpec::Toggle {
                    id: Some(id),
                    enabled,
                    ..
                } if id == "auto_scroll_background_at_bottom" => Some(*enabled),
                _ => None,
            });
        assert_eq!(
            bg_toggle_enabled,
            Some(false),
            "Auto-Scroll Background Threads at Bottom toggle must be disabled when Auto-Scroll at Bottom is off"
        );
    }
    let a_grown_90 = make_posts(910_000, 90, "alpha");
    send_egui_thread_loaded(&mut shell, tab_a, Ok(Thread::new(a_grown_90)));
    settle_frames(&mut shell, &ctx, 3);
    let (a_no_follow_idx, a_no_follow_unread) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .map(|s| (s.focused_idx(), s.unread_count()))
        .expect("tab_a with auto_scroll_at_bottom=false");
    assert_eq!(
        a_no_follow_idx, 79,
        "With Auto-Scroll at Bottom disabled, even active tab at bottom must stay at #79"
    );
    assert_eq!(a_no_follow_unread, 10);

    // --- Part 2: egui Mouse Post Focus, Drag Text Selection & Checkbox Paint Selection ---
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateTop),
    );
    settle_frames(&mut shell, &ctx, 3);

    let card0 = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_a, 910_000),
    )
    .expect("card 0");
    let card1 = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_a, 910_001),
    )
    .expect("card 1");
    let card2 = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_card_id(tab_a, 910_002),
    )
    .expect("card 2");
    let com1_rect = ctx
        .data(|d| {
            d.get_temp::<scry_plugin_chan::egui_view::rich_comment::RenderedCommentInspection>(
                scry_plugin_chan::egui_view::egui_post_comment_id(tab_a, &[910_001]),
            )
        })
        .expect("com 1")
        .rect;
    let com2_rect = ctx
        .data(|d| {
            d.get_temp::<scry_plugin_chan::egui_view::rich_comment::RenderedCommentInspection>(
                scry_plugin_chan::egui_view::egui_post_comment_id(tab_a, &[910_002]),
            )
        })
        .expect("com 2")
        .rect;

    // 2A: Clicking inside Post #1's comment text focuses Post #1 IMMEDIATELY on mouse-down,
    // and dragging upward into the top toolbar never selects toolbar chrome labels!
    let drag_start = egui::pos2(com1_rect.max.x - 10.0, com1_rect.max.y - 4.0);
    let drag_end = egui::pos2(com1_rect.min.x + 4.0, com1_rect.min.y + 4.0);

    let mut down1 = base_raw();
    down1.events.push(egui::Event::PointerMoved(drag_start));
    down1.events.push(egui::Event::PointerButton {
        pos: drag_start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, down1);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_a))
            .map(|s| s.focused_idx()),
        Some(1),
        "Primary mouse-down on Post #1 comment body must immediately focus Post #1"
    );

    let mut move_in_1 = base_raw();
    move_in_1.events.push(egui::Event::PointerMoved(drag_end));
    let _ = shell.run_headless_frame(&ctx, move_in_1);

    let mut release_and_copy = base_raw();
    release_and_copy.events.push(egui::Event::PointerButton {
        pos: drag_end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    release_and_copy.events.push(egui::Event::Copy);
    let out_copy = shell.run_headless_frame(&ctx, release_and_copy);
    let copied = out_copy
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default();
    assert!(
        copied.contains("alpha-post-910001"),
        "Drag selection in Post #1 must copy Post #1's text, got: {copied:?}"
    );

    // 2B: With active text selection on Post #1, a SINGLE click on Post #2's comment text immediately focuses Post #2!
    let click2_pt = com2_rect.center();
    let mut click2_down = base_raw();
    click2_down.events.push(egui::Event::PointerMoved(click2_pt));
    click2_down.events.push(egui::Event::PointerButton {
        pos: click2_pt,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, click2_down);
    let mut click2_up = base_raw();
    click2_up.events.push(egui::Event::PointerButton {
        pos: click2_pt,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, click2_up);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_a))
            .map(|s| s.focused_idx()),
        Some(2),
        "Single-clicking Post #2 while Post #1 had text selected must focus Post #2 on the first click"
    );

    // 2C: Click-and-drag across Post #0 -> Post #1 -> Post #2 checkboxes paint-selects all 3 posts without stealing focused_idx (2)!
    let chk_x = card0.min.x + 18.0;
    let chk0_pt = egui::pos2(chk_x, card0.min.y + 15.0);
    let chk1_pt = egui::pos2(chk_x, card1.min.y + 15.0);
    let chk2_pt = egui::pos2(chk_x, card2.min.y + 15.0);

    let mut chk_down = base_raw();
    chk_down.events.push(egui::Event::PointerMoved(chk0_pt));
    chk_down.events.push(egui::Event::PointerButton {
        pos: chk0_pt,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, chk_down);

    let mut chk_drag1 = base_raw();
    chk_drag1.events.push(egui::Event::PointerMoved(chk1_pt));
    let _ = shell.run_headless_frame(&ctx, chk_drag1);

    let mut chk_drag2 = base_raw();
    chk_drag2.events.push(egui::Event::PointerMoved(chk2_pt));
    let _ = shell.run_headless_frame(&ctx, chk_drag2);

    let mut chk_up = base_raw();
    chk_up.events.push(egui::Event::PointerButton {
        pos: chk2_pt,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = shell.run_headless_frame(&ctx, chk_up);

    let sess = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_a))
        .expect("tab_a session");
    assert!(
        sess.is_post_selected(910_000)
            && sess.is_post_selected(910_001)
            && sess.is_post_selected(910_002),
        "Dragging across checkboxes 0..=2 must select all three posts"
    );
    assert_eq!(
        sess.focused_idx(),
        2,
        "Checkbox click/drag must not steal focused_idx"
    );
}

#[test]
fn test_egui_catalog_1500_threads_row_virtualizes_o_visible_rows_and_jumps_cleanly() {
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};
    use scry_plugin_chan::model::settings::{GalleryLayoutMode, SettingsMessage};

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_catalog_1500_row_virtualized");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1180.0, 820.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let cat_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/catalog");

    let threads: Vec<CatalogThread> = (0..1_500_u64)
        .map(|i| {
            let no = 800_000 + i;
            let has_file = i % 9 != 0;
            let (tn_w, tn_h) = match i % 3 {
                0 => (Some(150), Some(84)),
                1 => (Some(84), Some(150)),
                _ => (Some(125), Some(125)),
            };
            CatalogThread {
                no,
                time: 1_720_000_000 + i * 10,
                tim: has_file.then_some(1_720_000_000_000 + i * 1000),
                ext: has_file.then(|| ".jpg".to_string()),
                tn_w: if has_file { tn_w } else { None },
                tn_h: if has_file { tn_h } else { None },
                w: has_file.then_some(1920),
                h: has_file.then_some(1080),
                sub: (i % 2 == 0).then(|| format!("MultiBoard Catalog Thread Subject #{i}")),
                com: Some(format!(
                    "Catalog teaser body #{i} with >greentext and details across multiple lines for row virtualization."
                )),
                replies: Some((i % 200) as u32),
                images: Some((i % 50) as u32),
                sticky: (i < 2).then_some(1),
                closed: (i == 1).then_some(1),
                ..Default::default()
            }
        })
        .collect();

    send_egui_catalog_loaded(&mut shell, cat_tab, Ok(vec![CatalogPage { page: 1, threads }]));
    for _ in 0..2 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let clear_and_count_mounted =
        |shell: &mut scry_egui::BrowserShell, ctx: &egui::Context| -> usize {
            ctx.data_mut(|d| {
                for i in 0..1_500_u64 {
                    d.remove::<egui::Rect>(scry_plugin_chan::egui_view::egui_catalog_card_id(
                        cat_tab,
                        800_000 + i,
                    ));
                }
            });
            let _ = shell.run_headless_frame(ctx, raw());
            (0..1_500_u64)
                .filter(|&i| {
                    scry_egui::card_rect_by_id(
                        ctx,
                        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_000 + i),
                    )
                    .is_some()
                })
                .count()
        };

    // 1. Tight mode at top of 1,500-thread catalog: O(visible rows), strictly < 80 cards mounted!
    let mounted_top_tight = clear_and_count_mounted(&mut shell, &ctx);
    assert!(
        mounted_top_tight > 0 && mounted_top_tight < 80,
        "Expected O(visible rows) (< 80) catalog cards mounted out of 1,500 at top, got {mounted_top_tight}"
    );
    assert!(
        scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_000)
        )
        .is_some()
    );
    assert!(
        scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 801_499)
        )
        .is_none()
    );

    // 2. Press 'G' (Shift+G -> NavigateBottom) -> jumps to unmounted tail row in O(log R) + 1 settle pass!
    let mut g_bottom = raw();
    g_bottom.events.push(egui::Event::Key {
        key: egui::Key::G,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::SHIFT,
    });
    g_bottom.events.push(egui::Event::Text("G".to_string()));
    let _ = shell.run_headless_frame(&ctx, g_bottom);
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let mounted_bottom_tight = clear_and_count_mounted(&mut shell, &ctx);
    assert!(
        mounted_bottom_tight > 0 && mounted_bottom_tight < 80,
        "Expected O(visible rows) (< 80) catalog cards mounted at bottom of 1,500-thread catalog, got {mounted_bottom_tight}"
    );
    assert!(
        scry_egui::card_rect_by_id(
            &ctx,
            scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 800_000)
        )
        .is_none(),
        "Row 0 must not be mounted when scrolled to bottom of 1,500-thread catalog"
    );
    let last_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_catalog_card_id(cat_tab, 801_499),
    )
    .expect("Tail thread #801499 must be mounted after pressing G");
    assert!(
        last_rect.max.y <= screen.max.y + 2.0 && last_rect.min.y >= 40.0,
        "Tail thread #801499 must sit visible inside viewport: {last_rect:?}"
    );

    // 3. Switch to Fixed mode on 1,500 threads -> still O(visible rows)!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::GalleryLayoutModeSelected(
            GalleryLayoutMode::Fixed,
        )),
    );
    for _ in 0..2 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let mounted_fixed = clear_and_count_mounted(&mut shell, &ctx);
    assert!(
        mounted_fixed > 0 && mounted_fixed < 80,
        "Fixed mode 1,500-thread catalog must also mount < 80 cards, got {mounted_fixed}"
    );

    // 4. Also verify 1,500-attachment Gallery grid row-virtualizes in O(visible rows) (< 80 cards)!
    let gal_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/850000");
    let gal_posts: Vec<Post> = (0..1_500_u64)
        .map(|i| Post {
            no: 850_000 + i,
            resto: if i == 0 { 0 } else { 850_000 },
            time: 1_720_100_000 + i,
            name: "Anonymous".to_string(),
            tim: Some(1_720_100_000_000 + i * 1000),
            filename: Some(format!("img_{i}")),
            ext: Some(".jpg".to_string()),
            w: Some(1920),
            h: Some(1080),
            tn_w: Some(if i % 2 == 0 { 125 } else { 84 }),
            tn_h: Some(if i % 2 == 0 { 70 } else { 125 }),
            fsize: Some(512_000),
            ..Default::default()
        })
        .collect();
    send_egui_thread_loaded(&mut shell, gal_tab, Ok(Thread::new(gal_posts)));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(
            scry_plugin_chan::model::session::ThreadViewMode::Gallery,
        )),
    );
    for _ in 0..2 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    ctx.data_mut(|d| {
        for i in 0..1_500_u64 {
            d.remove::<egui::Rect>(scry_plugin_chan::egui_view::egui_gallery_card_id(
                gal_tab,
                850_000 + i,
            ));
        }
    });
    let _ = shell.run_headless_frame(&ctx, raw());
    let mounted_gal = (0..1_500_u64)
        .filter(|&i| {
            scry_egui::card_rect_by_id(
                &ctx,
                scry_plugin_chan::egui_view::egui_gallery_card_id(gal_tab, 850_000 + i),
            )
            .is_some()
        })
        .count();
    assert!(
        mounted_gal > 0 && mounted_gal < 80,
        "1,500-item Gallery grid must row-virtualize to < 80 mounted cards, got {mounted_gal}"
    );
}

#[test]
fn test_egui_multi_attachment_cards_keybinds_gallery_archive_filters_and_8chan_markup() {
    use scry_core::MediaExpansionMode;
    use scry_egui::theme::DARK_PALETTE;
    use scry_plugin_chan::core::ArchiveMessage;
    use scry_plugin_chan::egui_view::rich_comment::{
        build_comment_layout_job, egui_code_text_color, egui_pinktext_color,
    };
    use scry_plugin_chan::model::api::endpoint::SiteId;
    use scry_plugin_chan::model::api::post::{PostAttachment, QuoteTarget, clean_html_comment};
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::{TabSession, ThreadViewMode};

    // 1. Verify `build_comment_layout_job` styles all 8chan.moe rich comment constructs with exact spans
    let raw_8chan_html = concat!(
        "<span class=\"pinkText\">&lt;implying implications</span>\n",
        "<span class=\"greenText\">&gt;greentext line</span>\n",
        "Check <span class=\"redText\">critical</span> and <span class=\"spoiler\">spoilered</span> or **stars**\n",
        "<span class=\"inlineCode\"><code>fn calc() -&gt; u32</code></span> <span class=\"diceRoll\" title=\"2, 4\">2d6+1 = 7</span> /roll{1d20} <a class=\"quoteLink\" href=\"/tech/res/500100.html#500100\">&gt;&gt;500100</a>"
    );
    let clean = clean_html_comment(raw_8chan_html);
    let (job, interactive_spans) =
        build_comment_layout_job(&clean, 680.0, 13.0, DARK_PALETTE.text_primary, &DARK_PALETTE);

    let section_for = |needle: &str| {
        job.sections
            .iter()
            .find(|sec| {
                job.text
                    .get(sec.byte_range.start.0..sec.byte_range.end.0)
                    .is_some_and(|s| s.contains(needle))
            })
            .unwrap_or_else(|| panic!("Missing LayoutJob section containing '{needle}' in '{}'", job.text))
    };

    assert_eq!(
        section_for("<implying implications").format.color,
        egui_pinktext_color(&DARK_PALETTE)
    );
    assert_eq!(
        section_for(">greentext line").format.color,
        DARK_PALETTE.accent_green
    );
    assert_eq!(
        section_for("==critical==").format.color,
        DARK_PALETTE.danger
    );
    let spoiler_sec = section_for("[spoiler]spoilered[/spoiler]");
    assert_eq!(spoiler_sec.format.color, DARK_PALETTE.border_color);
    assert_eq!(spoiler_sec.format.background, DARK_PALETTE.border_color);
    let star_sec = section_for("**stars**");
    assert_eq!(star_sec.format.color, DARK_PALETTE.border_color);
    let code_sec = section_for("fn calc() -> u32");
    assert_eq!(code_sec.format.font_id.family, egui::FontFamily::Monospace);
    assert_eq!(code_sec.format.color, egui_code_text_color(&DARK_PALETTE));
    assert_eq!(code_sec.format.background, DARK_PALETTE.bg_input);
    assert_eq!(
        section_for("2d6+1 = 7 (2, 4)").format.color,
        DARK_PALETTE.accent_orange
    );
    assert_eq!(
        section_for("/roll{1d20}").format.color,
        DARK_PALETTE.accent_orange
    );
    assert!(
        interactive_spans
            .iter()
            .any(|(_, t)| *t == QuoteTarget::Local(500_100)),
        "Quote hit-testing span for >>500100 must remain intact alongside 8chan.moe rich spans"
    );

    // 2. Render a 3-attachment post in headless `ChanEguiView` and exercise attachment keybinds + Gallery tiles
    let (sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_multi_att_gallery_archive_and_markup");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let site_id = SiteId::eight_chan_moe();
    let sha_0: String = std::iter::repeat_n('1', 64).collect();
    let sha_1: String = std::iter::repeat_n('2', 64).collect();
    let sha_2: String = std::iter::repeat_n('3', 64).collect();
    let mk_att = |idx: usize, sha: &str, name: &str, w: u32, h: u32| {
        PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
            site_id: &site_id,
            board: "tech",
            thread_no: 500_100,
            post_time: 1_725_100_000,
            index: idx,
            sha256: sha,
            filename: name,
            ext: ".png",
            mime: Some("image/png".to_string()),
            fsize: 24_576,
            w: Some(w),
            h: Some(h),
            tn_w: Some(200),
            tn_h: Some(120),
            spoiler: false,
            remote_url: format!("/.media/{sha}.png"),
            remote_thumb_url: format!("/.media/t_{sha}"),
        })
    };
    let mut multi_post = Post {
        no: 500_100,
        resto: 0,
        time: 1_725_100_000,
        name: "Anonymous".to_string(),
        sub: Some("Egui 8chan Multi-File".to_string()),
        com: Some(raw_8chan_html.to_string()),
        attachments: vec![
            mk_att(0, &sha_0, "first_spec", 1920, 1080),
            mk_att(1, &sha_1, "second_arch", 1600, 1200),
            mk_att(2, &sha_2, "third_bench", 1280, 720),
        ],
        site_id: Some(site_id.clone()),
        origin_board: Some("tech".to_string()),
        ..Default::default()
    };
    multi_post.sync_legacy_fields_from_primary_attachment();

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "https://8chan.moe/tech/res/500100.html");
    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(vec![multi_post])));
    let out_all = shell.run_headless_frame(&ctx, raw());
    assert!(contains_rendered_substr(&out_all, "📁 [1/3] first_spec.png"));
    assert!(contains_rendered_substr(&out_all, "📁 [2/3] second_arch.png"));
    assert!(contains_rendered_substr(&out_all, "📁 [3/3] third_bench.png"));
    assert!(contains_rendered_substr(&out_all, "<implying implications"));
    assert!(contains_rendered_substr(&out_all, "2d6+1 = 7 (2, 4)"));

    // Cycle active attachment with `NavigateNextAttachment` (`}`), expand (`e`), zoom (`z`), and `Alt+e`
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateNextAttachment),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::ToggleInlineExpand),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::ToggleMediaZoom),
    );
    let _ = shell.run_headless_frame(&ctx, raw());
    {
        let sess = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .unwrap();
        assert_eq!(sess.active_attachment_at_path(&[500_100], 3), 1);
        assert_eq!(
            sess.attachment_expansion_mode_at_path(&[500_100], 0),
            MediaExpansionMode::Thumbnail
        );
        assert_eq!(
            sess.attachment_expansion_mode_at_path(&[500_100], 1),
            MediaExpansionMode::FullResolution
        );
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::TogglePostAttachmentsExpand),
    );
    let _ = shell.run_headless_frame(&ctx, raw());
    {
        let sess = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .unwrap();
        for idx in 0..3 {
            assert!(
                sess.attachment_expansion_mode_at_path(&[500_100], idx)
                    .is_expanded(),
                "Alt+e must expand attachment {idx} in ChanEguiView"
            );
        }
    }

    // Switch to Gallery mode -> verify 3 distinct tiles (`#500100 [1/3]`, `[2/3]`, `[3/3]`)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(scry_plugin_chan::core::PostStreamMessage::ViewModeChanged(
            ThreadViewMode::Gallery,
        )),
    );
    let _ = shell.run_headless_frame(&ctx, raw());
    let out_gal = shell.run_headless_frame(&ctx, raw());
    assert!(contains_rendered_substr(&out_gal, "#500100 [1/3]"));
    assert!(contains_rendered_substr(&out_gal, "#500100 [2/3]"));
    assert!(contains_rendered_substr(&out_gal, "#500100 [3/3]"));
    for att_idx in 0..3 {
        let tk = TabSession::gallery_tile_item_key(500_100, att_idx);
        assert!(
            scry_egui::card_rect_by_id(&ctx, scry_plugin_chan::egui_view::egui_gallery_card_id(tab_id, tk))
                .is_some(),
            "ChanEguiView Gallery must mount tile {att_idx} for multi-attachment post #500100"
        );
    }

    // 3. Verify Local Archive Explorer Site + Board filters in `ChanEguiView`
    let storage_dir = sandbox.join("multi_site_arch");
    let s_4c = ArchiveStore::with_site(&storage_dir, SiteId::four_chan());
    let s_moe = ArchiveStore::with_site(&storage_dir, SiteId::eight_chan_moe());
    s_4c.save_thread(
        "g",
        601,
        &Thread::new(vec![Post {
            no: 601,
            time: 1_725_200_010,
            sub: Some("4chan Archived Thread".to_string()),
            com: Some("4chan body".to_string()),
            ..Default::default()
        }]),
    )
    .unwrap();
    s_moe
        .save_thread(
            "tech",
            702,
            &Thread::new(vec![Post {
                no: 702,
                time: 1_725_200_020,
                sub: Some("8chan Archived Thread".to_string()),
                com: Some("8chan body".to_string()),
                ..Default::default()
            }]),
        )
        .unwrap();

    for msg in [
        SettingsMessage::StorageInputChanged(storage_dir.to_string_lossy().to_string()),
        SettingsMessage::SaveStorageDirectory,
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }

    let _arch_tab = open_url_and_settle(&mut shell, &ctx, screen, "archive");
    let out_arch_all = shell.run_headless_frame(&ctx, raw());
    assert!(contains_rendered_substr(&out_arch_all, "All Sites ▼"));
    assert!(contains_rendered_substr(&out_arch_all, "4chan Archived Thread"));
    assert!(contains_rendered_substr(&out_arch_all, "8chan Archived Thread"));

    // Filter to `8chan.moe` via `ArchiveMessage::SiteSelected`
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Archive(ArchiveMessage::SiteSelected("8chan.moe".to_string())),
    );
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let out_arch_moe = shell.run_headless_frame(&ctx, raw());
    assert!(contains_rendered_substr(&out_arch_moe, "8chan.moe ▼"));
    assert!(contains_rendered_substr(&out_arch_moe, "8chan Archived Thread"));
    assert!(!contains_rendered_substr(&out_arch_moe, "4chan Archived Thread"));
}

#[test]
fn test_egui_multi_attachment_expand_scrolls_selected_image_focused_and_unfocused() {
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::egui_view::ChanEguiView;
    use scry_plugin_chan::model::api::post::{Post, PostAttachment};
    use scry_plugin_chan::model::api::{LynxChanAttachmentSpec, SiteId, Thread};
    use scry_plugin_chan::model::command::ChanCommand;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_multi_att_scroll_selected");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 620.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let site_id = SiteId::eight_chan_moe();
    let mk_att = |idx: usize, ch: char, name: &str| {
        let sha: String = std::iter::repeat_n(ch, 64).collect();
        PostAttachment::from_lynxchan_sha256(LynxChanAttachmentSpec {
            site_id: &site_id,
            board: "tech",
            thread_no: 720_000,
            post_time: 1_726_000_000,
            index: idx,
            sha256: &sha,
            filename: name,
            ext: ".png",
            mime: Some("image/png".to_string()),
            fsize: 48_000,
            w: Some(800),
            h: Some(440),
            tn_w: Some(180),
            tn_h: Some(100),
            spoiler: false,
            remote_url: format!("/.media/{sha}.png"),
            remote_thumb_url: format!("/.media/t_{sha}"),
        })
    };

    let mut multi_post = Post {
        no: 720_001,
        resto: 720_000,
        time: 1_726_000_001,
        name: "Anonymous".to_string(),
        com: Some("Post with three tall attachments".to_string()),
        attachments: vec![
            mk_att(0, '4', "att_zero"),
            mk_att(1, '5', "att_one"),
            mk_att(2, '6', "att_two"),
        ],
        site_id: Some(site_id.clone()),
        origin_board: Some("tech".to_string()),
        ..Default::default()
    };
    multi_post.sync_legacy_fields_from_primary_attachment();

    let mut posts = vec![
        Post {
            no: 720_000,
            resto: 0,
            time: 1_726_000_000,
            sub: Some("Multi-attachment scroll".to_string()),
            com: Some("OP post".to_string()),
            site_id: Some(site_id.clone()),
            origin_board: Some("tech".to_string()),
            ..Default::default()
        },
        multi_post,
    ];
    for i in 2..18_u64 {
        posts.push(Post {
            no: 720_000 + i,
            resto: 720_000,
            time: 1_726_000_000 + i,
            com: Some(format!(
                "Trailing reply #{i} line 1<br>line 2<br>line 3<br>line 4"
            )),
            site_id: Some(site_id.clone()),
            origin_board: Some("tech".to_string()),
            ..Default::default()
        });
    }

    let tab_id = open_url_and_settle(
        &mut shell,
        &ctx,
        screen,
        "https://8chan.moe/tech/res/720000.html",
    );
    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    for _ in 0..4 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    // --- Scenario A: Focused post (`idx = 1`), expand att 0, then select att 2 via `}` and expand via `e` ---
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::PostFocused(1)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::ToggleInlineExpand),
    );
    for _ in 0..5 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateNextAttachment),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateNextAttachment),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::ToggleInlineExpand),
    );
    for _ in 0..6 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let (scroll_a, vp_y, vp_h) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| (s.scroll_y(), s.viewport_y(), s.viewport_height()))
        .expect("session after focused att 2 expand");
    let vp_bottom = vp_y + vp_h;
    let att2_rect_focused = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(tab_id, 720_001, None))
        .expect("active media_rect for #720001 att 2");
    assert!(
        scroll_a > 250.0
            && att2_rect_focused.min.y >= vp_y - 2.0
            && att2_rect_focused.max.y <= vp_bottom + 2.0,
        "Focused expand of attachment 2 must scroll attachment 2 into viewport [{vp_y:.1}..{vp_bottom:.1}]! got scroll_y={scroll_a:.1}, rect={att2_rect_focused:?}"
    );

    // --- Scenario B: Unfocused post (`focused_idx == 0`), expand att 0 & att 1, then click att 2 at scroll_y = 0 ---
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateTop),
    );
    for _ in 0..5 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    // Collapse att 2 first while at top, leaving att 0 expanded (tall) and att 1 expanded (tall) so att 2 is pushed off-screen!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandAttachment {
            path: vec![720_001],
            attachment_idx: 2,
        }),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandAttachment {
            path: vec![720_001],
            attachment_idx: 1,
        }),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateTop),
    );
    for _ in 0..5 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(0),
        "Precondition: #720000 (`idx = 0`) has keyboard focus so #720001 is unfocused"
    );

    // Now expand attachment 2 on UNFOCUSED post #720001 (simulating mouse click on 3rd image)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandAttachment {
            path: vec![720_001],
            attachment_idx: 2,
        }),
    );
    for _ in 0..6 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let (focused_after_b, scroll_b) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| (s.focused_idx(), s.scroll_y()))
        .expect("session after unfocused att 2 expand");
    let att2_rect_unfocused = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.post_stream_media_rect(tab_id, 720_001, None))
        .expect("active media_rect for unfocused #720001 att 2");
    assert_eq!(
        focused_after_b, 0,
        "Expanding attachment 2 on unfocused post #720001 must not steal keyboard focus from #720000"
    );
    assert!(
        scroll_b > 500.0
            && att2_rect_unfocused.min.y >= vp_y - 2.0
            && att2_rect_unfocused.max.y <= vp_bottom + 2.0,
        "Unfocused expand of attachment 2 must scroll attachment 2 into viewport [{vp_y:.1}..{vp_bottom:.1}] rather than aligning top of attachment 0! got scroll_y={scroll_b:.1}, rect={att2_rect_unfocused:?}"
    );
}

#[test]
fn test_chan_egui_stream_jump_list_restores_scroll_y_and_nested_path_on_ctrl_o_ctrl_i_and_mouse_nav() {
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::model::api::post::QuoteTarget;

    let (_sb, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("chan_egui_stream_jump_list_scroll_y");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 420.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let press_key_mods = |shell: &mut BrowserShell, key: egui::Key, mods: egui::Modifiers| {
        let _ = shell.run_headless_frame(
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

    shell.submit_url("https://boards.4chan.org/g/thread/810000");
    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active thread tab");

    let mut posts = Vec::with_capacity(30);
    posts.push(Post {
        no: 810_000,
        resto: 0,
        com: Some("OP post 810000\nLine 2\nLine 3\nLine 4".to_string()),
        ..Default::default()
    });
    for i in 1..30u64 {
        let no = 810_000 + i;
        let com = if i == 15 {
            ">>810000 Mid-thread reply 810015\nExtra line A\nExtra line B\nExtra line C".to_string()
        } else if i == 16 {
            ">>810015 Nested child reply 810016".to_string()
        } else {
            format!("Filler reply #{no}\nLine 2\nLine 3\nLine 4")
        };
        posts.push(Post {
            no,
            resto: 810_000,
            com: Some(com),
            ..Default::default()
        });
    }
    send_egui_thread_loaded(&mut shell, tab_id, Ok(Thread::new(posts)));
    for _ in 0..4 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    // Step down to post #810015 (idx 15) so viewport scrolls to a real non-zero `scroll_y`
    for _ in 0..15 {
        press_key_mods(&mut shell, egui::Key::J, egui::Modifiers::NONE);
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    // Expand inline replies (`c`) and focus nested reply `[810015, 810016]` (`J` x 2: past quoted 810000 to reply 810016)
    press_key_mods(&mut shell, egui::Key::C, egui::Modifiers::NONE);
    let _ = shell.run_headless_frame(&ctx, raw());
    for _ in 0..2 {
        press_key_mods(
            &mut shell,
            egui::Key::J,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
    }
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    let (origin_idx, origin_nested, origin_scroll_y) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| {
            (
                s.focused_idx(),
                s.focused_nested_path().map(|p| p.to_vec()),
                s.scroll_y(),
            )
        })
        .expect("origin state at #810015");
    assert_eq!(origin_idx, 15);
    assert_eq!(origin_nested, Some(vec![810_015, 810_016]));
    assert!(
        origin_scroll_y > 300.0,
        "Precondition: mid-thread post #810015 must have scrolled > 300px, got {origin_scroll_y}"
    );

    // Jump to OP #810000 via right-click quote jump (`QuoteRightClicked`) -> scrolls back near top (`0.0`)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuoteRightClicked {
            target: QuoteTarget::Local(810_000),
        }),
    );
    for _ in 0..4 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let op_scroll_y = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.scroll_y())
        .unwrap_or(999.0);
    assert!(op_scroll_y < 50.0, "Jumping to OP must scroll near 0, got {op_scroll_y}");

    // 1. `Ctrl+o` restores BOTH focused nested path `[810015, 810016]` AND exact `origin_scroll_y`!
    press_key_mods(
        &mut shell,
        egui::Key::O,
        egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let (back_idx, back_nested, back_scroll_y) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| {
            (
                s.focused_idx(),
                s.focused_nested_path().map(|p| p.to_vec()),
                s.scroll_y(),
            )
        })
        .expect("after Ctrl+o");
    assert_eq!(back_idx, 15);
    assert_eq!(back_nested, Some(vec![810_015, 810_016]));
    assert!(
        (back_scroll_y - origin_scroll_y).abs() < 2.0,
        "Ctrl+o must restore exact vertical scroll_y ({origin_scroll_y:.1}), got {back_scroll_y:.1}"
    );

    // 2. `Ctrl+i` steps forward back to OP #810000 and restores `op_scroll_y`!
    press_key_mods(
        &mut shell,
        egui::Key::I,
        egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(0)
    );

    // 3. Mouse Back (`PointerButton::Extra1`) and Mouse Forward (`PointerButton::Extra2`) step `StreamJumpList` identically!
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerButton {
                pos: egui::pos2(500.0, 220.0),
                button: egui::PointerButton::Extra1,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let (mback_idx, mback_nested, mback_scroll_y) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| {
            (
                s.focused_idx(),
                s.focused_nested_path().map(|p| p.to_vec()),
                s.scroll_y(),
            )
        })
        .expect("after Mouse Back");
    assert_eq!(mback_idx, 15);
    assert_eq!(mback_nested, Some(vec![810_015, 810_016]));
    assert!(
        (mback_scroll_y - origin_scroll_y).abs() < 2.0,
        "Mouse Back (Extra1) must restore exact scroll_y ({origin_scroll_y:.1}), got {mback_scroll_y:.1}"
    );

    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerButton {
                pos: egui::pos2(500.0, 220.0),
                button: egui::PointerButton::Extra2,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(0),
        "Mouse Forward (Extra2) must step StreamJumpList forward to OP"
    );
}

#[test]
fn test_sidebar_resize_immediately_updates_catalog_vim_grid_columns_without_scrolling() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_sidebar_resize_vim_grid_cols");
    let wid = shell.workspace().focused_id().expect("primary window");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/catalog");
    let threads: Vec<scry_plugin_chan::model::api::catalog::CatalogThread> = (0..24_u64)
        .map(|i| scry_plugin_chan::model::api::catalog::CatalogThread {
            no: 200_000 + i,
            sub: Some(format!("Catalog thread {i}")),
            com: Some(format!("Body {i}")),
            replies: Some(i as u32),
            images: Some(1),
            time: 1_700_000_000 + i,
            ..Default::default()
        })
        .collect();
    send_egui_catalog_loaded(
        &mut shell,
        tab_id,
        Ok(vec![scry_plugin_chan::model::api::catalog::CatalogPage {
            page: 1,
            threads,
        }]),
    );
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }

    // Enable VimGrid mode via the `Alt+Shift+g` shortcut.
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::G,
                physical_key: Some(egui::Key::G),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    alt: true,
                    shift: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );

    // Establish initial window geometry (1200x900) and narrow sidebar (200px -> ~1000px content -> 4 cols).
    let _ = shell.dispatch_shell(scry_runtime::ShellAction::ResizeWindow {
        window_id: wid,
        width: 1200.0,
        height: 900.0,
        content_width: 1000.0,
        content_height: 844.0,
    });
    let _ = shell.dispatch_shell(scry_runtime::ShellAction::SetSidebarWidth {
        window_id: wid,
        width: 200.0,
    });
    for _ in 0..3 {
        let _ = shell.run_headless_frame(&ctx, raw());
    }
    let cols_narrow = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.catalog_grid_columns())
        .expect("catalog session");
    assert!(
        cols_narrow >= 4,
        "Expected >= 4 columns with narrow sidebar; got {cols_narrow}"
    );

    // Widen sidebar to 600px -> ~600px content -> 2 columns; do NOT touch scrollbar!
    let _ = shell.dispatch_shell(scry_runtime::ShellAction::SetSidebarWidth {
        window_id: wid,
        width: 600.0,
    });
    let cols_wide_immediate = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.catalog_grid_columns())
        .expect("catalog session");
    assert!(
        cols_wide_immediate < cols_narrow,
        "SetSidebarWidth must immediately update catalog_grid_columns without requiring a scroll event: before={cols_narrow} after={cols_wide_immediate}"
    );

    // Verify pressing `j` (Down in VimGrid) immediately steps by `cols_wide_immediate` (not stale `cols_narrow`).
    let _ = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::J,
                physical_key: Some(egui::Key::J),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    let focused_after_j = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.focused_idx())
        .expect("focused_idx");
    assert_eq!(
        focused_after_j, cols_wide_immediate,
        "VimGrid Down (`j`) after sidebar resize must advance by the new column count ({cols_wide_immediate}), not stale {cols_narrow}"
    );
}
















