#![cfg(all(
    feature = "egui",
    feature = "chan",
    feature = "notes",
    feature = "x",
    feature = "reddit",
    feature = "rss"
))]

use scry_core::{ContainerViewMode, MediaKey, ShellTabKind, TabTree, TestSandbox};
use scry_egui::{
    BrowserShell, PluginRoute, ShellCommand, ShellProfile, ViewRouter, media_key_to_uri,
};
use scry_plugin_notes::{NOTES_PLUGIN_ID, NotesPlugin};
use scry_runtime::{SettingsEvent, ShellSettingsMessage};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};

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
        ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");

    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());

    let mut init_tree: TabTree<PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);

    let mut shell = BrowserShell::new_with_tree(profile, router, init_tree);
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
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, scry_plugin_chan::Message::Settings(msg));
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
        "screenshots",
        "chan:general",
        "chan:auth",
        "chan:storage",
        "chan:external_archives",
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

    // Mutate Browser Shell General UI scale + ChanPlugin settings across General, Storage, Screenshots, Auth, and Filters,
    // then re-render those sections in egui to verify live control state reflection
    // (rule-count badges on SegmentedChoices, Relative mode InfoCallout, dirty Save buttons, etc.)!
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::IncreaseUiScale,
        false,
    ));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(scry_plugin_chan::model::settings::SettingsMessage::StepNumeric {
            field: scry_plugin_chan::model::settings::SettingsNumericField::AutoUpdateIntervalSecs,
            steps: 1,
        }),
    );
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetScreenshotStorageMode(
            scry_core::ScreenshotStorageMode::RelativeToArchive,
        ),
        false,
    ));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(
            scry_plugin_chan::model::settings::SettingsMessage::FilterCategorySelected(
                "subject".to_string(),
            ),
        ),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(scry_plugin_chan::model::settings::SettingsMessage::UpdatePostFilter {
            category: "subject".to_string(),
            filter_text: "/spam-thread/i\n/promo/i".to_string(),
        }),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(scry_plugin_chan::model::settings::SettingsMessage::SavePostFilters),
    );

    for section_id in ["appearance", "screenshots", "chan:general", "chan:filters"] {
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection(section_id.to_string()),
            false,
        ));
        shell.run_headless_frame(&ctx, wide_input());
    }

    assert!(shell.settings().shell_settings().ui_scale > 1.0);
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::ResetUiScale,
        false,
    ));
    let chan_core = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan plugin");
    assert_eq!(chan_core.settings.auto_update_interval_secs, 65);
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
                sub: (i == 0).then(|| "scry Egui Virtualized Feed".to_string()),
                com: Some(format!("Post body #{i}{needle} inside /g/ thread.")),
                ..Default::default()
            }
        })
        .collect();
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            chan_tab_id,
            "g",
            110_203_754,
            false,
            Ok(Thread::new(posts)),
        ),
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

    // `j` -> 1, `G` -> 320, `g` -> 0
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

    scry_egui::set_active_private_rendering_tab(&ctx, Some(priv_tid));
    let loaded = ctx.try_load_bytes(&ephem_uri);
    scry_egui::set_active_private_rendering_tab(&ctx, None);
    assert!(matches!(loaded, Ok(egui::load::BytesPoll::Ready { .. })));

    shell.close_tab_by_id(priv_tid);
    shell.run_headless_frame(&ctx, wide_input());
    assert!(
        ctx.try_load_bytes(&ephem_uri).is_err(),
        "closing individual PrivateTab must evict its private:// bytes and forget its texture"
    );
}

#[test]
fn test_egui_ui_scale_general_setting_and_shortcuts_never_mismatch_pixels_per_point_or_corrupt_galleys() {
    use std::sync::{Arc, Mutex};

    fn collect_text_shape_ppps(shape: &egui::epaint::Shape, out: &mut Vec<(f32, String)>) {
        match shape {
            egui::epaint::Shape::Text(ts) => {
                out.push((ts.galley.pixels_per_point, ts.galley.text().to_string()));
            }
            egui::epaint::Shape::Vec(vec) => {
                for s in vec {
                    collect_text_shape_ppps(s, out);
                }
            }
            _ => {}
        }
    }

    fn assert_output_tessellates_without_ppp_mismatch(
        ctx: &egui::Context,
        output: &egui::FullOutput,
        step_label: &str,
    ) -> Vec<String> {
        let out_ppp = output.pixels_per_point;
        let mut ppps = Vec::new();
        for clipped in &output.shapes {
            collect_text_shape_ppps(&clipped.shape, &mut ppps);
        }
        let mut all_texts = Vec::with_capacity(ppps.len());
        for (galley_ppp, txt) in ppps {
            assert!(
                (galley_ppp - out_ppp).abs() <= 1e-3,
                "{step_label}: text galley {txt:?} had pixels_per_point={galley_ppp} != output.pixels_per_point={out_ppp} (would trigger epaint WARNING and corrupt glyphs!)"
            );
            all_texts.push(txt);
        }
        let _ = ctx.tessellate(output.shapes.clone(), out_ppp);
        all_texts
    }

    // Shared queue of events to inject directly into child `ViewportClass::Immediate` `SettingsWindow`
    // *mid-frame* (while root viewport shapes are already laid out, matching native `eframe`!).
    let pending_child_events: Arc<Mutex<Vec<egui::Event>>> = Arc::new(Mutex::new(Vec::new()));
    let child_rendered_texts: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let child_ev_q = Arc::clone(&pending_child_events);
        let child_txts = Arc::clone(&child_rendered_texts);
        egui::Context::set_immediate_viewport_renderer(move |egui_ctx, mut immediate_viewport| {
            let vp_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(880.0, 640.0));
            let evs = child_ev_q
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            let mut raw = egui::RawInput {
                viewport_id: immediate_viewport.ids.this,
                screen_rect: Some(vp_rect),
                events: evs,
                ..Default::default()
            };
            raw.viewports.insert(
                immediate_viewport.ids.this,
                egui::ViewportInfo {
                    parent: Some(immediate_viewport.ids.parent),
                    inner_rect: Some(vp_rect),
                    ..Default::default()
                },
            );
            let mut child_out = egui_ctx.run_ui(raw, |ui| {
                (immediate_viewport.viewport_ui_cb)(ui);
            });
            child_out.textures_delta.clear();
            let txts = assert_output_tessellates_without_ppp_mismatch(
                egui_ctx,
                &child_out,
                "immediate child viewport",
            );
            if let Ok(mut g) = child_txts.lock() {
                *g = txts;
            }
        });
    }

    let sandbox = TestSandbox::new("egui_ui_scale_no_ppp_warning_or_corruption");
    let profile =
        ShellProfile::sandboxed("scry-egui-scale", "scry", false, &sandbox).with_toolkit_id("egui");
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());

    let mut tree: TabTree<PluginRoute> = TabTree::new();
    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let mut shell = BrowserShell::new_with_tree(profile, router, tree);

    for msg in [
        scry_plugin_chan::model::settings::SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        scry_plugin_chan::model::settings::SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
        scry_plugin_chan::model::settings::SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
        scry_plugin_chan::model::settings::SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
        scry_plugin_chan::model::settings::SettingsMessage::SaveSiteConfig,
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, scry_plugin_chan::Message::Settings(msg));
    }

    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
    let base_raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    // 1. Open a 4chan thread with rich comments (`>>quote`, `>greentext`, URL) so `RichCommentCacheKey`
    //    caches `Arc<Galley>`s at `1.0x` (`pixels_per_point = 1.0`).
    shell.submit_url("/g/thread/950000");
    std::thread::sleep(std::time::Duration::from_millis(15));
    let out0 = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out0, "boot");
    let thread_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("thread_tid");
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            thread_tid,
            "g",
            950_000,
            false,
            Ok(Thread {
                posts: vec![
                    Post {
                        no: 950_000,
                        resto: 0,
                        time: 1_715_950_000,
                        name: "Anonymous".to_string(),
                        com: Some("OP body with https://example.org and &gt;greentext".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 950_001,
                        resto: 950_000,
                        time: 1_715_950_001,
                        name: "Anonymous".to_string(),
                        com: Some("&gt;&gt;950000 Cached rich comment reply".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
        ),
    );
    let out_1x = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_1x, "thread 1.0x");
    assert!((ctx.zoom_factor() - 1.0).abs() < 1e-4);

    // 2. Open Settings (`Ctrl+,`): verify default section is `"appearance"` containing `"UI & Font Scale"`,
    //    `"UI Chrome Font Size"`, and `"Sidebar Tab Font Size"`, while `"chan:general"` exposes `"Post Font Size"` (`pt`).
    let wid = shell.workspace().focused_id().expect("wid");
    shell.execute_shell_command(Some(wid), ShellCommand::OpenSettings);
    assert_eq!(shell.settings().window_section(), "appearance");
    let out_app = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_app, "settings appearance root");
    let app_texts = child_rendered_texts.lock().expect("lock").clone();
    assert!(
        app_texts.iter().any(|t| t.contains("UI & Font Scale"))
            && app_texts.iter().any(|t| t.contains("UI Chrome Font Size"))
            && app_texts.iter().any(|t| t.contains("Sidebar Tab Font Size")),
        "Browser Shell Appearance section must expose 'UI & Font Scale', 'UI Chrome Font Size', and 'Sidebar Tab Font Size'"
    );
    assert!(
        !app_texts
            .iter()
            .any(|t| t.contains("Shortcuts:") || t.contains("Ctrl+=")),
        "Appearance UI text must omit hardcoded keybinding reminders per CODING_STANDARDS.md §4"
    );

    // Verify `apply_palette_to_style` preserves custom integer `ui_font_size` without clobbering back to 13pt
    {
        let mut st = egui::Style::default();
        scry_egui::apply_typography_with_size_to_style(&mut st, 17);
        scry_egui::apply_palette_to_style(&mut st, &scry_egui::DARK_PALETTE);
        assert_eq!(
            st.text_styles.get(&egui::TextStyle::Body).map(|f| f.size),
            Some(17.0)
        );
    }

    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::IncreaseUiFontSize,
        true,
    ));
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::IncreaseTabFontSize,
        true,
    ));
    assert_eq!(shell.settings().shell_settings().ui_font_size, 14);
    assert_eq!(shell.settings().shell_settings().tab_font_size, 13);

    // Post Font Size now lives globally in BrowserShell Appearance -> Display & Typography
    // (no longer duplicated inside ChanPlugin's Reading section).
    for _ in 0..3 {
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::IncreasePostFontSize,
            true,
        ));
    }
    assert_eq!(shell.settings().shell_settings().effective_post_font_size(), 16);
    let out_post_16pt = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_post_16pt, "post_font_size 16pt");

    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection("chan:general".to_string()),
        true,
    ));
    let out_chan_gen = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_chan_gen, "chan:general root");
    let chan_gen_texts = child_rendered_texts.lock().expect("lock").clone();
    assert!(
        !chan_gen_texts.iter().any(|t| t.contains("Post Font Size")),
        "4chan plugin settings must not duplicate global 'Post Font Size'"
    );

    // 3. Press `Ctrl+=`, `Ctrl+-`, and `Ctrl+0` BOTH on the root browser window AND mid-frame inside
    //    the Immediate `SettingsWindow` child viewport, verifying ZERO `pixels_per_point` mismatch!
    let ctrl_key_ev = |key: egui::Key| egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        },
    };

    for step in 1..=2 {
        let mut raw = base_raw();
        raw.events.push(ctrl_key_ev(egui::Key::Equals));
        raw.events.push(egui::Event::Text("=".to_string()));
        let out = shell.run_headless_frame(&ctx, raw);
        assert_output_tessellates_without_ppp_mismatch(&ctx, &out, &format!("root Ctrl+= #{step}"));
    }
    assert!((shell.settings().shell_settings().ui_scale - 1.2).abs() < 1e-4);
    assert!((ctx.zoom_factor() - 1.2).abs() < 1e-4);

    // Inject `Ctrl+=` mid-frame inside the Immediate `SettingsWindow` child viewport -> `1.3x` on next root pass!
    pending_child_events
        .lock()
        .expect("lock")
        .push(ctrl_key_ev(egui::Key::Equals));
    let out_mid_plus = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_mid_plus, "mid-frame settings Ctrl+=");
    let out_settled_plus = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_settled_plus, "settled settings Ctrl+=");
    assert!((shell.settings().shell_settings().ui_scale - 1.3).abs() < 1e-4);
    assert!((ctx.zoom_factor() - 1.3).abs() < 1e-4);

    // Inject `Ctrl+-` mid-frame inside SettingsWindow -> `1.2x`
    pending_child_events
        .lock()
        .expect("lock")
        .push(ctrl_key_ev(egui::Key::Minus));
    let out_mid_minus = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_mid_minus, "mid-frame settings Ctrl+-");
    let out_settled_minus = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_settled_minus, "settled settings Ctrl+-");
    assert!((shell.settings().shell_settings().ui_scale - 1.2).abs() < 1e-4);
    assert!((ctx.zoom_factor() - 1.2).abs() < 1e-4);

    // Inject `Ctrl+0` mid-frame inside SettingsWindow -> `1.0x`
    pending_child_events
        .lock()
        .expect("lock")
        .push(ctrl_key_ev(egui::Key::Num0));
    let out_mid_zero = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_mid_zero, "mid-frame settings Ctrl+0");
    let out_settled_zero = shell.run_headless_frame(&ctx, base_raw());
    assert_output_tessellates_without_ppp_mismatch(&ctx, &out_settled_zero, "settled settings Ctrl+0");
    assert!((shell.settings().shell_settings().ui_scale - 1.0).abs() < 1e-4);
    assert!((ctx.zoom_factor() - 1.0).abs() < 1e-4);
}

#[test]
fn test_egui_external_archives_and_network_settings_section_mutates_rate_limiter_live() {
    let sandbox = TestSandbox::new("egui_external_archives_network_settings");
    let profile =
        ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox).with_toolkit_id("egui");
    let router = ViewRouter::new().with_plugin(ChanPlugin::new_plugin());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    shell.run_headless_frame(&ctx, raw());
    shell.open_settings_tab(Some("chan:external_archives"));
    let out = shell.run_headless_frame(&ctx, raw());

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        let mut texts = Vec::new();
        for clipped in shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                texts.push(t.galley.text().to_string());
            } else if let egui::epaint::Shape::Vec(inner) = &clipped.shape {
                for s in inner {
                    if let egui::epaint::Shape::Text(t) = s {
                        texts.push(t.galley.text().to_string());
                    }
                }
            }
        }
        texts
    }

    let rendered = collect_texts(&out.shapes);
    for expected in [
        "External Archives",
        "Enforce Request Rate Limits",
        "ChanSite API Min Interval",
        "ChanSite Media Max Concurrent",
        "ExternalArchive API Min Interval",
        "ExternalArchive Media Max Concurrent",
        "1050ms",
        "1500ms",
    ] {
        assert!(
            rendered.iter().any(|t| t.contains(expected)),
            "Expected '{expected}' in rendered egui External Archives section; got: {rendered:?}"
        );
    }

    for msg in [
        scry_plugin_chan::model::settings::SettingsMessage::ToggleEnforceRateLimits,
        scry_plugin_chan::model::settings::SettingsMessage::StepNumeric {
            field: scry_plugin_chan::model::settings::SettingsNumericField::ChanApiMinIntervalMs,
            steps: 1,
        },
        scry_plugin_chan::model::settings::SettingsMessage::StepNumeric {
            field: scry_plugin_chan::model::settings::SettingsNumericField::ChanMediaMaxConcurrent,
            steps: 1,
        },
        scry_plugin_chan::model::settings::SettingsMessage::StepNumeric {
            field: scry_plugin_chan::model::settings::SettingsNumericField::ArchiveApiMinIntervalMs,
            steps: -1,
        },
        scry_plugin_chan::model::settings::SettingsMessage::StepNumeric {
            field: scry_plugin_chan::model::settings::SettingsNumericField::ArchiveMediaMaxConcurrent,
            steps: 1,
        },
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, scry_plugin_chan::Message::Settings(msg));
    }
    shell.run_headless_frame(&ctx, raw());

    let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
    assert!(!chan.settings.enforce_rate_limits);
    assert_eq!(chan.settings.chan_api_min_interval_ms, 1100);
    assert_eq!(chan.settings.chan_media_max_concurrent, 7);
    assert_eq!(chan.settings.archive_api_min_interval_ms, 1400);
    assert_eq!(chan.settings.archive_media_max_concurrent, 4);

    let live_cfg = chan.repo.rate_limit_config();
    assert!(!live_cfg.enforce_rate_limits);
    assert_eq!(live_cfg.chan_api_min_interval_ms, 1100);
    assert_eq!(live_cfg.chan_media_max_concurrent, 7);
    assert_eq!(live_cfg.archive_api_min_interval_ms, 1400);
    assert_eq!(live_cfg.archive_media_max_concurrent, 4);

    // Reset back to defaults
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(scry_plugin_chan::model::settings::SettingsMessage::ResetRateLimits),
    );
    let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
    assert!(chan.settings.enforce_rate_limits);
    assert_eq!(chan.settings.chan_api_min_interval_ms, 1050);
    assert_eq!(chan.settings.chan_media_max_concurrent, 6);
    assert_eq!(chan.settings.archive_api_min_interval_ms, 1500);
    assert_eq!(chan.settings.archive_media_max_concurrent, 3);
    assert_eq!(
        chan.repo.rate_limit_config(),
        chan.settings.rate_limit_config()
    );
}

#[test]
fn test_egui_all_5_declarative_global_shell_sections_color_hex_row_and_keybind_capture_row() {
    use scry_runtime::KeybindDraftKey;

    let sandbox = TestSandbox::new("egui_declarative_global_sections_all_5");
    let profile =
        ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");

    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());

    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let wide_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 4200.0));
    let narrow_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(580.0, 4200.0));
    let raw_wide = || egui::RawInput {
        screen_rect: Some(wide_rect),
        predicted_dt: 0.016,
        ..Default::default()
    };

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        let mut texts = Vec::new();
        for clipped in shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                texts.push(t.galley.text().to_string());
            } else if let egui::epaint::Shape::Vec(inner) = &clipped.shape {
                for s in inner {
                    if let egui::epaint::Shape::Text(t) = s {
                        texts.push(t.galley.text().to_string());
                    }
                }
            }
        }
        texts
    }

    shell.open_settings(Some("appearance"));
    shell.open_settings_tab(Some("appearance"));

    // 1. Appearance: custom theme hex editor + invalid hex draft renders "Invalid hex" badge
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetGlobalTheme("custom".to_string()),
        false,
    ));
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetCustomColorField {
            field: "bg_base".to_string(),
            value: "bad-hex".to_string(),
        },
        false,
    ));
    let appearance_out = shell.run_headless_frame(&ctx, raw_wide());
    let appearance_texts = collect_texts(&appearance_out.shapes);
    assert!(
        appearance_texts.iter().any(|t| t.contains("Invalid hex")),
        "Appearance section must render ColorHexRow invalid-hex badge via SettingsSectionSpec; got: {appearance_texts:?}"
    );

    // 2. Keybindings: start recording via ShellSettingsMessage::StartRecordingKeybind -> renders "Press keys… (Esc to cancel)"!
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection("keybindings".to_string()),
        false,
    ));
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::StartRecordingKeybind(KeybindDraftKey::Shell("new_tab".to_string())),
        false,
    ));
    assert!(shell.settings().is_recording_keybind());
    let kb_out = shell.run_headless_frame(&ctx, raw_wide());
    let kb_texts = collect_texts(&kb_out.shapes);
    assert!(
        kb_texts
            .iter()
            .any(|t| t.contains("Press keys… (Esc to cancel)")),
        "Keybindings section must render KeybindCaptureRow recording prompt via SettingsSectionSpec; got: {kb_texts:?}"
    );

    // Cancel recording with Escape key event
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(wide_rect),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert!(!shell.settings().is_recording_keybind());

    // 3. Render all global sections ("appearance", "media", "screenshots", "keybindings", "privacy", "plugins", "backup") at both wide & narrow widths!
    for (sec_id, expected_heading) in [
        ("appearance", "Global Shell Theme"),
        ("media", "Expanded Image Scaling"),
        ("screenshots", "Outputs & Destination"),
        ("privacy", "Privacy & HTTP User-Agent Policy"),
        ("keybindings", "Keyboard Shortcuts"),
        ("plugins", "Installed Plugins & URL Routing Priority"),
        ("backup", "Export & Import Settings Bundle"),
    ] {
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection(sec_id.to_string()),
            false,
        ));
        let out_w = shell.run_headless_frame(&ctx, raw_wide());
        let texts_w = collect_texts(&out_w.shapes);
        assert!(
            texts_w.iter().any(|t| t.contains(expected_heading)),
            "Global section '{sec_id}' must render '{expected_heading}' at wide width; got: {texts_w:?}"
        );
        let out_n = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(narrow_rect),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );
        assert!(!out_n.shapes.is_empty());
    }
}

#[test]
fn test_egui_unified_shell_core_settings_status_settings_tab_route_history_and_capabilities() {
    use scry_runtime::{
        HostCapabilities, PluginCore, PluginOutcome, PluginRouteMeta, PluginStateRef, PluginTask,
        PluginUpdateContext, SettingsStatus,
    };

    #[derive(Default)]
    struct BannerTestCore;

    impl PluginCore for BannerTestCore {
        type Route = String;
        type Settings = ();
        type Message = String;
        type TabState = ();

        fn id(&self) -> &'static str {
            "banner_test"
        }

        fn name(&self) -> &'static str {
            "Banner Test"
        }

        fn settings(&self) -> Self::Settings {}

        fn apply_settings(
            &mut self,
            _settings: Self::Settings,
            _tabs: &mut scry_core::PluginTabStore<Self::TabState>,
        ) {
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("banner://{route}")),
                default_title: route.clone(),
                icon: "🔔".to_string(),
                display_type: "Banner".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(scry_core::NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("banner://")?;
            Some((
                scry_core::NavAction::FocusOrOpen {
                    route: slug.to_string(),
                    title: slug.to_string(),
                    focus: true,
                },
                PluginTask::none(),
            ))
        }

        fn update(
            &mut self,
            _ctx: PluginUpdateContext,
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
            msg: Self::Message,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            PluginOutcome::none().with_settings_status(SettingsStatus::Success(msg))
        }
    }

    let sandbox = TestSandbox::new("egui_unified_shell_core_behaviors");
    let profile =
        ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");
    let mut router = ViewRouter::new();
    router.register_core_only(BannerTestCore);
    router.register_plugin(NotesPlugin::new());

    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    // 1. `PluginOutcome::settings_status` updates `SettingsController` status banner in `scry-egui`!
    shell.send_plugin_message::<BannerTestCore>(
        "banner_test",
        "Plugin banner surfaced in egui!".to_string(),
    );
    assert_eq!(
        shell.settings().status().map(SettingsStatus::message),
        Some("Plugin banner surfaced in egui!")
    );

    // 2. `SettingsTab` section navigation guards `route.is_settings()`, updates `sidebar_url_input`,
    //    and records `RouteHistory` (`record_history: true`) so Back/Forward step through sections!
    shell.submit_url("note:hello");
    assert_eq!(shell.active_url_input(), "notes://hello");
    // While on `notes://hello` (not a settings tab), `SelectSection(from_window=false)` must NOT clobber the tab!
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection("privacy".to_string()),
        false,
    ));
    assert_eq!(shell.active_url_input(), "notes://hello");

    shell.open_settings_tab(Some("appearance"));
    assert_eq!(shell.active_url_input(), "scry://settings/appearance");

    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection("privacy".to_string()),
        false,
    ));
    assert_eq!(shell.active_url_input(), "scry://settings/privacy");

    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection("keybindings".to_string()),
        false,
    ));
    assert_eq!(shell.active_url_input(), "scry://settings/keybindings");
    let _ = shell.run_headless_frame(&ctx, raw());

    let wid = shell.workspace().focused_id().expect("focused wid");
    shell.execute_shell_command(Some(wid), ShellCommand::NavigateBack);
    assert_eq!(shell.active_url_input(), "scry://settings/privacy");

    shell.execute_shell_command(Some(wid), ShellCommand::NavigateBack);
    assert_eq!(shell.active_url_input(), "scry://settings/appearance");

    shell.execute_shell_command(Some(wid), ShellCommand::NavigateForward);
    assert_eq!(shell.active_url_input(), "scry://settings/privacy");

    // 3. `HostCapabilities::single_window()` degrades `open_settings` to inline `SettingsTab`
    //    instead of opening `SettingsWindow`, and degrades `NewWindow` without opening a 2nd window!
    shell.close_settings_window();
    shell.set_capabilities(HostCapabilities::single_window());
    shell.submit_url("note:after_cap");
    assert_eq!(shell.active_url_input(), "notes://after_cap");
    shell.open_settings(Some("backup"));
    assert!(!shell.is_settings_window_open());
    assert_eq!(shell.active_url_input(), "scry://settings/backup");
    shell.execute_shell_command(Some(wid), ShellCommand::NewWindow);
    assert_eq!(shell.workspace().len(), 1);
}

#[test]
fn test_egui_multi_site_registry_inspection_default_site_edit_reset_and_custom_site_crud() {
    use scry_plugin_chan::model::api::{ChanDialect, SiteId};
    use scry_plugin_chan::model::settings::SettingsMessage;

    let sandbox = TestSandbox::new("egui_multi_site_registry_crud");
    let profile =
        ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox).with_toolkit_id("egui");
    let router = ViewRouter::new().with_plugin(ChanPlugin::new_plugin());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let wide = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let narrow = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 900.0));

    let frame = |shell: &mut BrowserShell, rect: egui::Rect| {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(rect),
                predicted_dt: 0.016,
                ..Default::default()
            },
        )
    };

    frame(&mut shell, wide);
    shell.open_settings_tab(Some("chan:general"));
    let out_initial = frame(&mut shell, wide);
    assert!(!out_initial.shapes.is_empty());

    // Select 8chan.moe, set as default, add custom site, render at both wide & narrow viewports, then delete custom site
    for msg in [
        SettingsMessage::SelectSite(SiteId::eight_chan_moe()),
        SettingsMessage::SetDefaultSite(SiteId::eight_chan_moe()),
        SettingsMessage::NewSiteIdChanged("egui-lynx".to_string()),
        SettingsMessage::NewSiteNameChanged("Egui Lynx".to_string()),
        SettingsMessage::NewSiteDialectSelected(ChanDialect::LynxChan),
        SettingsMessage::NewSiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::AddCustomSite,
        SettingsMessage::SetDefaultSite(SiteId::parse("egui-lynx").unwrap()),
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, scry_plugin_chan::Message::Settings(msg));
    }

    assert!(!frame(&mut shell, wide).shapes.is_empty());
    assert!(!frame(&mut shell, narrow).shapes.is_empty());

    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        assert_eq!(chan.settings.site_registry.default_site, "egui-lynx");
        assert_eq!(chan.repo.site().api_base, "http://127.0.0.1:9");
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(SettingsMessage::DeleteSelectedCustomSite),
    );
    assert!(!frame(&mut shell, wide).shapes.is_empty());

    let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
    assert!(chan.settings.site_registry.get("egui-lynx").is_none());
    assert_eq!(chan.settings.site_registry.default_site, SiteId::four_chan());
}

#[test]
fn test_egui_keybindings_single_reset_banner_standalone_shared_scope_and_search_headers() {
    let sandbox = TestSandbox::new("egui_keybindings_single_reset_and_scopes");
    let standalone_profile =
        ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox).with_toolkit_id("egui");
    let router = ViewRouter::new().with_plugin(ChanPlugin::new_plugin());
    let mut shell = BrowserShell::new(standalone_profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 4800.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        let mut texts = Vec::new();
        for clipped in shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                texts.push(t.galley.text().to_string());
            } else if let egui::epaint::Shape::Vec(inner) = &clipped.shape {
                for s in inner {
                    if let egui::epaint::Shape::Text(t) = s {
                        texts.push(t.galley.text().to_string());
                    }
                }
            }
        }
        texts
    }

    shell.run_headless_frame(&ctx, raw());
    shell.open_settings_tab(Some("keybindings"));
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::RequestResetAllKeybindings,
        false,
    ));

    let out = shell.run_headless_frame(&ctx, raw());
    let texts = collect_texts(&out.shapes);

    // 1. Standalone `scry-chan` MUST render "Shared Stream & Composer" and Title-Case SectionHeaders!
    assert!(
        texts.iter().any(|t| t == "Shared Stream & Composer"),
        "Standalone scry-chan must render 'Shared Stream & Composer' scope; got: {texts:?}"
    );
    for cat in [
        "Navigation & History",
        "Tabs & Windows",
        "Tree Structure",
        "Search & Appearance",
    ] {
        assert!(
            texts.iter().any(|t| t == cat),
            "Browser Shell must render SectionHeader '{cat}'; got: {texts:?}"
        );
    }

    // 2. RequestResetAllKeybindings must render strictly ONE confirmation prompt/button (never duplicated!)
    let confirm_btn_count = texts
        .iter()
        .filter(|t| t.contains("Confirm Reset All"))
        .count();
    assert_eq!(
        confirm_btn_count, 1,
        "Expected exactly 1 Reset All Keybindings confirmation button in egui, got {confirm_btn_count}: {texts:?}"
    );
}

#[test]
fn test_egui_five_plugin_settings_rolling_cache_rss_breakdown_and_unified_feed() {
    use scry_plugin_reddit::{
        REDDIT_PLUGIN_ID, RedditComment, RedditCommentNode, RedditCommentSort, RedditCommentTree,
        RedditMediaKind, RedditMessage, RedditPlugin, RedditRoute, RedditSubmission,
    };
    use scry_plugin_rss::{
        RSS_PLUGIN_ID, RssEntry, RssFeed, RssMessage, RssPlugin, RssRoute, compute_entry_key,
    };
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::client::conversation::ConversationFetchOutcome;
    use scry_plugin_x::{
        ConversationThreadData, X_PLUGIN_ID, XAuthor, XMessage, XPlugin, XPost,
    };

    let sandbox = TestSandbox::new("egui_five_plugin_settings_rolling_cache_and_feed");
    let profile =
        ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");

    // Seed shared RollingCache across all four content plugins (`chan`, `x`, `reddit`, `rss`)
    let rolling_root = profile.effective_rolling_cache_root(&scry_core::ShellSettings::default());
    for (plugin_id, bytes) in [
        ("chan", 2048usize),
        ("x", 1536usize),
        ("reddit", 1024usize),
        ("rss", 3072usize),
    ] {
        let dir = rolling_root.join(plugin_id);
        std::fs::create_dir_all(&dir).expect("create rolling cache plugin dir");
        std::fs::write(dir.join("cached.bin"), vec![0xABu8; bytes])
            .expect("write rolling cache fixture");
    }

    let reddit_data_dir = profile.plugin_context(REDDIT_PLUGIN_ID).plugin_data_dir;
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(
        XPlugin::new().with_endpoints(XEndpoints::with_loopback_base("http://127.0.0.1:9")),
    );
    router.register_plugin(RedditPlugin::with_base_url(
        "http://127.0.0.1:9",
        reddit_data_dir,
    ));
    router.register_plugin(RssPlugin::new());
    router.register_plugin(NotesPlugin::new());

    let mut shell = BrowserShell::new(profile, router);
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
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            scry_plugin_chan::Message::Settings(msg),
        );
    }

    let ctx = egui::Context::default();
    let wide_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 4200.0));
    let narrow_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 4200.0));
    let raw_wide = || egui::RawInput {
        screen_rect: Some(wide_screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    let raw_narrow = || egui::RawInput {
        screen_rect: Some(narrow_screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        let mut texts = Vec::new();
        for clipped in shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                texts.push(t.galley.text().to_string());
            } else if let egui::epaint::Shape::Vec(inner) = &clipped.shape {
                for s in inner {
                    if let egui::epaint::Shape::Text(t) = s {
                        texts.push(t.galley.text().to_string());
                    }
                }
            }
        }
        texts
    }

    // 1. Verify Global Archive & Retention settings (`privacy`) displays `RSS` alongside `Chan`, `Reddit`, `X`
    shell.open_settings_tab(Some("privacy"));
    let privacy_out = shell.run_headless_frame(&ctx, raw_wide());
    let privacy_texts = collect_texts(&privacy_out.shapes);
    for token in ["Chan:", "Reddit:", "RSS:", "X:"] {
        assert!(
            privacy_texts.iter().any(|t| t.contains(token)),
            "Global Archive & Retention settings must render AppRollingCacheStats containing '{token}'; got: {privacy_texts:?}"
        );
    }

    // 2. Render all RedditPlugin & RssPlugin settings sections at wide & narrow widths
    for section_id in [
        "reddit:reading",
        "reddit:session",
        "reddit:storage",
        "reddit:filters",
        "rss:general",
        "rss:archiving",
    ] {
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection(section_id.to_string()),
            false,
        ));
        let out_w = shell.run_headless_frame(&ctx, raw_wide());
        assert!(
            !out_w.shapes.is_empty(),
            "section '{section_id}' must render at wide viewport"
        );
        let out_n = shell.run_headless_frame(&ctx, raw_narrow());
        assert!(
            !out_n.shapes.is_empty(),
            "section '{section_id}' must render at narrow viewport"
        );
    }

    // 3. Five-plugin UnifiedFeed container (`chan` + `x` + `reddit` + `rss` + `notes`)
    let wid = shell.workspace().focused_id().expect("wid");
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    // 3a. Chan child
    shell.submit_url("/g/thread/55100");
    let chan_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("chan_tid");
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            chan_tid,
            "g",
            55_100,
            false,
            Ok(Thread::new(vec![Post {
                no: 55_100,
                time: 1_720_000_100,
                name: "Anonymous".to_string(),
                sub: Some("Chan Feed Item".to_string()),
                com: Some("Chan item in 5-plugin egui UnifiedFeed".to_string()),
                ..Default::default()
            }])),
        ),
    );

    // 3b. X child
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    shell.submit_url("https://x.com/rustlang/status/55200");
    let x_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("x_tid");
    shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tid,
            status_id: 55_200,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: ConversationThreadData {
                    focal_status_id: 55_200,
                    ancestors: Vec::new(),
                    focal_post: Some(XPost {
                        status_id: 55_200,
                        author: XAuthor {
                            rest_id: "55200".to_string(),
                            name: "Rust".to_string(),
                            handle: "rustlang".to_string(),
                            avatar_url: None,
                            bio: String::new(),
                            verified: false,
                            protected: false,
                        },
                        text: "X item in 5-plugin egui UnifiedFeed".to_string(),
                        is_note_tweet: false,
                        created_at_unix: 1_720_000_200,
                        created_at_display: "1m".to_string(),
                        in_reply_to_status_id: None,
                        in_reply_to_handle: None,
                        in_reply_to_user_id: None,
                        reposted_by: None,
                        media: Vec::new(),
                        quoted_post: None,
                        poll: None,
                        community_note: None,
                        reply_count: 0,
                        repost_count: 0,
                        like_count: 0,
                        bookmark_count: 0,
                        view_count: None,
                        liked: false,
                        reposted: false,
                        bookmarked: false,
                        possibly_sensitive: false,
                        is_tombstone: false,
                        deleted: false,
                    }),
                    replies: Vec::new(),
                    reply_cursors: Vec::new(),
                    bottom_cursor: None,
                },
                auth_recovery: None,
            })),
        },
    );

    // 3c. Reddit child
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    shell.submit_url("https://www.reddit.com/r/rust/comments/ef55/feed/");
    let reddit_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("reddit_tid");
    shell.send_plugin_message::<RedditPlugin>(
        REDDIT_PLUGIN_ID,
        RedditMessage::ThreadFetched {
            tab_id: reddit_tid,
            route: RedditRoute::Thread {
                subreddit: "rust".to_string(),
                submission_id: "ef55".to_string(),
                slug: Some("feed".to_string()),
                comment_id: None,
                sort: Some(RedditCommentSort::Best),
            },
            result: Ok(Box::new(RedditCommentTree {
                submission: RedditSubmission {
                    id: "ef55".to_string(),
                    fullname: "t3_ef55".to_string(),
                    subreddit: "rust".to_string(),
                    author: "ferris".to_string(),
                    title: "Reddit item in 5-plugin egui UnifiedFeed".to_string(),
                    selftext: "Reddit body".to_string(),
                    permalink: "/r/rust/comments/ef55/feed/".to_string(),
                    url: "https://www.reddit.com/r/rust/comments/ef55/feed/".to_string(),
                    domain: "self.rust".to_string(),
                    score: 10,
                    num_comments: 1,
                    created_utc: 1_720_000_300,
                    flair_text: None,
                    over_18: false,
                    spoiler: false,
                    stickied: false,
                    locked: false,
                    archived: false,
                    media: RedditMediaKind::SelfText,
                    crosspost: None,
                },
                roots: vec![RedditCommentNode::Comment {
                    comment: RedditComment {
                        id: "ef55_c1".to_string(),
                        fullname: "t1_ef55_c1".to_string(),
                        parent_id: "t3_ef55".to_string(),
                        author: "alice".to_string(),
                        body: "Reddit reply".to_string(),
                        score: 3,
                        created_utc: 1_720_000_310,
                        depth: 0,
                        is_submitter: false,
                        stickied: false,
                        distinguished: None,
                        author_flair: None,
                        permalink: "/r/rust/comments/ef55/feed/ef55_c1/".to_string(),
                        inline_media: Vec::new(),
                    },
                    replies: Vec::new(),
                }],
            })),
        },
    );

    // 3d. RSS child
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    let rss_url = "https://feeds.example.test/egui-unified.xml";
    shell.submit_url(&format!("rss:{rss_url}"));
    let rss_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("rss_tid");
    shell.send_plugin_message::<RssPlugin>(
        RSS_PLUGIN_ID,
        RssMessage::FeedFetched {
            tab_id: rss_tid,
            route: RssRoute::Feed {
                url: rss_url.to_string(),
            },
            result: Box::new(Ok((
                RssFeed {
                    url: rss_url.to_string(),
                    title: "Unified RSS".to_string(),
                    site_url: None,
                    description: None,
                    icon_url: None,
                    last_fetched_ts: Some(1_720_000_400),
                    is_archived: false,
                    is_full_media: false,
                    etag: None,
                    last_modified: None,
                },
                vec![RssEntry {
                    key: compute_entry_key(rss_url, "u1"),
                    feed_url: rss_url.to_string(),
                    entry_id: "u1".to_string(),
                    title: "RSS item in 5-plugin egui UnifiedFeed".to_string(),
                    author: Some("RSS Author".to_string()),
                    link: None,
                    published_ts: Some(1_720_000_400),
                    summary: "RSS summary".to_string(),
                    content_text: "RSS body".to_string(),
                    media_url: None,
                    is_read: false,
                }],
            ))),
        },
    );

    // 3e. Notes child
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    shell.submit_url("note:welcome");

    // Focus container -> auto-resolves to UnifiedFeed across all 5 plugins!
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    let feed_out = shell.run_headless_frame(&ctx, raw_wide());
    let feed_texts = collect_texts(&feed_out.shapes);
    assert!(
        feed_texts
            .iter()
            .any(|t| t.contains("Reddit item in 5-plugin egui UnifiedFeed")),
        "5-plugin egui UnifiedFeed must render Reddit FeedItem"
    );
    assert!(
        feed_texts
            .iter()
            .any(|t| t.contains("RSS item in 5-plugin egui UnifiedFeed")),
        "5-plugin egui UnifiedFeed must render RSS FeedItem"
    );

    // Keyboard navigation (`j`, `G`, `g`) works smoothly on 5-plugin UnifiedFeed
    let press_key = |shell: &mut BrowserShell, key: egui::Key, shift: bool| {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(wide_screen),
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
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));
    press_key(&mut shell, egui::Key::J, false);
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(1));
    press_key(&mut shell, egui::Key::G, true);
    let bottom_idx = shell.unified_feed_focused_idx(container_id).unwrap_or(0);
    assert!(bottom_idx >= 4, "expected >= 5 feed items, got bottom_idx={bottom_idx}");
    press_key(&mut shell, egui::Key::G, false);
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));
}

mod egui_navigation_and_dockables {
use scry_core::{ShellCommand, TestSandbox};
use scry_egui::{BrowserShell, DockablePanelId, DockablePanelUiAction, ShellProfile, ViewRouter};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};
use scry_plugin_notes::{NOTES_PLUGIN_ID, NotesMessage, NotesPlugin, QUICK_NOTE_PANEL_KEY};

#[test]
fn test_multi_plugin_egui_shell_notes_cross_link_to_chan_dockable_pin_detach_and_containers() {
    let sandbox = TestSandbox::new("egui_multi_plugin_tracer_bullet");
    let profile = ShellProfile::sandboxed("scry-egui-e2e", "scry", false, &sandbox);
    let router = ViewRouter::new()
        .with_plugin(ChanPlugin::new_plugin())
        .with_plugin(NotesPlugin::new());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();

    // 1. Multi-plugin shell boots onto Blank tab; open `notes://welcome`
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    shell.submit_url("notes://welcome");
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    assert_eq!(shell.active_url_input(), "notes://welcome");
    let welcome_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("welcome tab");

    // 2. Click cross-plugin link `/g/ Technology Board` -> routes to `ChanPlugin` child tab!
    shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::OpenCrossLink("https://boards.4chan.org/g/".to_string()),
    );
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    let g_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("/g/ tab");
    assert_ne!(g_tid, welcome_tid);
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.get_node(g_tid))
            .and_then(|n| n.parent_id),
        Some(welcome_tid),
        "cross-plugin link from NotesEguiView must open /g/ as child tab under welcome note"
    );
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.get_node(g_tid))
            .and_then(|n| n.kind.as_view())
            .map(|r| r.plugin_id.as_str()),
        Some(CHAN_PLUGIN_ID)
    );

    // 3. Switch back to `notes://welcome`, open `"quick_note"` DockablePanel, pin to `welcome_tid`,
    //    and detach to `AuxiliaryWindow` (`show_viewport_immediate`), persisting `DockablePanelPrefs`!
    shell.execute_shell_command(None, ShellCommand::SelectPrevTab);
    assert_eq!(shell.active_url_input(), "notes://welcome");
    shell.send_plugin_message::<NotesPlugin>(NOTES_PLUGIN_ID, NotesMessage::ToggleScratchpad);
    assert!(shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));
    shell.run_headless_frame(&ctx, egui::RawInput::default());

    let panel_id = DockablePanelId::new(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY);
    let wid = shell.workspace().focused_id().expect("wid");
    shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::ScratchpadChanged("Cross-plugin scratchpad entry".to_string()),
    );

    // Pin `"quick_note"` to `welcome_tid`
    shell.handle_dockable_panel_ui_action(Some(wid), &panel_id, DockablePanelUiAction::TogglePin);
    assert_eq!(
        shell
            .plugin_header_context(NOTES_PLUGIN_ID)
            .panel_pinned_tab(QUICK_NOTE_PANEL_KEY),
        Some(welcome_tid)
    );

    // Detach into `AuxiliaryWindow` (`show_viewport_immediate`) + `AlwaysOnTop`, verifying `shell.json` prefs
    shell.handle_dockable_panel_ui_action(
        Some(wid),
        &panel_id,
        DockablePanelUiAction::ToggleDetach,
    );
    shell.handle_dockable_panel_ui_action(
        Some(wid),
        &panel_id,
        DockablePanelUiAction::ToggleAlwaysOnTop,
    );
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    assert!(
        shell
            .plugin_header_context(NOTES_PLUGIN_ID)
            .is_panel_detached(QUICK_NOTE_PANEL_KEY)
    );
    let saved_prefs = shell
        .settings()
        .dockable_panels
        .get(&panel_id.prefs_key())
        .expect("persisted DockablePanelPrefs");
    assert!(saved_prefs.detached);
    assert!(saved_prefs.always_on_top);

    // Exercise Container tab (`FolderOverview` + `UnifiedFeed`) spanning Notes + Chan children!
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let cont_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container tid");
    shell.submit_url("notes://roadmap");
    shell.run_headless_frame(&ctx, egui::RawInput::default());

    let select_cont = shell
        .router_mut()
        .encode_route::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            &scry_plugin_notes::NotesRoute {
                slug: "roadmap".to_string(),
            },
        );
    assert!(select_cont.is_some());

    // Select container tab and render both UnifiedFeed and FolderOverview modes
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(cont_tid)
    );
    shell.run_headless_frame(&ctx, egui::RawInput::default());

    // Also render standalone `SettingsWindow` (`Ctrl+,` / `OpenSettings`) & `scry://settings`!
    shell.open_settings(Some("notes:general"));
    assert!(shell.settings().is_window_open());
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    shell.open_settings_tab(Some("appearance"));
    shell.run_headless_frame(&ctx, egui::RawInput::default());
}

#[test]
fn test_middle_click_autoscroll_on_notes_and_folder_overview_cancels_on_any_key_press() {
    use scry_plugin_notes::NotesEguiView;

    let sandbox = TestSandbox::new("egui_autoscroll_notes_folder_any_key");
    let profile = ShellProfile::sandboxed("scry-egui-autoscroll", "scry", false, &sandbox);
    let router = ViewRouter::new()
        .with_plugin(ChanPlugin::new_plugin())
        .with_plugin(NotesPlugin::new());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 500.0));

    let base_raw = |time: f64| egui::RawInput {
        screen_rect: Some(screen),
        time: Some(time),
        predicted_dt: 0.05,
        ..Default::default()
    };

    shell.run_headless_frame(&ctx, base_raw(0.0));
    shell.submit_url("notes://welcome");
    shell.run_headless_frame(&ctx, base_raw(0.05));
    let welcome_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("welcome tab");

    // Append 30 paragraphs so NotesEguiView scrollable overflows viewport height
    for idx in 0..30 {
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::DraftChanged(
                welcome_tid,
                format!("Scrollable note paragraph #{idx} with tall enough text."),
            ),
        );
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::AppendParagraph(welcome_tid),
        );
    }
    shell.run_headless_frame(&ctx, base_raw(0.10));

    // Middle-click inside NotesEguiView content pane -> activates MiddleClickAutoScroll
    let anchor = egui::pos2(700.0, 220.0);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.15),
            predicted_dt: 0.05,
            events: vec![
                egui::Event::PointerMoved(anchor),
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    assert!(
        shell
            .router()
            .plugin_view::<NotesEguiView>(NOTES_PLUGIN_ID)
            .and_then(|v| v.autoscroll_origin(welcome_tid))
            .is_some(),
        "Middle-click in NotesEguiView must activate MiddleClickAutoScroll"
    );

    // Deflect pointer downward -> velocity auto-scroll advances vertical scroll offset
    let deflected = egui::pos2(700.0, 380.0);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.25),
            predicted_dt: 0.10,
            events: vec![
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerMoved(deflected),
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, base_raw(0.35));
    let notes_scroll_y = shell
        .router()
        .plugin_view::<NotesEguiView>(NOTES_PLUGIN_ID)
        .and_then(|v| v.scroll_y(welcome_tid))
        .unwrap_or(0.0);
    assert!(
        notes_scroll_y > 10.0,
        "NotesEguiView MiddleClickAutoScroll must advance scroll_y (got {notes_scroll_y})"
    );

    // Press a non-Escape key (`Key::M`) -> keeps `welcome_tid` open and cancels MiddleClickAutoScroll immediately!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.40),
            predicted_dt: 0.05,
            events: vec![egui::Event::Key {
                key: egui::Key::M,
                physical_key: Some(egui::Key::M),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(welcome_tid)
    );
    assert!(
        shell
            .router()
            .plugin_view::<NotesEguiView>(NOTES_PLUGIN_ID)
            .and_then(|v| v.autoscroll_origin(welcome_tid))
            .is_none(),
        "Pressing ANY key (not only Escape) must cancel NotesEguiView MiddleClickAutoScroll"
    );

    // Now test FolderOverview MiddleClickAutoScroll + non-Escape key cancellation!
    let wid = shell.workspace().focused_id().expect("wid");
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let cont_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container tid");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    // Add 25 Blank child tabs under `cont_tid` so Auto resolves to `FolderOverview` and overflows vertically
    for _ in 0..25 {
        let fx = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddBlankTab {
                parent_id: Some(cont_tid),
                force_private: false,
                select: false,
            },
        );
        shell.commit(fx);
    }
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(cont_tid)
    );
    shell.run_headless_frame(&ctx, base_raw(0.45));

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.50),
            predicted_dt: 0.05,
            events: vec![
                egui::Event::PointerMoved(anchor),
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    assert!(
        shell.folder_overview_autoscroll_origin(cont_tid).is_some(),
        "Middle-click in FolderOverview must activate MiddleClickAutoScroll"
    );

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.60),
            predicted_dt: 0.10,
            events: vec![
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerMoved(deflected),
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, base_raw(0.70));
    let folder_scroll_y = shell.folder_overview_scroll_y(cont_tid).unwrap_or(0.0);
    assert!(
        folder_scroll_y > 10.0,
        "FolderOverview MiddleClickAutoScroll must advance scroll_y (got {folder_scroll_y})"
    );

    // Press non-Escape key (`Key::Space`) -> cancels FolderOverview MiddleClickAutoScroll!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.75),
            predicted_dt: 0.05,
            events: vec![egui::Event::Key {
                key: egui::Key::Space,
                physical_key: Some(egui::Key::Space),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert!(
        shell.folder_overview_autoscroll_origin(cont_tid).is_none(),
        "Pressing ANY key must cancel FolderOverview MiddleClickAutoScroll"
    );
}

#[test]
fn test_egui_sidebar_scrolls_to_reveal_offscreen_selected_tab_even_when_virtualized() {
    let sandbox = TestSandbox::new("egui_sidebar_offscreen_tab_scroll");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let mut shell = BrowserShell::new(profile, ViewRouter::new());
    let ctx = egui::Context::default();
    let wid = shell.workspace().focused_id().expect("wid");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 560.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };

    // Open 85 tabs (> 64 row virtualization threshold) so bottom tabs are far off-screen
    for _ in 0..84 {
        shell.execute_shell_command(Some(wid), ShellCommand::NewTab);
    }
    let visible_ids: Vec<scry_core::TabId> = shell
        .focused_tree()
        .expect("tree")
        .flatten_visible()
        .iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(visible_ids.len(), 85);
    let first_tid = visible_ids[0];
    let last_tid = *visible_ids.last().expect("last tid");

    // Select `first_tid` and run frames -> `first_tid` is visible at top of sidebar
    let fx_sel = shell
        .workspace_mut()
        .modify_tab(wid, scry_core::TabModifyOp::Select(first_tid));
    shell.commit(fx_sel);
    shell.run_headless_frame(&ctx, raw());
    shell.run_headless_frame(&ctx, raw());
    let first_rect =
        scry_egui::sidebar_tab_row_rect(&ctx, wid, first_tid).expect("first_tid row rect");
    assert!(
        first_rect.min.y >= 60.0 && first_rect.max.y <= 560.0,
        "first_tid must be visible inside sidebar viewport, got {first_rect:?}"
    );
    assert!(
        scry_egui::sidebar_tab_row_rect(&ctx, wid, last_tid).is_none(),
        "Virtualized off-screen last_tid (index 84) must not be mounted while viewing top of sidebar"
    );

    // Switch to off-screen `last_tid` via `SelectPrevTab` -> sidebar scrolls immediately on Frame 1!
    shell.execute_shell_command(Some(wid), ShellCommand::SelectPrevTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(last_tid)
    );
    shell.run_headless_frame(&ctx, raw());
    let last_rect = scry_egui::sidebar_tab_row_rect(&ctx, wid, last_tid)
        .expect("Switching to off-screen virtualized last_tid must scroll sidebar and mount row");
    assert!(
        last_rect.min.y >= 60.0 && last_rect.max.y <= 560.0,
        "Newly selected last_tid must be scrolled into visible sidebar viewport, got {last_rect:?}"
    );

    // Switch back to `first_tid` via `SelectNextTab` -> sidebar scrolls back to top!
    shell.execute_shell_command(Some(wid), ShellCommand::SelectNextTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(first_tid)
    );
    shell.run_headless_frame(&ctx, raw());
    let first_rect_again = scry_egui::sidebar_tab_row_rect(&ctx, wid, first_tid)
        .expect("Switching back to first_tid must scroll sidebar back to top");
    assert!(
        first_rect_again.min.y >= 60.0 && first_rect_again.max.y <= 300.0,
        "first_tid must be scrolled back near top of sidebar viewport, got {first_rect_again:?}"
    );
}

#[test]
fn test_egui_floating_tab_toast_causes_zero_layout_shift() {
    let sandbox = TestSandbox::new("egui_floating_tab_toast_zero_shift");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");
    let router = ViewRouter::new().with_plugin(NotesPlugin::new());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    shell.submit_url("note:toast-zero-shift");
    let wid = shell.workspace().focused_id().expect("focused window");
    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab");

    let _ = shell.run_headless_frame(&ctx, raw());
    let _ = shell.run_headless_frame(&ctx, raw());
    let before_row = scry_egui::sidebar_tab_row_rect(&ctx, wid, tid).expect("sidebar row before");
    let before_central = ctx.content_rect();

    // Activate a floating TabToast on the active tab.
    shell.shell_core_mut().push_tab_toast(
        tid,
        scry_core::TabToast::success("Copied URL: https://example.com/very/long/path"),
        Some(std::time::Duration::from_secs(4)),
    );
    let out_with_toast = shell.run_headless_frame(&ctx, raw());
    let after_row = scry_egui::sidebar_tab_row_rect(&ctx, wid, tid).expect("sidebar row after");
    let after_central = ctx.content_rect();

    assert_eq!(
        before_row, after_row,
        "Floating TabToast must not shift sidebar row geometry"
    );
    assert_eq!(
        before_central, after_central,
        "Floating TabToast must not shrink or shift the central viewport rect"
    );
    assert!(
        !out_with_toast.shapes.is_empty(),
        "Frame with active floating TabToast must paint cleanly"
    );
}

#[test]
fn test_egui_open_background_existing_tab_triggers_sidebar_tab_blink() {
    let sandbox = TestSandbox::new("egui_bg_existing_tab_blink");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");
    let router = ViewRouter::new().with_plugin(NotesPlugin::new());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    // Open two notes tabs; stay focused on the first while the second is open in the background.
    shell.submit_url("note:alpha");
    let alpha_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("alpha tab");
    shell.dispatch_shell(scry_runtime::ShellAction::CrossUrl(
        scry_runtime::CrossUrlRequest {
            source_tab: Some(alpha_tid),
            url: "notes://beta".to_string(),
            mode: scry_runtime::CrossUrlMode::OpenChildBackground,
        },
    ));
    let beta_tid = shell
        .focused_tree()
        .expect("tree")
        .nodes
        .keys()
        .copied()
        .find(|&id| id != alpha_tid)
        .expect("beta tab created");
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(alpha_tid),
        "Background open must keep alpha_tid focused"
    );
    assert!(
        shell.tab_blink().is_none(),
        "Initial background open must not blink"
    );

    // Warm up egui font atlas before starting the time-sensitive blink phase.
    let _ = shell.run_headless_frame(&ctx, raw());

    // Opening the already-open background tab again must blink `beta_tid` without stealing focus.
    shell.dispatch_shell(scry_runtime::ShellAction::CrossUrl(
        scry_runtime::CrossUrlRequest {
            source_tab: Some(alpha_tid),
            url: "notes://beta".to_string(),
            mode: scry_runtime::CrossUrlMode::OpenBackground,
        },
    ));
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(alpha_tid),
        "Re-opening existing background tab must keep alpha_tid focused"
    );
    assert_eq!(
        shell.tab_blink().map(|b| b.tab_id),
        Some(beta_tid),
        "Re-opening existing background tab must trigger TabBlinkState on beta_tid"
    );
    assert!(
        shell.tab_blink().is_some_and(|b| b.is_lit_for(beta_tid)),
        "TabBlinkState must be lit immediately on first phase"
    );

    // Headless sidebar frame paints cleanly with the blink active and schedules repaint.
    let out = shell.run_headless_frame(&ctx, raw());
    assert!(!out.shapes.is_empty());
}

#[test]
fn test_egui_sidebar_multi_tab_selection_pill_and_promote_children_headless() {
    let sandbox = TestSandbox::new("egui_tab_selection_headless");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");
    let router = ViewRouter::new().with_plugin(NotesPlugin::new());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 840.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };

    let wid = shell.workspace().focused_id().expect("focused window");
    let t1 = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("initial tab");
    let _ = shell.dispatch_shell(scry_runtime::ShellAction::ModifyTab {
        window_id: wid,
        op: scry_core::TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: false,
            select: false,
        },
    });
    let t2 = shell
        .focused_tree()
        .expect("tree")
        .root_tabs
        .last()
        .copied()
        .expect("t2");
    let _ = shell.dispatch_shell(scry_runtime::ShellAction::ModifyTab {
        window_id: wid,
        op: scry_core::TabModifyOp::AddBlankTab {
            parent_id: Some(t2),
            force_private: false,
            select: false,
        },
    });
    let t2c = shell
        .focused_tree()
        .expect("tree")
        .nodes[&t2]
        .children[0];

    // Toggle t2 into selection alongside active t1 -> {t1, t2}
    let _ = shell.dispatch_shell(scry_runtime::ShellAction::ModifyTab {
        window_id: wid,
        op: scry_core::TabModifyOp::ToggleTabSelection(t2),
    });
    assert_eq!(shell.focused_tree().expect("tree").selected_tab_count(), 2);

    // Headless frame renders multi-selection tint + "2 selected" pill cleanly.
    let out = shell.run_headless_frame(&ctx, raw());
    assert!(!out.shapes.is_empty());

    // Promote All Children on {t1, t2} promotes t2c to root after t2.
    let _ = shell.dispatch_shell(scry_runtime::ShellAction::ModifyTab {
        window_id: wid,
        op: scry_core::TabModifyOp::Arrange(scry_core::TreeArrange::PromoteChildren(t2)),
    });
    let tree = shell.focused_tree().expect("tree");
    assert!(tree.nodes[&t2].children.is_empty());
    assert_eq!(tree.root_tabs, vec![t1, t2, t2c]);
}

#[test]
fn test_egui_privacy_network_proxy_controls_validation_and_standalone_visibility() {
    use scry_core::{ShellTabKind, TabTree};
    use scry_egui::PluginRoute;
    use scry_runtime::{SettingsEvent, ShellSettingsMessage};

    let sandbox = TestSandbox::new("egui_network_proxy_ui");
    let profile =
        ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());

    let mut init_tree: TabTree<PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let mut shell = BrowserShell::new_with_tree(profile, router, init_tree);

    shell.open_settings(Some("privacy"));
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetGlobalProxyMode(scry_core::ProxyMode::Manual),
        true,
    ));
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetGlobalProxyUrl("ftp://invalid:21".to_string()),
        true,
    ));
    assert!(shell.settings().global_proxy_error().is_some());
    assert_eq!(
        shell.settings().shell_settings().network_proxy.global,
        scry_core::ProxyPolicy::system()
    );

    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SetGlobalProxyUrl("socks5h://127.0.0.1:9050".to_string()),
        true,
    ));
    assert!(shell.settings().global_proxy_error().is_none());
    assert_eq!(
        shell.settings().shell_settings().network_proxy.global,
        scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "")
    );

    let ctx = egui::Context::default();
    let out = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 820.0),
            )),
            predicted_dt: 0.038,
            ..Default::default()
        },
    );
    assert!(!out.shapes.is_empty());

    // Standalone profile omits per-plugin proxy override rows.
    let standalone_sandbox = TestSandbox::new("egui_network_proxy_standalone");
    let standalone_profile = ShellProfile::sandboxed(
        "scry-chan",
        "scry-chan",
        true,
        &standalone_sandbox,
    )
    .with_toolkit_id("egui");
    let mut standalone_router = ViewRouter::new();
    standalone_router.register_plugin(ChanPlugin::new_plugin());
    let mut standalone_tree: TabTree<PluginRoute> = TabTree::new();
    standalone_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let standalone_shell =
        BrowserShell::new_with_tree(standalone_profile, standalone_router, standalone_tree);
    let standalone_spec = standalone_shell
        .settings()
        .global_section_spec("privacy", standalone_shell.router().runtime());
    assert!(
        !standalone_spec.iter_controls().any(|c| matches!(
            c,
            scry_runtime::SettingsControlSpec::SegmentedChoices { label: Some(l), .. }
                if l.ends_with("Proxy Override")
        )),
        "standalone egui build must omit per-plugin proxy override rows"
    );
}

}
