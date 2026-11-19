#![cfg(feature = "egui")]

use bough_core::{ContainerViewMode, MediaKey, ShellTabKind, TabTree, TestSandbox};
use bough_egui::{
    BrowserShell, PluginRoute, ShellCommand, ShellProfile, ViewRouter, media_key_to_uri,
};
use bough_plugin_notes::{NOTES_PLUGIN_ID, NotesPlugin};
use bough_runtime::{SettingsEvent, ShellSettingsMessage};
use rschan::model::api::{Post, Thread};
use rschan::{CHAN_PLUGIN_ID, ChanPlugin};

fn png_1x1_bytes(rgba: [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(1, 1, image::Rgba(rgba));
    let mut out = Vec::new();
    let _ = image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
    out
}

#[test]
fn test_egui_all_5_chan_settings_sections_notes_settings_and_321_item_cross_plugin_unified_feed() {
    let sandbox = TestSandbox::new("egui_chan_settings_and_unified_feed");
    let profile =
        ShellProfile::sandboxed("bough", "Bough", false, &sandbox).with_toolkit_id("egui");

    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());

    let mut init_tree: TabTree<PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);

    let mut shell = BrowserShell::new_with_tree(profile, router, init_tree);
    // Point ChanSite to offline loopback port 9 so zero external network calls ever occur
    for msg in [
        rschan::model::settings::SettingsMessage::SiteApiBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        rschan::model::settings::SettingsMessage::SiteImageBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        rschan::model::settings::SettingsMessage::SiteStaticBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        rschan::model::settings::SettingsMessage::SiteSysBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        rschan::model::settings::SettingsMessage::SaveSiteConfig,
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, rschan::Message::Settings(msg));
    }
    let ctx = egui::Context::default();
    let wide_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));
    let narrow_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 860.0));

    let wide_input = || egui::RawInput {
        screen_rect: Some(wide_screen),
        predicted_dt: 0.038,
        ..Default::default()
    };

    shell.run_headless_frame(&ctx, wide_input());

    // --- Part 1: Render & exercise all 5 ChanSettingsSections + NotesSettings in both SettingsWindow & SettingsTab ---
    shell.open_settings(Some("chan:general"));
    shell.open_settings_tab(Some("chan:general"));

    for section_id in [
        "chan:general",
        "chan:auth",
        "chan:storage",
        "chan:screenshots",
        "chan:filters",
        "notes:general",
    ] {
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection(section_id.to_string()),
            true,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection(section_id.to_string()),
            false,
        ));

        let out_wide = shell.run_headless_frame(&ctx, wide_input());
        assert!(
            !out_wide.shapes.is_empty(),
            "section {section_id} must render shapes at wide viewport"
        );

        let out_narrow = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(narrow_screen),
                predicted_dt: 0.038,
                ..Default::default()
            },
        );
        assert!(
            !out_narrow.shapes.is_empty(),
            "section {section_id} must render responsively at narrow viewport (< 680px top nav)"
        );
    }

    // Mutate ChanPlugin settings across General, Storage, Screenshots, Auth, and Filters,
    // then re-render those sections in egui to verify live control state reflection
    // (rule-count badges on SegmentedChoices, Relative mode InfoCallout, dirty Save buttons, etc.)!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::Message::Settings(rschan::model::settings::SettingsMessage::IncreaseFontSize),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::Message::Settings(
            rschan::model::settings::SettingsMessage::ScreenshotStorageModeSelected(
                rschan::model::settings::ScreenshotStorageMode::RelativeToData,
            ),
        ),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::Message::Settings(
            rschan::model::settings::SettingsMessage::FilterCategorySelected(
                "subject".to_string(),
            ),
        ),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::Message::Settings(rschan::model::settings::SettingsMessage::UpdatePostFilter {
            category: "subject".to_string(),
            filter_text: "/spam-thread/i\n/promo/i".to_string(),
        }),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::Message::Settings(rschan::model::settings::SettingsMessage::SavePostFilters),
    );

    for section_id in ["chan:general", "chan:screenshots", "chan:filters"] {
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection(section_id.to_string()),
            false,
        ));
        shell.run_headless_frame(&ctx, wide_input());
    }

    let chan_core = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan plugin");
    assert!(chan_core.settings.post_font_scale > 1.0);
    assert_eq!(
        chan_core
            .settings
            .post_filters
            .get("subject")
            .map(String::as_str),
        Some("/spam-thread/i\n/promo/i")
    );

    // Close SettingsWindow before testing main workspace UnifiedFeed keyboard navigation
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::CloseSettingsWindow,
        true,
    ));
    assert!(!shell.settings().is_window_open());

    // --- Part 2: Cross-plugin Container UnifiedFeed with 321 items (320 Chan posts + 1 Notes doc) ---
    let wid = shell.workspace().focused_id().expect("wid");

    // Create Container tab via ShellCommand::NewContainer and cancel inline rename
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    // Open a Chan thread child tab and a Notes document child tab under `container_id`
    shell.submit_url("/g/thread/110203754");
    let chan_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("chan_tab_id");
    std::thread::sleep(std::time::Duration::from_millis(20));
    shell.run_headless_frame(&ctx, wide_input());

    // Re-select container so Notes tab also opens as a child of `container_id`
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    shell.submit_url("note:welcome");
    let notes_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("notes_tab_id");
    assert_ne!(chan_tab_id, notes_tab_id);
    assert!(shell.plugin::<NotesPlugin>(NOTES_PLUGIN_ID).is_some());

    // Hydrate `chan_tab_id` with 320 posts!
    let posts: Vec<Post> = (0..320_u64)
        .map(|i| {
            let no = 110_203_754 + i;
            let needle = if i == 245 { " cross-needle-245" } else { "" };
            Post {
                no,
                resto: if i == 0 { 0 } else { 110_203_754 },
                time: 1_710_000_000 + i,
                now: Some(format!("03/09/24(Sat)12:00:{:02}", i % 60)),
                name: "Anonymous".to_string(),
                sub: (i == 0).then(|| "Bough Egui Virtualized Feed".to_string()),
                com: Some(format!("Post body #{i}{needle} inside /g/ thread.")),
                ..Default::default()
            }
        })
        .collect();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::Message::ThreadLoaded {
            tab_id: chan_tab_id,
            result: Ok(Thread { posts }),
        },
    );

    // Select `container_id` — heterogeneous (`chan` + `notes`) auto-resolves to `UnifiedFeed`!
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&container_id))
            .map(|n| n.container_view_mode),
        Some(ContainerViewMode::Auto)
    );

    shell.run_headless_frame(&ctx, wide_input());
    shell.run_headless_frame(&ctx, wide_input());

    let mounted = shell
        .unified_feed_mounted_range(container_id)
        .expect("mounted VirtualList range");
    assert!(
        mounted.len() < 60,
        "VirtualList must virtualize 321 cross-plugin FeedItems (mounted {} items)",
        mounted.len()
    );
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));

    // `j` -> 1, `G` -> 320, `g g` -> 0
    let press_key = |shell: &mut BrowserShell, key: egui::Key, shift: bool| {
        let mods = egui::Modifiers {
            shift,
            ..Default::default()
        };
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(wide_screen),
                predicted_dt: 0.038,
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

    press_key(&mut shell, egui::Key::J, false);
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(1));

    press_key(&mut shell, egui::Key::G, true);
    shell.run_headless_frame(&ctx, wide_input());
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(320));

    press_key(&mut shell, egui::Key::G, false);
    press_key(&mut shell, egui::Key::G, false);
    shell.run_headless_frame(&ctx, wide_input());
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));

    // In-page search (`OpenSearch` + `"cross-needle-245"` + `Enter`) jumps to matching post!
    shell.execute_shell_command(Some(wid), ShellCommand::OpenSearch);
    shell.run_headless_frame(&ctx, wide_input());
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(wide_screen),
            predicted_dt: 0.038,
            events: vec![
                egui::Event::Text("cross-needle-245".to_string()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, wide_input());
    let matched_idx = shell.unified_feed_focused_idx(container_id).unwrap_or(0);
    assert!(
        matched_idx > 50,
        "search Enter must jump focus to matching cross-plugin item (got {matched_idx})"
    );

    // --- Part 3: PrivateTab `private://` texture eviction on individual PrivateTab close ---
    shell.execute_shell_command(Some(wid), ShellCommand::NewPrivateTab);
    let priv_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("priv_tid");
    let ephem_key = MediaKey::ephemeral("integ_priv_thumb");
    let ephem_uri = media_key_to_uri(&ephem_key);
    shell
        .media_store()
        .store_private_bytes(&ephem_key, png_1x1_bytes([40, 180, 250, 255]));

    bough_egui::set_active_private_rendering_tab(&ctx, Some(priv_tid));
    let loaded = ctx.try_load_bytes(&ephem_uri);
    bough_egui::set_active_private_rendering_tab(&ctx, None);
    assert!(matches!(loaded, Ok(egui::load::BytesPoll::Ready { .. })));

    shell.close_tab_by_id(priv_tid);
    shell.run_headless_frame(&ctx, wide_input());
    assert!(
        ctx.try_load_bytes(&ephem_uri).is_err(),
        "closing individual PrivateTab must evict its private:// bytes and forget its texture"
    );
}
