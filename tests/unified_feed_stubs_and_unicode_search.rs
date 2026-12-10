#![cfg(all(
    feature = "iced",
    feature = "egui",
    feature = "chan",
    feature = "notes",
    feature = "x"
))]
#![recursion_limit = "512"]

use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use scry_core::{
    ContainerViewMode, DomainKeyCode, FeedFilterAction, KeyPressInput, STREAM_ACTION_JUMP_BACK,
    ShellCommand, ShellTabKind, TabTree, TestSandbox,
};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};
use scry_plugin_notes::{NOTES_PLUGIN_ID, NoteDocument, NotesPlugin};
use scry_plugin_x::{
    HomeTimelineMode, TimelinePage, X_PLUGIN_ID, XAuthor, XMessage, XPlugin, XPost, XRoute,
};
use scry_runtime::{PluginEvent, SettingsEvent, ShellAction, ShellSettingsMessage};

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

#[tokio::test]
async fn unified_feed_filter_stubs_and_cross_plugin_unicode_regex_search_with_jump_back() {
    // --- Part 1: NotesPlugin + XPlugin /regex/i + Unicode Search & XPlugin StreamJumpList ---
    let x_sandbox = TestSandbox::new("x_and_notes_unicode_search");
    let x_profile =
        scry_iced::ShellProfile::sandboxed("scry", "scry", true, &x_sandbox).with_toolkit_id("iced");
    let x_router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new())
        .with_plugin(NotesPlugin::new());
    let mut init_tree: TabTree<scry_iced::PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let (mut shell, _) = scry_iced::BrowserShell::new_with_tree(x_profile, x_router, init_tree);

    // Seed Unicode note in NotesPlugin
    if let Some(notes) = shell.plugin_mut::<NotesPlugin>(NOTES_PLUGIN_ID) {
        notes.upsert_note(
            NoteDocument {
                slug: "unicode-test".to_string(),
                title: "Unicode Search Note".to_string(),
                author: "Tester".to_string(),
                updated_unix: 1_710_001_000,
                paragraphs: vec![
                    "First normal paragraph.".to_string(),
                    "Second paragraph with ÜBERÑO and ПРИВЕТ МИР.".to_string(),
                    "Third paragraph mentioning ÑANDÚ in Patagonia.".to_string(),
                ],
                cross_links: Vec::new(),
            },
            false,
        );
        assert_eq!(
            notes.matching_indices_for_slug("unicode-test", false, "/überño.*привет/i"),
            vec![1]
        );
        assert_eq!(
            notes.matching_indices_for_slug("unicode-test", false, "ñandú"),
            vec![2]
        );
    }

    // Open note:unicode-test in Iced and verify search highlight + layout
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("note:unicode-test".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: false,
    });
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::QueryChanged("/überño/i".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::Submit,
    ));

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    {
        let mut note_elem = shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut note_elem);
        note_elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 860.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }

    // Open X Home timeline, seed posts directly, test /regex/i + Unicode search + Ctrl+o JumpBack!
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let x_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("x_tid");
    let x_route = shell
        .focused_tree()
        .and_then(|t| t.nodes.get(&x_tid))
        .and_then(|n| match &n.kind {
            ShellTabKind::View(r) => r.decode_payload::<XRoute>(),
            _ => None,
        })
        .unwrap_or(XRoute::HomeTimeline {
            mode: HomeTimelineMode::Following,
        });
    let x_posts = vec![
        XPost {
            status_id: 7001,
            author: XAuthor {
                rest_id: "u1".to_string(),
                name: "First Poster".to_string(),
                handle: "first_dev".to_string(),
                verified: false,
                ..Default::default()
            },
            text: "Starting card at top of timeline.".to_string(),
            created_at_unix: 1_720_000_100,
            created_at_display: "1m".to_string(),
            ..Default::default()
        },
        XPost {
            status_id: 7002,
            author: XAuthor {
                rest_id: "u2".to_string(),
                name: "Middle Poster".to_string(),
                handle: "mid_dev".to_string(),
                verified: false,
                ..Default::default()
            },
            text: "Middle filler post.".to_string(),
            created_at_unix: 1_720_000_090,
            created_at_display: "2m".to_string(),
            ..Default::default()
        },
        XPost {
            status_id: 7003,
            author: XAuthor {
                rest_id: "u3".to_string(),
                name: "Unicode Poster".to_string(),
                handle: "uni_dev".to_string(),
                verified: false,
                ..Default::default()
            },
            text: "Testing ÜBERÑO and ПРИВЕТ and ÑANDÚ in XPlugin!".to_string(),
            created_at_unix: 1_720_000_080,
            created_at_display: "3m".to_string(),
            ..Default::default()
        },
    ];
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::TimelineLoaded {
            tab_id: x_tid,
            expected_route: x_route,
            append_cursor: None,
            result: Ok(Box::new(TimelinePage {
                posts: x_posts,
                trends: Vec::new(),
                top_cursor: None,
                bottom_cursor: None,
                resolved_location_name: None,
            })),
        },
    );
    if let Some(tab) = shell
        .plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get_mut(x_tid))
    {
        tab.stream.scroll_y = 212.5;
    }

    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: false,
    });
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::QueryChanged("/überño.*ñandú/i".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::Submit,
    ));
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("n", DomainKeyCode::KeyN),
        is_input_focused: false,
    });
    {
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .expect("x tab");
        assert_eq!(
            tab.stream.focused_idx, 2,
            "XPlugin FindNext must match post #7003 via /regex/i + non-ASCII Unicode"
        );
        assert_eq!(
            tab.stream
                .jump_list
                .entries()
                .last()
                .map(|e| (e.item_key, e.scroll_y)),
            Some((7001, 212.5)),
            "XPlugin SearchStep must record pre-search (focused_key, scroll_y) in StreamJumpList"
        );
    }
    let _ = shell.shell_core_mut().dispatch(ShellAction::PluginEvent {
        plugin_id: X_PLUGIN_ID.to_string(),
        window_id: None,
        event: PluginEvent::KeybindAction(STREAM_ACTION_JUMP_BACK.to_string()),
    });
    {
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .expect("x tab");
        assert_eq!(tab.stream.focused_idx, 0);
        assert_eq!(tab.stream.scroll_y, 212.5);
    }

    // --- Part 2: UnifiedFeed Filter Rules (Hide + CollapseStub), Quick Filter, & Search JumpBack across Iced & egui ---
    let egui_sandbox = TestSandbox::new("egui_unified_feed_stubs_and_search");
    let egui_profile = scry_egui::ShellProfile::sandboxed("scry", "scry", true, &egui_sandbox)
        .with_toolkit_id("egui");
    let mut egui_router = scry_egui::ViewRouter::new();
    egui_router.register_plugin(ChanPlugin::new_plugin());
    egui_router.register_plugin(NotesPlugin::new());
    let mut egui_tree: TabTree<scry_egui::PluginRoute> = TabTree::new();
    let container_id = egui_tree.add_tab(
        None,
        "Cross-Plugin Feed".to_string(),
        ShellTabKind::Container,
    );
    if let Some(node) = egui_tree.nodes.get_mut(&container_id) {
        node.container_view_mode = ContainerViewMode::UnifiedFeed;
    }
    let chan_route = scry_plugin_chan::model::tab::ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 400,
        title: "Feed Thread".to_string(),
        site: "4chan".to_string(),
    };
    let chan_meta = scry_runtime::PluginRouteMeta {
        canonical_uri: Some("https://boards.4chan.org/g/thread/400".to_string()),
        default_title: "/g/ - Feed Thread".to_string(),
        icon: "🍀".to_string(),
        display_type: "Thread".to_string(),
    };
    let chan_child = egui_tree.add_tab(
        Some(container_id),
        "/g/ - Feed Thread".to_string(),
        ShellTabKind::View(
            scry_egui::PluginRoute::from_typed(CHAN_PLUGIN_ID, chan_meta, &chan_route)
                .expect("route"),
        ),
    );
    let note_route = scry_plugin_notes::NotesRoute {
        slug: "feed-note".to_string(),
    };
    let note_meta = scry_runtime::PluginRouteMeta {
        canonical_uri: Some("notes://feed-note".to_string()),
        default_title: "Note: feed-note".to_string(),
        icon: "📝".to_string(),
        display_type: "Note".to_string(),
    };
    let _note_child = egui_tree.add_tab(
        Some(container_id),
        "Note: feed-note".to_string(),
        ShellTabKind::View(
            scry_egui::PluginRoute::from_typed(NOTES_PLUGIN_ID, note_meta, &note_route)
                .expect("route"),
        ),
    );
    egui_tree.active_tab_id = Some(container_id);

    let mut egui_shell =
        scry_egui::BrowserShell::new_with_tree(egui_profile, egui_router, egui_tree);
    for msg in [
        scry_plugin_chan::model::settings::SettingsMessage::SiteApiBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SiteImageBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SiteStaticBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SiteSysBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SaveSiteConfig,
    ] {
        egui_shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            scry_plugin_chan::Message::Settings(msg),
        );
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    for _ in 0..10 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    }

    if let Some(notes) = egui_shell.plugin_mut::<NotesPlugin>(NOTES_PLUGIN_ID) {
        notes.upsert_note(
            NoteDocument {
                slug: "feed-note".to_string(),
                title: "Unicode Feed Note".to_string(),
                author: "NoteAuthor".to_string(),
                updated_unix: 1_720_000_500,
                paragraphs: vec!["Cross-plugin note body with ÜBERÑO ПРИВЕТ.".to_string()],
                cross_links: Vec::new(),
            },
            false,
        );
    }
    let chan_repo = egui_shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    egui_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &chan_repo,
            false,
            chan_child,
            "g".to_string(),
            400,
            false,
            Ok(Thread {
                posts: vec![
                    Post {
                        no: 400,
                        resto: 0,
                        time: 1_720_000_900,
                        name: "Anonymous".to_string(),
                        sub: Some("Top Clean Item".to_string()),
                        com: Some("Clean opening post in unified feed.".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 401,
                        resto: 400,
                        time: 1_720_000_800,
                        name: "Spammer".to_string(),
                        com: Some("CRYPTO SCAM TOKEN PROMO".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 402,
                        resto: 400,
                        time: 1_720_000_700,
                        name: "SpoilerPoster".to_string(),
                        com: Some("MAJOR SPOILER ALERT ENDING DETAILS".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
        ),
    );

    // Configure UnifiedFeed Hide + CollapseStub rules via ShellSettingsMessage!
    for s_msg in [
        ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(FeedFilterAction::Hide),
        ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern("crypto scam".to_string()),
        ShellSettingsMessage::AddUnifiedFeedFilterRule,
        ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(FeedFilterAction::CollapseStub),
        ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern("/spoiler alert/i".to_string()),
        ShellSettingsMessage::AddUnifiedFeedFilterRule,
    ] {
        egui_shell.apply_settings_event(SettingsEvent::ui(s_msg, false));
    }

    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_uf = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut uf_texts = Vec::new();
    for c in &out_uf.shapes {
        collect_egui_texts(&c.shape, &mut uf_texts);
    }
    let joined_uf = uf_texts.join("\n");
    assert!(
        !joined_uf.contains("CRYPTO SCAM TOKEN PROMO"),
        "UnifiedFeed Hide rule must hide matching item"
    );
    assert!(
        joined_uf.contains("Filtered")
            && !joined_uf.contains("MAJOR SPOILER ALERT ENDING DETAILS"),
        "UnifiedFeed CollapseStub rule must render compact stub, got:\n{joined_uf}"
    );

    // Offscreen UnifiedFeed screenshot preparation & rendering must preserve unexpanded CollapseStub reasons!
    {
        let prep_shot = egui_shell
            .shell_core_mut()
            .prepare_tab_screenshot_snapshot(
                container_id,
                scry_core::ScreenshotCaptureScope::FullStream,
                None,
            )
            .expect("prepare unified feed screenshot with collapsed stub");
        let uf_job = prep_shot
            .payload
            .downcast_ref::<scry_runtime::UnifiedFeedScreenshotJob>()
            .expect("downcast UnifiedFeedScreenshotJob");
        let stub_item_key = uf_job
            .items
            .iter()
            .find(|it| it.body_summary.contains("MAJOR SPOILER ALERT"))
            .expect("stub item present")
            .stable_u64_key();
        assert_eq!(
            uf_job.collapsed_stub_reasons.get(&stub_item_key).map(String::as_str),
            Some("/spoiler alert/i"),
            "UnifiedFeedScreenshotJob must populate collapsed_stub_reasons for unexpanded CollapseStub items"
        );
        let shot_ctx = egui::Context::default();
        let mut shot_out = shot_ctx.run_ui(raw_frame(), |ui| {
            scry_egui::default_views::render_unified_feed_screenshot_cards(
                ui,
                uf_job,
                egui_shell.shell_core().media_store(),
                &scry_egui::DARK_PALETTE,
            );
        });
        shot_out.textures_delta.clear();
        let mut shot_texts = Vec::new();
        for c in &shot_out.shapes {
            collect_egui_texts(&c.shape, &mut shot_texts);
        }
        let joined_shot = shot_texts.join("\n");
        assert!(
            joined_shot.contains("Filtered")
                && !joined_shot.contains("MAJOR SPOILER ALERT ENDING DETAILS"),
            "Offscreen UnifiedFeed screenshot cards must render unexpanded CollapseStub as stub, got:\n{joined_shot}"
        );
    }

    // Focus stub item (index 1: 400 is 0, 402 is 1, feed-note is 2) and expand via STREAM_ACTION_TOGGLE_INLINE_EXPAND ('e')!
    let _ = egui_shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
        container_id,
        action_id: scry_core::STREAM_ACTION_NEXT.to_string(),
    });
    let _ = egui_shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
        container_id,
        action_id: scry_core::STREAM_ACTION_TOGGLE_INLINE_EXPAND.to_string(),
    });
    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_uf_exp = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut uf_exp_texts = Vec::new();
    for c in &out_uf_exp.shapes {
        collect_egui_texts(&c.shape, &mut uf_exp_texts);
    }
    let joined_uf_exp = uf_exp_texts.join("\n");
    assert!(
        joined_uf_exp.contains("MAJOR SPOILER ALERT ENDING DETAILS")
            && joined_uf_exp.contains("Collapse"),
        "Expanding UnifiedFeed stub must reveal body and Collapse pill, got:\n{joined_uf_exp}"
    );

    // Quick filter bar on UnifiedFeed: filter to /überño/i -> 1 item, then clear -> 3 items
    let _ = egui_shell.dispatch_shell(ShellAction::SetUnifiedFeedFilterQuery {
        container_id,
        query: "/überño/i".to_string(),
    });
    let wid = egui_shell.workspace().focused_id().expect("wid");
    assert_eq!(
        egui_shell
            .shell_core()
            .container_surface_view_model(wid, container_id)
            .expect("vm")
            .feed_items
            .len(),
        1
    );
    let _ = egui_shell.dispatch_shell(ShellAction::SetUnifiedFeedFilterQuery {
        container_id,
        query: String::new(),
    });
    assert_eq!(
        egui_shell
            .shell_core()
            .container_surface_view_model(wid, container_id)
            .expect("vm")
            .feed_items
            .len(),
        3
    );

    // Verify UnifiedFeed /regex/i + Unicode search stepping + VirtualStream::jump_list (Ctrl+o) restoration!
    {
        let uf = egui_shell
            .shell_core_mut()
            .unified_feed_stream_mut(container_id, false);
        let _ = uf.set_focus(0, None);
        uf.scroll_y = 188.0;
    }
    let _ = egui_shell.dispatch_shell(ShellAction::Command {
        window_id: Some(wid),
        command: ShellCommand::OpenSearch,
    });
    let _ = egui_shell.dispatch_shell(ShellAction::SearchQueryChanged {
        window_id: wid,
        query: "/überño.*привет/i".to_string(),
    });
    let _ = egui_shell.dispatch_shell(ShellAction::SearchStep {
        window_id: Some(wid),
        forward: true,
    });
    {
        let uf = egui_shell
            .shell_core()
            .unified_feed_stream(container_id)
            .expect("uf");
        assert_eq!(
            uf.focused_idx, 2,
            "UnifiedFeed SearchStep must jump to Unicode-matched note item"
        );
        assert_eq!(
            uf.jump_list.entries().last().map(|e| e.scroll_y),
            Some(188.0),
            "UnifiedFeed SearchStep must record pre-search scroll_y directly in VirtualStream::jump_list"
        );
    }
    let _ = egui_shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
        container_id,
        action_id: STREAM_ACTION_JUMP_BACK.to_string(),
    });
    {
        let uf = egui_shell
            .shell_core()
            .unified_feed_stream(container_id)
            .expect("uf");
        assert_eq!(
            uf.focused_idx, 0,
            "Ctrl+o JumpBack must restore pre-search item 0"
        );
        assert_eq!(
            uf.scroll_y, 188.0,
            "Ctrl+o JumpBack must restore pre-search scroll_y"
        );
    }
}

#[tokio::test]
async fn unified_feed_hybrid_filter_editor_two_way_syncs_quick_add_toggles_and_text_area_in_iced() {
    use scry_runtime::SettingsControlSpec;

    let sandbox = TestSandbox::new("unified_feed_hybrid_filters_iced");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let router = scry_iced::ViewRouter::new().with_plugin(NotesPlugin::new());
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);

    // 1. Add a rule via Quick-Add -> updates unified_feed_filter_rules_text live
    for msg in [
        ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(FeedFilterAction::CollapseStub),
        ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern("/spoiler\\s+alert/i".to_string()),
        ShellSettingsMessage::AddUnifiedFeedFilterRule,
    ] {
        let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
            msg, false,
        )));
    }

    let spec = shell
        .settings()
        .global_section_spec("appearance", shell.router().runtime());
    match spec.find_text_area("unified_feed_filter_rules_text") {
        Some(SettingsControlSpec::TextArea { value, .. }) => {
            assert_eq!(value, "/spoiler\\s+alert/i; stub");
        }
        other => panic!("expected unified_feed_filter_rules_text TextArea, got {other:?}"),
    }

    // 2. Edit unified_feed_filter_rules_text directly -> updates unified_feed_filter_rules live!
    let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetUnifiedFeedFilterRulesText(
            "# comment\ncrypto scam; hide\n#ad; stub\n# disabled: @bot; hide".to_string(),
        ),
        false,
    )));
    assert_eq!(shell.settings().unified_feed_filter_rules.len(), 3);
    assert_eq!(
        shell.settings().unified_feed_filter_rules[1].action,
        FeedFilterAction::CollapseStub
    );
    assert!(!shell.settings().unified_feed_filter_rules[2].enabled);

    // 3. Invalid regex in unified_feed_filter_rules_text keeps 3 valid rules without panic
    let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetUnifiedFeedFilterRulesText("/[unclosed(/i; hide".to_string()),
        false,
    )));
    assert_eq!(shell.settings().unified_feed_filter_rules.len(), 3);

    // 4. Open scry://settings/appearance in scry-iced and lay out multi-line text_editor cleanly
    let _ = shell.open_settings_tab(Some("appearance"));
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let mut el = shell.view();
    let mut tree = Tree::empty();
    tree.diff(&mut el);
    el.layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1100.0, 800.0)),
    );
    assert!(tree.size.width > 0.0);
}

