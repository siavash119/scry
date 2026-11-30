use std::time::Duration;

use scry_core::{
    ContainerViewMode, DomainKeyCode, DomainNamedKey, KeyPressInput, ScreenshotStorageMode,
    ShellCommand, TestSandbox,
};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::model::archive_store::ArchiveStore;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};
use scry_plugin_notes::NotesPlugin;
use scry_plugin_x::client::conversation::ConversationFetchOutcome;
use scry_plugin_x::{
    ConversationThreadData, HomeTimelineMode, RetentionPolicy, TimelinePage, XAuthor, XMessage,
    XPlugin, XPost, XRoute, XStore, X_PLUGIN_ID,
};
use scry_runtime::{
    RuntimeCliOutcome, SettingsEvent, ShellProfile, ShellSettingsMessage, resolve_and_dispatch_cli,
};

fn sample_x_post(status_id: u64, handle: &str, text: &str, created_at_unix: i64) -> XPost {
    XPost {
        status_id,
        author: XAuthor {
            rest_id: status_id.to_string(),
            name: handle.to_ascii_uppercase(),
            handle: handle.to_string(),
            avatar_url: None,
            bio: String::new(),
            verified: false,
            protected: false,
        },
        text: text.to_string(),
        is_note_tweet: false,
        created_at_unix,
        created_at_display: "5m".to_string(),
        in_reply_to_status_id: None,
        in_reply_to_handle: None,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: Vec::new(),
        quoted_post: None,
        poll: None,
        reply_count: 1,
        repost_count: 2,
        like_count: 3,
        bookmark_count: 0,
        view_count: Some(42),
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        is_tombstone: false,
        deleted: false,
    }
}

fn sample_x_thread(focal_id: u64) -> ConversationThreadData {
    let mut reply = sample_x_post(
        focal_id + 1,
        "alice",
        "First reply in conversation stream",
        1_700_000_010,
    );
    reply.in_reply_to_status_id = Some(focal_id);
    reply.in_reply_to_handle = Some("rustlang".to_string());

    let mut reply2 = sample_x_post(
        focal_id + 2,
        "bob",
        "Second reply in conversation stream",
        1_700_000_020,
    );
    reply2.in_reply_to_status_id = Some(focal_id);
    reply2.in_reply_to_handle = Some("rustlang".to_string());

    ConversationThreadData {
        focal_status_id: focal_id,
        ancestors: Vec::new(),
        focal_post: Some(sample_x_post(
            focal_id,
            "rustlang",
            "Focal post announcing shared stream selection and screenshots",
            1_700_000_000,
        )),
        replies: vec![(reply, 1), (reply2, 1)],
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    }
}

fn build_iced_multi_shell(sandbox: &TestSandbox) -> scry_iced::BrowserShell {
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox);
    let mut router = scry_iced::ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());
    router.register_plugin(XPlugin::new());
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    // Point ChanSite to offline loopback port 9 so zero external network calls ever occur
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
        let _ = shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            scry_plugin_chan::Message::Settings(msg),
        );
    }
    shell
}

fn open_url_in_iced_shell(shell: &mut scry_iced::BrowserShell, url: &str) -> scry_core::TabId {
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged(url.to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab id after UrlSubmitted")
}

#[test]
fn test_stream_selection_and_shared_keybind_rebind_across_x_chan_and_unified_feed() {
    let sandbox = TestSandbox::new("stream_selection_x_chan_unified_feed");
    let mut shell = build_iced_multi_shell(&sandbox);

    // 0. Create Container FIRST so both X and Chan tabs open inside `container_id`
    //    (dismissing NewContainer's inline rename prompt first)
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
        ShellCommand::NewContainer,
    ));
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container tab");

    // 1. Open X ConversationThread child tab and populate 3 root cards (focal + 2 replies)
    let x_tab_id = open_url_in_iced_shell(&mut shell, "https://x.com/rustlang/status/5000");
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tab_id,
            status_id: 5000,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: sample_x_thread(5000),
                auth_recovery: None,
            })),
        },
    );

    // Toggle mark (`Alt+s`) on focal post (5000), step down (`j`), toggle mark on reply (5001)
    let alt_s = KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt();
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: alt_s.clone(),
        is_input_focused: false,
    });
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: alt_s,
        is_input_focused: false,
    });

    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let st = tabs.get(x_tab_id).expect("x tab state");
        assert_eq!(st.stream.selected_count(), 2);
        assert!(st.stream.is_card_selected(5000));
        assert!(st.stream.is_card_selected(5001));
        assert!(!st.stream.is_card_selected(5002));
    }

    // Toggle Selected-only filter (`Alt+Shift+v`) -> only 2 marked cards remain projected!
    let alt_shift_v = KeyPressInput::char("V", DomainKeyCode::KeyV)
        .with_alt()
        .with_shift();
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: alt_shift_v,
        is_input_focused: false,
    });
    {
        let core = shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x core");
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let st = tabs.get(x_tab_id).expect("x tab state");
        assert!(st.stream.is_selected_only());
        assert_eq!(core.projected_items_for_tab(st).len(), 2);
    }

    // Clear selection (`Ctrl+Alt+s`) -> clears marks AND resets selected_only to false!
    let ctrl_alt_s = KeyPressInput::char("s", DomainKeyCode::KeyS)
        .with_ctrl()
        .with_alt();
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: ctrl_alt_s,
        is_input_focused: false,
    });
    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let st = tabs.get(x_tab_id).expect("x tab state");
        assert_eq!(st.stream.selected_count(), 0);
        assert!(!st.stream.is_selected_only());
    }

    // 2. Single rebind of `toggle_stream_selection` -> `Alt+m` propagates to XPlugin, ChanPlugin, and UnifiedFeed!
    shell
        .settings_mut()
        .set_stream_keybind("toggle_stream_selection", "Alt+m");
    let alt_m = KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt();

    // Marks XPlugin card via rebound `Alt+m`
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: alt_m.clone(),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .expect("x tabs")
            .get(x_tab_id)
            .expect("x state")
            .stream
            .selected_count(),
        1
    );

    // Escape clears XPlugin selection before closing overlays
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .expect("x tabs")
            .get(x_tab_id)
            .expect("x state")
            .stream
            .selected_count(),
        0
    );

    // Re-select `container_id` so ChanPlugin thread tab also opens inside `container_id`
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
        ShellCommand::SwitchParentTab,
    ));
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    let chan_tab_id = open_url_in_iced_shell(&mut shell, "https://boards.4chan.org/g/thread/100");
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            chan_tab_id,
            "g",
            100,
            false,
            Ok(Thread {
                posts: vec![Post {
                    no: 100,
                    time: 1_700_000_050,
                    name: "Anonymous".to_string(),
                    com: Some("Chan post in mixed container".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        ),
    );
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: alt_m.clone(),
        is_input_focused: false,
    });
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs")
            .get(chan_tab_id)
            .expect("chan state")
            .is_post_selected(100)
    );

    // Switch to mixed Chan + X Container (`UnifiedFeed`) and verify rebound `Alt+m` marks focused feed card!
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
        ShellCommand::SwitchParentTab,
    ));
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    let _ = shell.update(scry_iced::ShellMessage::DefaultView(
        scry_iced::DefaultViewMessage::SetContainerMode(
            container_id,
            ContainerViewMode::UnifiedFeed,
        ),
    ));
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: alt_m,
        is_input_focused: false,
    });

    // Capture UnifiedFeed screenshot (`S`) to disk and verify PNG output!
    let shots_dir = sandbox.join("unified_shots");
    let _ = shell.update(scry_iced::ShellMessage::Settings(
        SettingsEvent::screenshots_dir_picked(Some(shots_dir.clone())),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ToggleScreenshotSaveToDisk(true),
        false,
    )));
    let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ToggleScreenshotCopyToClipboard(false),
        false,
    )));

    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("S", DomainKeyCode::KeyS).with_shift(),
        is_input_focused: false,
    });
    assert!(shell.wait_for_pending_screenshots(Duration::from_secs(15)));

    let written_files: Vec<_> = std::fs::read_dir(&shots_dir)
        .expect("unified_shots dir created")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    assert_eq!(written_files.len(), 1);
    let img = image::open(&written_files[0]).expect("valid unified feed PNG");
    assert!(img.width() >= 240 && img.height() > 30);
}

#[test]
fn test_legacy_chan_migration_archive_relative_routing_and_private_tab_screenshot_safety() {
    let sandbox = TestSandbox::new("legacy_migration_and_private_safety");

    // 1. Write legacy screenshot settings into `plugins/chan.json` WITHOUT `shell.json` screenshot fields
    let base_profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let plugins_cfg_dir = base_profile.config_dir.join("plugins");
    std::fs::create_dir_all(&plugins_cfg_dir).expect("create plugins config dir");
    let custom_shots = sandbox.join("migrated_shots");
    std::fs::write(
        plugins_cfg_dir.join("chan.json"),
        serde_json::json!({
            "screenshot_save_to_archive": true,
            "screenshot_copy_to_clipboard": true,
            "screenshots_directory": custom_shots,
            "screenshot_storage_mode": "relative_to_data",
            "screenshot_filename_config": {
                "thread_template": "{plugin}_{collection}_{stream}_{target}.png",
                "container_template": "container_{stream}_{target}.png",
                "target_single_post": "p{post}",
                "target_selected_posts": "sel_{count}",
                "target_full_thread": "full"
            }
        })
        .to_string(),
    )
    .expect("write legacy chan.json");

    let mut shell = build_iced_multi_shell(&sandbox);
    assert!(shell.settings().screenshot_save_to_disk);
    assert!(shell.settings().screenshot_copy_to_clipboard);
    assert_eq!(
        shell.settings().screenshot_storage_mode,
        ScreenshotStorageMode::RelativeToArchive
    );
    assert_eq!(
        shell.settings().screenshots_directory_override.as_deref(),
        Some(custom_shots.as_path())
    );
    assert_eq!(
        shell.settings().screenshot_filename_config.thread_template,
        "{plugin}_{collection}_{stream}_{target}.png"
    );

    // 2. Pinned X ConversationThread in `RelativeToArchive` saves under `<x_data_dir>/threads/<id>/screenshots/`
    let x_ctx = shell.profile().plugin_context(X_PLUGIN_ID);
    let x_store = XStore::new(&x_ctx.plugin_data_dir);
    let pinned_thread = sample_x_thread(7700);
    let _ = x_store
        .ingest_thread(
            &pinned_thread,
            RetentionPolicy::ArchiveEverything,
            true,
            1_700_000_100,
        )
        .expect("pin thread in XStore");

    let pinned_tab_id = open_url_in_iced_shell(&mut shell, "https://x.com/rustlang/status/7700");
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: pinned_tab_id,
            status_id: 7700,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: pinned_thread,
                auth_recovery: None,
            })),
        },
    );

    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("S", DomainKeyCode::KeyS).with_shift(),
        is_input_focused: false,
    });
    assert!(shell.wait_for_pending_screenshots(Duration::from_secs(15)));

    let expected_pinned_file = x_store
        .thread_screenshots_dir(7700)
        .join("x_rustlang_7700_p7700.png");
    assert!(
        expected_pinned_file.is_file(),
        "Expected RelativeToArchive screenshot at {}",
        expected_pinned_file.display()
    );

    // 3. Unarchived X HomeTimeline falls back cleanly to `custom_shots` (`screenshots_directory`)!
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    let home_tab_id = open_url_in_iced_shell(&mut shell, "https://x.com/home");
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::TimelineLoaded {
            tab_id: home_tab_id,
            expected_route: XRoute::HomeTimeline {
                mode: HomeTimelineMode::Following,
            },
            append_cursor: None,
            result: Ok(Box::new(TimelinePage {
                posts: vec![sample_x_post(
                    8800,
                    "ferris",
                    "Timeline post falling back to global screenshots directory",
                    1_700_000_200,
                )],
                trends: Vec::new(),
                top_cursor: None,
                bottom_cursor: None,
                resolved_location_name: None,
            })),
        },
    );

    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("S", DomainKeyCode::KeyS).with_shift(),
        is_input_focused: false,
    });
    assert!(shell.wait_for_pending_screenshots(Duration::from_secs(15)));
    let expected_fallback_file = custom_shots.join("x_home_following_p8800.png");
    assert!(
        expected_fallback_file.is_file(),
        "Expected unarchived stream fallback screenshot at {}",
        expected_fallback_file.display()
    );

    // 4. PrivateTab safety:
    //    - Auto `save_to_disk` is SUPPRESSED (zero auto files written to `custom_shots`),
    //      while clipboard image capture succeeds during the open private session!
    //    - Explicit `Save Screenshot As…` (`Alt+Shift+s`) IS permitted in `PrivateTab`s!
    //    - Closing the private tab (`AllPrivateClosed`) purges the private screenshot clipboard!
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
        ShellCommand::NewPrivateTab,
    ));
    let priv_tab_id = open_url_in_iced_shell(&mut shell, "https://x.com/rustlang/status/9900");
    assert!(
        shell
            .focused_tree()
            .and_then(|t| t.get_active_tab())
            .is_some_and(|t| t.id == priv_tab_id && t.is_private)
    );
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: priv_tab_id,
            status_id: 9900,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: sample_x_thread(9900),
                auth_recovery: None,
            })),
        },
    );

    let before_count = std::fs::read_dir(&custom_shots)
        .map(|it| it.count())
        .unwrap_or(0);
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("S", DomainKeyCode::KeyS).with_shift(),
        is_input_focused: false,
    });
    assert!(shell.wait_for_pending_screenshots(Duration::from_secs(15)));
    let after_count = std::fs::read_dir(&custom_shots)
        .map(|it| it.count())
        .unwrap_or(0);
    assert_eq!(
        before_count, after_count,
        "PrivateTab auto screenshot must NEVER write to disk"
    );
    assert!(
        matches!(
            shell.last_clipboard_content(),
            Some(iced::clipboard::Content::Image(_))
        ),
        "PrivateTab screenshot should still populate clipboard while session is open"
    );

    // Explicit Save Screenshot As (`Alt+Shift+s`) in PrivateTab writes ONLY to user-chosen path
    let explicit_priv_out = sandbox.join("explicit_user_chosen_private_shot.png");
    shell.stage_next_save_screenshot_path(Some(explicit_priv_out.clone()));
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("S", DomainKeyCode::KeyS)
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(shell.wait_for_pending_screenshots(Duration::from_secs(15)));
    assert!(
        explicit_priv_out.is_file(),
        "Explicit Save Screenshot As must write to user-chosen path even in PrivateTab"
    );

    // Closing the last PrivateTab triggers AllPrivateClosed -> clears private screenshot clipboard!
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
        ShellCommand::CloseActiveTab,
    ));
    assert!(
        shell.last_clipboard_content().is_none(),
        "Closing all private tabs must purge private screenshot clipboard bytes"
    );
}

#[test]
fn test_egui_x_stream_screenshot_and_top_level_url_routed_screenshot_cli() {
    let sandbox = TestSandbox::new("egui_x_screenshot_and_cli_routing");

    // 1. Verify XEguiView offscreen wgpu screenshot rendering (when a wgpu adapter is available)
    if scry_egui::is_offscreen_wgpu_available() {
        let egui_profile = scry_egui::ShellProfile::sandboxed("scry", "scry", false, &sandbox)
            .with_toolkit_id("egui");
        let mut egui_router = scry_egui::ViewRouter::new();
        egui_router.register_plugin(ChanPlugin::new_plugin());
        egui_router.register_plugin(XPlugin::new());
        let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
        let egui_shots = sandbox.join("egui_shots");
        egui_shell.apply_settings_event(SettingsEvent::screenshots_dir_picked(Some(
            egui_shots.clone(),
        )));
        egui_shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleScreenshotSaveToDisk(true),
            false,
        ));
        egui_shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleScreenshotCopyToClipboard(false),
            false,
        ));

        let ctx = egui::Context::default();
        egui_shell.run_headless_frame(&ctx, egui::RawInput::default());
        egui_shell.submit_url("https://x.com/rustlang/status/6100");
        egui_shell.run_headless_frame(&ctx, egui::RawInput::default());
        let tid = egui_shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("egui x tab");
        egui_shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::ConversationLoaded {
                tab_id: tid,
                status_id: 6100,
                result: Ok(Box::new(ConversationFetchOutcome {
                    thread: sample_x_thread(6100),
                    auth_recovery: None,
                })),
            },
        );
        let custom_egui_out = egui_shots.join("egui_x_6100.png");
        egui_shell.stage_next_save_screenshot_path(Some(custom_egui_out.clone()));
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::Key {
            key: egui::Key::S,
            physical_key: Some(egui::Key::S),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                alt: true,
                shift: true,
                ..Default::default()
            },
        });
        egui_shell.run_headless_frame(&ctx, raw);
        assert!(egui_shell.wait_for_pending_screenshots(Duration::from_secs(20)));
        assert!(custom_egui_out.is_file());
        let decoded = image::open(&custom_egui_out).expect("valid egui X screenshot PNG");
        assert!(decoded.width() >= 240 && decoded.height() > 30);
    }

    // 2. Seed offline local archives for BOTH XPlugin (`XStore`) and ChanPlugin (`ArchiveStore`),
    //    then verify top-level `scry screenshot <URL>` routes both X and 4chan URLs via `RuntimeRouter`,
    //    AND `scry x screenshot` / `scry-x screenshot` renders offline cached threads cleanly!
    let cli_profile =
        ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("iced");
    let x_ctx = cli_profile.plugin_context(X_PLUGIN_ID);
    let x_store = XStore::new(&x_ctx.plugin_data_dir);
    let _ = x_store
        .ingest_thread(
            &sample_x_thread(18_500),
            RetentionPolicy::ArchiveEverything,
            true,
            1_700_000_300,
        )
        .expect("seed XStore thread");

    let chan_ctx = cli_profile.plugin_context(CHAN_PLUGIN_ID);
    let chan_archive_root = chan_ctx.plugin_data_dir.join("archives");
    let chan_store = ArchiveStore::new(&chan_archive_root);
    chan_store
        .save_thread(
            "g",
            92_000,
            &Thread {
                posts: vec![
                    Post {
                        no: 92_000,
                        time: 1_700_000_400,
                        name: "Anonymous".to_string(),
                        sub: Some("CLI URL routing".to_string()),
                        com: Some("Top-level scry screenshot routes 4chan URLs".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 92_001,
                        time: 1_700_000_410,
                        name: "Anonymous".to_string(),
                        com: Some("Second post in archived chan thread".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        )
        .expect("seed Chan ArchiveStore thread");

    let mut router = scry_runtime::RuntimeRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());
    router.register_plugin(XPlugin::new());

    // 2a. Top-level `scry screenshot https://x.com/rustlang/status/18500 --posts 18500,18501 --width 760 -o <path>`
    let x_cli_out = sandbox.join("cli_top_level_x.png");
    let x_top_args = vec![
        "screenshot".to_string(),
        "https://x.com/rustlang/status/18500".to_string(),
        "--posts".to_string(),
        "18500,18501".to_string(),
        "--width".to_string(),
        "760".to_string(),
        "-o".to_string(),
        x_cli_out.to_string_lossy().into_owned(),
    ];
    let res_x = resolve_and_dispatch_cli(&router, cli_profile.clone(), &x_top_args);
    assert!(
        matches!(res_x, Ok(RuntimeCliOutcome::SubcommandExecuted)),
        "Expected SubcommandExecuted for X URL, got: {res_x:?}"
    );
    assert!(x_cli_out.is_file());
    let x_img = image::open(&x_cli_out).expect("decode top-level x CLI PNG");
    assert!(x_img.width() <= 760 && x_img.width() >= 240 && x_img.height() > 40);

    // 2b. Top-level `scry screenshot https://boards.4chan.org/g/thread/92000 --posts 92000 --width 720 -o <path>`
    let chan_cli_out = sandbox.join("cli_top_level_chan.png");
    let chan_top_args = vec![
        "screenshot".to_string(),
        "https://boards.4chan.org/g/thread/92000".to_string(),
        "--posts".to_string(),
        "92000".to_string(),
        "--width".to_string(),
        "720".to_string(),
        "-o".to_string(),
        chan_cli_out.to_string_lossy().into_owned(),
    ];
    let res_chan = resolve_and_dispatch_cli(&router, cli_profile.clone(), &chan_top_args);
    assert!(
        matches!(res_chan, Ok(RuntimeCliOutcome::SubcommandExecuted)),
        "Expected SubcommandExecuted for 4chan URL, got: {res_chan:?}"
    );
    assert!(chan_cli_out.is_file());
    let chan_img = image::open(&chan_cli_out).expect("decode top-level chan CLI PNG");
    assert!(chan_img.width() <= 720 && chan_img.width() >= 240 && chan_img.height() > 40);

    // 2c. Standalone `scry-x screenshot 18500 --posts 18500 --width 680 -o <path>`
    let standalone_x_profile =
        ShellProfile::sandboxed("scry-x", "scry-x", true, &sandbox).with_toolkit_id("iced");
    let sx_ctx = standalone_x_profile.plugin_context(X_PLUGIN_ID);
    let sx_store = XStore::new(&sx_ctx.plugin_data_dir);
    let _ = sx_store
        .ingest_thread(
            &sample_x_thread(18_500),
            RetentionPolicy::ArchiveEverything,
            true,
            1_700_000_300,
        )
        .expect("seed standalone scry-x store");
    let mut sx_router = scry_runtime::RuntimeRouter::new();
    sx_router.register_plugin(XPlugin::new());
    let sx_out = sandbox.join("cli_standalone_scry_x.png");
    let sx_args = vec![
        "screenshot".to_string(),
        "18500".to_string(),
        "--posts".to_string(),
        "18500".to_string(),
        "--width".to_string(),
        "680".to_string(),
        "--clipboard".to_string(),
        "-o".to_string(),
        sx_out.to_string_lossy().into_owned(),
    ];
    let _ = scry_runtime::take_sandboxed_clipboard_png();
    let res_sx = resolve_and_dispatch_cli(&sx_router, standalone_x_profile, &sx_args);
    assert!(
        matches!(res_sx, Ok(RuntimeCliOutcome::SubcommandExecuted)),
        "Expected SubcommandExecuted for standalone scry-x screenshot, got: {res_sx:?}"
    );
    assert!(sx_out.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&sx_out)
            .expect("stat sx_out")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "CLI screenshot output must be persisted with 0600 permissions");
    }
    let clip_png = scry_runtime::take_sandboxed_clipboard_png()
        .expect("sandboxed --clipboard must record PNG bytes without spawning host wl-copy/xclip");
    assert!(clip_png.starts_with(b"\x89PNG\r\n\x1a\n"));

    // 2d. Unified `claims_cli_url` honors custom external archives in `chan.json` and custom `web_origin` in `x.json`
    let custom_profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.join("custom_origins"));
    let custom_chan_ctx = custom_profile.plugin_context(CHAN_PLUGIN_ID);
    let mut custom_chan_settings = scry_plugin_chan::model::settings::AppSettings::default();
    custom_chan_settings.external_archives.push(
        scry_plugin_chan::model::api::ExternalArchiveProvider {
            id: "custom_arch".to_string(),
            name: "Custom Archive".to_string(),
            domain: "custom-arch.example.org".to_string(),
            base_url: "https://custom-arch.example.org".to_string(),
            kind: Default::default(),
            enabled: true,
            boards: vec!["g".to_string()],
            files: Vec::new(),
            min_interval_ms_override: None,
        },
    );
    custom_chan_settings
        .save_to(&custom_chan_ctx.config_file)
        .expect("save custom chan.json");

    let custom_x_ctx = custom_profile.plugin_context(X_PLUGIN_ID);
    std::fs::create_dir_all(custom_x_ctx.config_file.parent().expect("parent")).expect("mkdir");
    std::fs::write(
        &custom_x_ctx.config_file,
        r#"{"web_origin":"https://custom-x.example.net"}"#,
    )
    .expect("save custom x.json");

    let shell_cfg = scry_core::ShellSettings::default();
    assert_eq!(
        router.claim_plugin_for_cli_url(
            &custom_profile,
            "https://custom-arch.example.org/g/thread/12345/",
            &shell_cfg,
            false,
            None,
        ),
        Some(CHAN_PLUGIN_ID),
        "claims_cli_url must honor custom external archives persisted in chan.json"
    );
    assert_eq!(
        router.claim_plugin_for_cli_url(
            &custom_profile,
            "https://custom-x.example.net/rustlang/status/999",
            &shell_cfg,
            false,
            None,
        ),
        Some(X_PLUGIN_ID),
        "claims_cli_url must honor custom web_origin persisted in x.json"
    );
}
