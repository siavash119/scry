#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]


#[cfg(all(feature = "iced", feature = "egui"))]
mod collapsed_stubs_and_search {
use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use scry_core::{
    DomainKeyCode, DomainNamedKey, KeyPressInput, ShellTabKind, TabTree, TestSandbox,
};
use scry_plugin_chan::core::message::{BoardMessage, PostStreamMessage, StreamViewport};
use scry_plugin_chan::model::api::{IndexPage, PageThread, Post, Thread};
use scry_plugin_chan::model::filter::{FilterAction, FilterField, parse_filter_line};
use scry_plugin_chan::model::settings::SettingsMessage;
use scry_plugin_chan::model::tab::ChanRoute;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin, Message};
use scry_runtime::{CompiledTextMatcher, SettingsEvent, ShellSettingsMessage};

fn collect_egui_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(ts) => out.push(ts.galley.text().to_string()),
        egui::epaint::Shape::Vec(v) => {
            for s in v {
                collect_egui_texts(s, out);
            }
        }
        _ => {}
    }
}

fn sample_thread() -> Thread {
    Thread {
        posts: vec![
            Post {
                no: 900,
                resto: 0,
                name: "Anonymous".to_string(),
                sub: Some("Rust Systems Thread".to_string()),
                com: Some("Welcome to the systems programming general.".to_string()),
                ..Default::default()
            },
            Post {
                no: 901,
                resto: 900,
                name: "Spammer".to_string(),
                com: Some("BUY CRYPTO SCAM COINS NOW".to_string()),
                ..Default::default()
            },
            Post {
                no: 902,
                resto: 900,
                name: "OffTopicPoster".to_string(),
                com: Some("OFFTOPIC BAIT DERAILMENT BODY".to_string()),
                ..Default::default()
            },
            Post {
                no: 903,
                resto: 900,
                name: "Maintainer".to_string(),
                capcode: Some("mod".to_string()),
                com: Some("Highlighted moderator announcement: ÜBERÑO ПРИВЕТ.".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

fn sample_board_index() -> IndexPage {
    IndexPage {
        threads: vec![
            PageThread {
                posts: vec![Post {
                    no: 1100,
                    resto: 0,
                    name: "Anonymous".to_string(),
                    sub: Some("Clean Linux Thread".to_string()),
                    com: Some("Kernel 6.19 benchmarks.".to_string()),
                    replies: Some(12),
                    images: Some(3),
                    ..Default::default()
                }],
                ..Default::default()
            },
            PageThread {
                posts: vec![Post {
                    no: 1200,
                    resto: 0,
                    name: "Anonymous".to_string(),
                    sub: Some("Bait General".to_string()),
                    com: Some("OFFTOPIC BAIT BOARD THREAD".to_string()),
                    replies: Some(45),
                    images: Some(8),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
    }
}

#[tokio::test]
async fn chan_filter_rules_precompile_and_support_collapse_stub_and_unicode_search_across_iced_and_egui()
{
    let stub_rule = parse_filter_line(
        "/offtopic bait/i; boards:g; stub;",
        FilterField::Comment,
    )
    .expect("stub filter line should parse");
    assert_eq!(stub_rule.action, FilterAction::CollapseStub);
    assert!(stub_rule.collapse_stub);
    assert!(!stub_rule.hide);

    let before_compiles = CompiledTextMatcher::regex_compile_count();
    let sample = sample_thread();
    for _ in 0..25 {
        for p in &sample.posts {
            let _ = stub_rule.matches(p, "g");
        }
    }
    assert_eq!(
        CompiledTextMatcher::regex_compile_count(),
        before_compiles,
        "Evaluating pre-compiled ChanPlugin FilterRule across posts must perform zero regex compilations"
    );

    // --- Part A: Iced BrowserShell (Thread + Filter Settings Builder + Stub Expand/Collapse + Search JumpList) ---
    let iced_sandbox = TestSandbox::new("iced_chan_collapse_stub");
    let iced_profile = scry_iced::ShellProfile::sandboxed("scry", "scry", true, &iced_sandbox)
        .with_toolkit_id("iced");
    let iced_router = scry_iced::ViewRouter::new().with_plugin(ChanPlugin::new_plugin());
    let mut init_tree: TabTree<scry_iced::PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let (mut iced_shell, _) =
        scry_iced::BrowserShell::new_with_tree(iced_profile, iced_router, init_tree);

    for msg in [
        SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SaveSiteConfig,
        // 1) Invalid regex in Quick-Add sets Danger callout error without mutating post_filters
        SettingsMessage::FilterCategorySelected("comment".to_string()),
        SettingsMessage::FilterDraftPatternChanged("/[unclosed/i".to_string()),
        SettingsMessage::AddDraftFilterRule,
    ] {
        let _ = iced_shell
            .send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }
    assert!(
        iced_shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|c| c.settings_state.filter_draft_error.as_deref())
            .is_some(),
        "Invalid regex in Quick-Add must populate filter_draft_error Danger callout"
    );

    // 2) Hybrid Quick-Add (literal + /regex/flags) + ToggleFilterLine + RemoveFilterLine + direct 4chan X UpdatePostFilter
    for msg in [
        SettingsMessage::FilterDraftActionSelected(FilterAction::Hide),
        SettingsMessage::FilterDraftPatternChanged("crypto scam".to_string()),
        SettingsMessage::FilterDraftBoardsChanged("g".to_string()),
        SettingsMessage::AddDraftFilterRule,
        SettingsMessage::FilterDraftActionSelected(FilterAction::CollapseStub),
        SettingsMessage::FilterDraftPatternChanged("/offtopic bait/i".to_string()),
        SettingsMessage::FilterDraftBoardsChanged(String::new()),
        SettingsMessage::AddDraftFilterRule,
        SettingsMessage::FilterDraftActionSelected(FilterAction::Hide),
        SettingsMessage::FilterDraftPatternChanged("ephemeral rule".to_string()),
        SettingsMessage::AddDraftFilterRule,
        SettingsMessage::ToggleFilterLine {
            category: "comment".to_string(),
            line_index: 2,
            enabled: false,
        },
        SettingsMessage::RemoveFilterLine {
            category: "comment".to_string(),
            line_index: 2,
        },
        SettingsMessage::UpdatePostFilter {
            category: "capcode".to_string(),
            filter_text: "/^mod$/; highlight;\n".to_string(),
        },
        SettingsMessage::SavePostFilters,
    ] {
        let _ = iced_shell
            .send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }
    {
        let chan = iced_shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        assert!(chan.settings_state.filter_draft_error.is_none());
        assert_eq!(
            chan.settings.post_filters.get("comment").map(String::as_str),
            Some("/crypto scam/i; boards:g;\n/offtopic bait/i; stub;")
        );
    }

    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged(
            "https://boards.4chan.org/g/thread/900".to_string(),
        ),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let iced_tid = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("iced active tab");
    let repo = iced_shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = iced_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo,
            false,
            iced_tid,
            "g".to_string(),
            900,
            false,
            Ok(sample_thread()),
        ),
    );

    {
        let chan = iced_shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        let sess = iced_shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(iced_tid))
            .expect("session");
        let vis = sess.stream_visibility("g", &chan.compiled_filters);
        // Post 901 (index 1) is hidden; posts 900 (0), 902 (2, CollapseStub), and 903 (3, Highlight) remain visible!
        assert_eq!(vis.visible_indices, vec![0, 2, 3]);
        assert!(vis.collapsed_stub_reasons.contains_key(&902));
        assert!(vis.highlighted_post_keys.contains(&903));
        assert!(!sess.is_filter_stub_expanded(902));
    }

    // Focus post 902 (visible index 1 -> j once from 0) and expand via 'e' (ToggleInlineExpand)
    let hash_before = iced_shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(iced_tid))
        .expect("session")
        .stream()
        .expansion_state_hash();
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("e", DomainKeyCode::KeyE),
        is_input_focused: false,
    });
    {
        let sess = iced_shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(iced_tid))
            .expect("session");
        assert!(sess.is_filter_stub_expanded(902));
        assert_ne!(sess.stream().expansion_state_hash(), hash_before);
    }

    // Re-collapse via ToggleFilterStub, then press Enter on collapsed stub -> expands!
    let _ = iced_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleFilterStub(902)),
    );
    assert!(
        !iced_shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(iced_tid))
            .expect("session")
            .is_filter_stub_expanded(902)
    );
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: false,
    });
    assert!(
        iced_shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(iced_tid))
            .expect("session")
            .is_filter_stub_expanded(902)
    );

    // Verify /regex/i + Unicode case-insensitive search + StreamJumpList (Ctrl+o) restoration!
    let _ = iced_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::Scrolled(StreamViewport {
            scroll_y: 144.0,
            viewport_y: 144.0,
            viewport_width: 1200.0,
            viewport_height: 800.0,
            grid_inner_width: None,
            content_height: 2000.0,
            suppress_focus_clamp: true,
            clamped_focused_idx: None,
        })),
    );
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: false,
    });
    let _ = iced_shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::QueryChanged("/überño.*привет/i".to_string()),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::Submit,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("n", DomainKeyCode::KeyN),
        is_input_focused: false,
    });
    {
        let sess = iced_shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(iced_tid))
            .expect("session");
        assert_eq!(sess.focused_idx(), 3, "FindNext must match post #903 via /regex/i + Unicode");
        assert_eq!(sess.jump_list().entries().last().map(|e| (e.item_key, e.scroll_y)), Some((902, 144.0)));
    }
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: scry_iced::key_press_input_from_iced(
            &iced::keyboard::Key::Character("o".into()),
            &iced::keyboard::key::Code::KeyO,
            &iced::keyboard::Modifiers::CTRL,
        ),
        is_input_focused: false,
    });
    {
        let sess = iced_shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(iced_tid))
            .expect("session");
        assert_eq!(sess.focused_idx(), 2, "Ctrl+o must restore pre-search focused post #902");
    }

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    {
        let mut elem = iced_shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 860.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }

    // --- Part B: egui BrowserShell (Thread + Board CollapseStub + Settings Rendering) ---
    let egui_sandbox = TestSandbox::new("egui_chan_collapse_stub");
    let egui_profile = scry_egui::ShellProfile::sandboxed("scry", "scry", true, &egui_sandbox)
        .with_toolkit_id("egui");
    let egui_router = scry_egui::ViewRouter::new().with_plugin(ChanPlugin::new_plugin());
    let mut egui_init_tree: TabTree<scry_egui::PluginRoute> = TabTree::new();
    egui_init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let mut egui_shell =
        scry_egui::BrowserShell::new_with_tree(egui_profile, egui_router, egui_init_tree);

    for msg in [
        SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SaveSiteConfig,
        SettingsMessage::FilterCategorySelected("comment".to_string()),
        SettingsMessage::FilterDraftActionSelected(FilterAction::Hide),
        SettingsMessage::FilterDraftPatternChanged("crypto scam".to_string()),
        SettingsMessage::AddDraftFilterRule,
        SettingsMessage::FilterDraftActionSelected(FilterAction::CollapseStub),
        SettingsMessage::FilterDraftPatternChanged("/offtopic bait/i".to_string()),
        SettingsMessage::AddDraftFilterRule,
        SettingsMessage::UpdatePostFilter {
            category: "capcode".to_string(),
            filter_text: "/^mod$/; highlight;\n".to_string(),
        },
    ] {
        egui_shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    egui_shell.open_settings_tab(Some("chan:filters"));
    egui_shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection("chan:filters".to_string()),
        false,
    ));
    let settings_out = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut settings_texts = Vec::new();
    for c in &settings_out.shapes {
        collect_egui_texts(&c.shape, &mut settings_texts);
    }
    let joined_settings = settings_texts.join("\n");
    for expected in [
        "Add Filter Rule",
        "Filter Field",
        "Match Action",
        "Filter Rules (2)",
        "Rule Syntax (4chan X Compatible)",
        "stub;",
    ] {
        assert!(
            joined_settings.contains(expected),
            "egui chan:filters hybrid editor must render '{expected}', got:\n{joined_settings}"
        );
    }

    egui_shell.submit_url("https://boards.4chan.org/g/thread/900");
    let egui_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui thread tab");
    for _ in 0..15 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
        if !egui_shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .is_some_and(|c| c.is_refreshing)
        {
            break;
        }
    }
    let egui_repo = egui_shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    egui_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &egui_repo,
            false,
            egui_tid,
            "g".to_string(),
            900,
            false,
            Ok(sample_thread()),
        ),
    );

    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_collapsed = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut texts_collapsed = Vec::new();
    for c in &out_collapsed.shapes {
        collect_egui_texts(&c.shape, &mut texts_collapsed);
    }
    let joined_collapsed = texts_collapsed.join("\n");
    assert!(
        !joined_collapsed.contains("CRYPTO SCAM"),
        "Hide rule must suppress post #901 in egui"
    );
    assert!(
        joined_collapsed.contains("Filtered")
            && joined_collapsed.contains("#902")
            && !joined_collapsed.contains("OFFTOPIC BAIT DERAILMENT BODY"),
        "CollapseStub rule must render compact stub for post #902 in egui, got:\n{joined_collapsed}"
    );
    assert!(
        joined_collapsed.contains("Highlighted moderator announcement"),
        "Highlight rule must keep post #903 visible"
    );

    // Expand stub #902 in egui and verify body text + Collapse pill render!
    egui_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleFilterStub(902)),
    );
    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_expanded = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut texts_expanded = Vec::new();
    for c in &out_expanded.shapes {
        collect_egui_texts(&c.shape, &mut texts_expanded);
    }
    let joined_expanded = texts_expanded.join("\n");
    assert!(
        joined_expanded.contains("OFFTOPIC BAIT DERAILMENT BODY")
            && joined_expanded.contains("Collapse"),
        "Expanded CollapseStub post #902 must reveal body and Collapse pill in egui, got:\n{joined_expanded}"
    );

    // Verify Board Index CollapseStub in egui!
    egui_shell.submit_url("https://boards.4chan.org/g/");
    let board_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("board tab");
    for _ in 0..15 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
        if !egui_shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .is_some_and(|c| c.is_refreshing)
        {
            break;
        }
    }
    let _ = ChanRoute::Board {
        board_code: "g".to_string(),
        page: 1,
        site: "4chan".to_string(),
    };
    egui_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_board(
            &egui_repo,
            false,
            board_tid,
            "g".to_string(),
            1,
            Ok(sample_board_index()),
        ),
    );
    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_board = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut board_texts = Vec::new();
    for c in &out_board.shapes {
        collect_egui_texts(&c.shape, &mut board_texts);
    }
    let joined_board = board_texts.join("\n");
    assert!(
        joined_board.contains("Filtered")
            && joined_board.contains("#1200")
            && !joined_board.contains("OFFTOPIC BAIT BOARD THREAD"),
        "Board Index CollapseStub thread #1200 must render collapsed stub, got:\n{joined_board}"
    );
    egui_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Board(BoardMessage::ToggleFilterStub(1200)),
    );
    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_board_exp = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut board_exp_texts = Vec::new();
    for c in &out_board_exp.shapes {
        collect_egui_texts(&c.shape, &mut board_exp_texts);
    }
    assert!(
        board_exp_texts
            .iter()
            .any(|t| t.contains("OFFTOPIC BAIT BOARD THREAD")),
        "Expanding Board Index CollapseStub thread #1200 must reveal thread OP body"
    );
}

}


#[cfg(all(feature = "iced", feature = "egui"))]
mod rich_text_search_highlights {
use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::Outcome;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Layout, Widget, layout, renderer};
use scry_core::{ShellTabKind, TabTree, TestSandbox};
use scry_egui::find_span_screen_rect;
use scry_plugin_chan::egui_view::egui_post_comment_id;
use scry_plugin_chan::egui_view::rich_comment::RenderedCommentInspection;
use scry_plugin_chan::gui::components::thread_view::post_card_id;
use scry_plugin_chan::model::api::post::QuoteTarget;
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::model::settings::SettingsMessage;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanCore, ChanIcedView, ChanPlugin, Message};
use scry_runtime::ShellAction;

#[tokio::test]
async fn chan_inline_search_match_span_highlights_and_quote_links_work_across_iced_and_egui() {
    let sample_thread = || {
        Thread::new(vec![
            Post {
                no: 600_100,
                com: Some("Compiler latency benchmark baseline".to_string()),
                ..Default::default()
            },
            Post {
                no: 600_101,
                resto: 600_100,
                com: Some(
                    "&gt;&gt;600100<br><span class=\"quote\">&gt;fast incremental linking</span><br>Check SIMD vectorization at https://example.org/simd"
                        .to_string(),
                ),
                ..Default::default()
            },
        ])
    };

    // =========================================================================
    // 1. Headless ChanEguiView: inline search-match highlight on matched spans
    //    while preserving >>600100 quote link hit-testing & Galley cache reuse
    // =========================================================================
    {
        let sandbox = TestSandbox::new("chan_egui_inline_search_hl");
        let profile =
            scry_egui::ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox)
                .with_toolkit_id("egui");
        let mut router = scry_egui::ViewRouter::new();
        router.register_plugin(ChanPlugin::new_plugin());
        let mut init_tree: TabTree<scry_egui::PluginRoute> = TabTree::new();
        init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        let mut shell = scry_egui::BrowserShell::new_with_tree(profile, router, init_tree);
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
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );
        shell.submit_url("/g/thread/600100");
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("chan egui tid");
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            let _ = shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
            if !shell
                .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
                .is_some_and(|c| c.is_refreshing)
            {
                break;
            }
        }
        let repo = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .repo
            .clone();
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::prepared_thread(
                &repo,
                false,
                tid,
                "g".to_string(),
                600_100,
                false,
                Ok(sample_thread()),
            ),
        );

        for _ in 0..2 {
            let _ = shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
        }

        let wid = shell
            .workspace()
            .focused_id()
            .expect("window id");
        let _ = shell.dispatch_shell(ShellAction::SearchQueryChanged {
            window_id: wid,
            query: "vectorization".to_string(),
        });
        let _ = shell.dispatch_shell(ShellAction::SearchToggleHighlight { window_id: wid });

        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );

        let inspected: RenderedCommentInspection = ctx
            .data(|d| d.get_temp(egui_post_comment_id(tid, &[600_101])))
            .expect("Post 600101 RenderedCommentInspection");
        let palette = shell.content_palette();
        let sess_dbg = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| {
                (
                    s.in_page_search_query().to_string(),
                    s.in_page_search_highlight(),
                    s.active_highlight_matcher().is_some(),
                )
            });
        let secs_dbg: Vec<(String, egui::Color32, egui::Color32)> = inspected
            .galley
            .job
            .sections
            .iter()
            .map(|sec| {
                (
                    inspected
                        .galley
                        .job
                        .text
                        .get(sec.byte_range.start.0..sec.byte_range.end.0)
                        .unwrap_or("")
                        .to_string(),
                    sec.format.background,
                    sec.format.color,
                )
            })
            .collect();
        assert!(
            inspected.galley.job.sections.iter().any(|sec| {
                inspected
                    .galley
                    .job
                    .text
                    .get(sec.byte_range.start.0..sec.byte_range.end.0)
                    .is_some_and(|s| s.contains("vectorization"))
                    && sec.format.background == palette.match_highlight
                    && sec.format.color == scry_egui::contrast_text_on_highlight(&palette)
            }),
            "ChanEguiView must highlight matched spans inline with palette.match_highlight: sess={sess_dbg:?}, palette_hl={:?}, secs={secs_dbg:?}",
            palette.match_highlight
        );

        // Verify `>>600100` quote link hit-testing remains intact alongside search highlight!
        let quote_rect = find_span_screen_rect(
            &inspected.galley,
            inspected.rect,
            &inspected.spans,
            |t| *t == QuoteTarget::Local(600_100),
        )
        .expect(">>600100 quote span rect");
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(quote_rect.center()),
                    egui::Event::PointerButton {
                        pos: quote_rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: quote_rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        let has_nested = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .is_some_and(|s| {
                s.nested_quotes()
                    .iter()
                    .any(|(p, q)| p.as_slice() == [600_101] && *q == 600_100)
            });
        assert!(
            has_nested,
            "clicking >>600100 on a search-highlighted comment must still nest post 600100"
        );
    }

    // =========================================================================
    // 2. Headless ChanIcedView: inline search-match pixel highlight inside
    //    Post 600101's card body!
    // =========================================================================
    {
        let sandbox = TestSandbox::new("chan_iced_inline_search_hl");
        let profile =
            scry_iced::ShellProfile::sandboxed("scry-chan-iced", "scry-chan", true, &sandbox)
                .with_toolkit_id("iced");
        let router = scry_iced::ViewRouter::new().with_plugin(scry_iced::ViewPlugin::new(
            ChanCore::new(),
            ChanIcedView::default(),
        ));
        let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
        shell.enable_headless_task_capture();
        for msg in [
            SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
            SettingsMessage::SaveSiteConfig,
        ] {
            let _ = shell.send_plugin_message::<ChanCore>(CHAN_PLUGIN_ID, Message::Settings(msg));
        }

        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged("/g/thread/600100".to_string()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("chan iced tid");
        let repo = shell
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan core")
            .repo
            .clone();
        let _ = shell.send_plugin_message::<ChanCore>(
            CHAN_PLUGIN_ID,
            Message::prepared_thread(
                &repo,
                false,
                tid,
                "g".to_string(),
                600_100,
                false,
                Ok(sample_thread()),
            ),
        );

        let mut renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia");
        let win_size = iced::Size::new(1280.0, 900.0);
        let limits = layout::Limits::new(iced::Size::ZERO, win_size);
        let viewport = iced::Rectangle::with_size(win_size);
        let palette = shell.content_palette_for_plugin(Some(CHAN_PLUGIN_ID));
        let hl_rgb = [
            (palette.match_highlight.r * 255.0).round() as i32,
            (palette.match_highlight.g * 255.0).round() as i32,
            (palette.match_highlight.b * 255.0).round() as i32,
        ];

        let measure_card_and_hl_px =
            |sh: &scry_iced::BrowserShell, ren: &mut iced::Renderer| -> usize {
                let mut tree = Tree::empty();
                let mut elem = sh.view();
                tree.diff(&mut elem);
                elem.layout(&mut tree, ren, &limits);
                let sz = tree.size;
                let mut op = scry_iced::find_bounds(post_card_id(600_101));
                elem.operate(
                    &mut tree,
                    Layout::new(sz),
                    &viewport,
                    ren,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                let r = match op.finish() {
                    Outcome::Some(Some(pl)) => pl.card_screen_bounds,
                    _ => panic!("expected post 600_101 card bounds"),
                };
                // Inset by 8px inside card so the outer matched-card border is excluded and ONLY
                // interior comment body pixels are counted!
                let x0 = ((r.x + 8.0).max(0.0) as usize).min(1279);
                let x1 = ((r.x + r.width - 8.0).ceil().max(0.0) as usize).min(1280);
                let y0 = ((r.y + 24.0).max(0.0) as usize).min(899);
                let y1 = ((r.y + r.height - 6.0).ceil().max(0.0) as usize).min(900);

                <iced::Renderer as iced::advanced::Renderer>::reset(ren, viewport);
                elem.draw(
                    &tree,
                    ren,
                    &iced::Theme::Dark,
                    &iced::advanced::renderer::Style {
                        text_color: palette.text_primary,
                    },
                    Layout::new(sz),
                    iced::advanced::mouse::Cursor::Unavailable,
                    &viewport,
                );
                let rgba = <iced::Renderer as Headless>::screenshot(
                    ren,
                    iced::Size::new(1280, 900),
                    1.0,
                    palette.bg_base,
                );
                let mut matches = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let idx = (y * 1280 + x) * 4;
                        if let Some(px) = rgba.get(idx..idx + 4) {
                            let dr = (i32::from(px[0]) - hl_rgb[0]).abs();
                            let dg = (i32::from(px[1]) - hl_rgb[1]).abs();
                            let db = (i32::from(px[2]) - hl_rgb[2]).abs();
                            if dr <= 22 && dg <= 22 && db <= 22 {
                                matches += 1;
                            }
                        }
                    }
                }
                matches
            };

        let before_px = measure_card_and_hl_px(&shell, &mut renderer);
        let _ = shell.update(scry_iced::ShellMessage::SearchBar(
            scry_iced::SearchBarMessage::QueryChanged("vectorization".to_string()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::SearchBar(
            scry_iced::SearchBarMessage::ToggleHighlight,
        ));
        let after_px = measure_card_and_hl_px(&shell, &mut renderer);
        assert!(
            after_px > before_px + 80,
            "ChanIcedView must render inline palette.match_highlight span background inside Post 600101 comment body (before={before_px}, after={after_px})"
        );
    }
}

}
