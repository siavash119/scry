#![cfg(feature = "egui")]

use std::io::Cursor;

#[cfg(feature = "egui-wgpu")]
use scry_core::{MediaKey, ShellCommand};
use scry_core::{ShellTabKind, TabTree, TestSandbox, ThemePreset};
use scry_egui::{BrowserShell, PluginRoute, ShellProfile, ViewRouter};
use scry_runtime::ClipboardPayload;
#[cfg(feature = "egui-wgpu")]
use scry_runtime::{SettingsEvent, ShellSettingsMessage};
use image::{ImageFormat, Rgba, RgbaImage};
#[cfg(feature = "egui-wgpu")]
use scry_plugin_chan::core::PostStreamMessage;
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::model::archive_store::ArchiveStore;
use scry_plugin_chan::model::session::ThreadViewMode;
use scry_plugin_chan::model::settings::PostCardWidthMode;
use scry_plugin_chan::model::settings::SettingsMessage;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin, Message};

#[allow(dead_code)]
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

#[allow(dead_code)]
fn send_key_and_drain(
    shell: &mut BrowserShell,
    ctx: &egui::Context,
    screen: egui::Rect,
    key: egui::Key,
    modifiers: egui::Modifiers,
    _text: Option<&str>,
) {
    let events = vec![egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }];
    shell.run_headless_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events,
            ..Default::default()
        },
    );
    let _ = shell.wait_for_pending_screenshots(std::time::Duration::from_secs(10));
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );
    }
}

#[cfg(feature = "egui-wgpu")]
static WGPU_OFFSCREEN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(not(feature = "egui-wgpu"))]
#[test]
fn test_egui_screenshot_without_wgpu_feature_returns_capability_diagnostic_without_panic() {
    assert!(
        !scry_egui::is_offscreen_wgpu_available(),
        "is_offscreen_wgpu_available() must be false when built without `egui-wgpu`"
    );

    let (sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_no_wgpu_screenshot_diagnostic");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let shots_dir = sandbox.join("no_wgpu_shots");
    std::fs::create_dir_all(&shots_dir).expect("create no_wgpu_shots");
    for msg in [
        scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
            shots_dir.to_string_lossy().to_string(),
        ),
        scry_runtime::ShellSettingsMessage::SaveScreenshotsDir,
    ] {
        shell.apply_settings_event(scry_runtime::SettingsEvent::ui(msg, false));
    }

    shell.submit_url("/g/thread/705100");
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active thread tab");
    let thread = Thread::new(vec![Post {
        no: 705_100,
        resto: 0,
        time: 1_710_705_100,
        name: "Anonymous".to_string(),
        sub: Some("Glow Only Build".to_string()),
        com: Some("Screenshot without wgpu must fail gracefully".to_string()),
        ..Default::default()
    }]);
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(&repo, false, tab_id, "g", 705_100, false, Ok(thread.clone())),
    );

    // 1. Direct job rendering returns `NO_WGPU_SCREENSHOT_ERROR` rather than panicking
    let job = scry_plugin_chan::core::screenshot::ChanScreenshotJob {
        tab_id,
        tab_kind: scry_plugin_chan::model::tab::TabKind::View(
            scry_plugin_chan::model::tab::ChanRoute::Thread {
                board_code: "g".to_string(),
                thread_no: 705_100,
                title: "Glow Only Build".to_string(),
                site: "4chan".to_string(),
            },
        ),
        plan: scry_plugin_chan::model::session::ScreenshotPlan {
            single_thread: Some(("g".to_string(), 705_100)),
            post_nos: vec![705_100],
            view_mode: ThreadViewMode::All,
            filename: "no_wgpu.png".to_string(),
        },
        session: scry_plugin_chan::model::session::TabSession::with_thread(thread.clone()),
        compiled_filters: Vec::new(),
        repo: repo.clone(),
        is_private: false,
        render_width: 800.0,
        render_height: 600.0,
        font_scale: 1.0,
        op_comment_max_height: 0.0,
        post_card_width_mode: PostCardWidthMode::Expand,
        post_card_max_width: 800.0,
        gallery_layout_mode: scry_plugin_chan::model::settings::GalleryLayoutMode::Tight,
        show_flag_names: false,
        crop_to_content_width: false,
        effective_theme: ThemePreset::Dark.colors(),
        save_dest: None,
        copy_to_clipboard: false,
    };
    let direct_err = scry_plugin_chan::egui_view::screenshot::render_chan_screenshot_job(&job)
        .expect_err("render_chan_screenshot_job without egui-wgpu must return Err");
    assert_eq!(direct_err, scry_egui::NO_WGPU_SCREENSHOT_ERROR);

    // 2. GUI screenshot command drains cleanly and reports the capability diagnostic
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(scry_plugin_chan::model::command::ChanCommand::ScreenshotSelectedPosts),
    );
    assert!(shell.wait_for_pending_screenshots(std::time::Duration::from_secs(5)));
    let status = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .and_then(|s| s.screenshot_status())
        .unwrap_or("");
    assert!(
        status.contains("wgpu"),
        "Tab screenshot status must surface clear wgpu capability diagnostic, got {status:?}"
    );
    let mut saved_pngs = Vec::new();
    find_png_files(&shots_dir, &mut saved_pngs);
    assert!(saved_pngs.is_empty());
    assert!(shell.sandbox_clipboard().is_none());

    // 3. CLI screenshot returns Err(1) cleanly without panicking
    let egui_profile =
        ShellProfile::sandboxed("scry-chan", "scry-chan", true, &sandbox).with_toolkit_id("egui");
    let chan_ctx = egui_profile.load_resolved_plugin_context(CHAN_PLUGIN_ID);
    let store = ArchiveStore::new(chan_ctx.default_data_subdir("storage"));
    store
        .save_thread("g", 705_100, &thread)
        .expect("save cli thread");
    let out_png = sandbox.join("cli_no_wgpu.png");
    let cli_res = scry_plugin_chan::execute_plugin_cli(
        &egui_profile,
        "screenshot",
        &[
            "/g/705100".to_string(),
            "-o".to_string(),
            out_png.to_string_lossy().to_string(),
        ],
    );
    assert_eq!(cli_res, Err(1));
    assert!(!out_png.exists());
}

#[cfg(feature = "egui-wgpu")]
#[test]
fn test_async_screenshot_shows_immediate_in_progress_status_then_drains_png_and_clipboard() {
    let _wgpu_guard = WGPU_OFFSCREEN_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !scry_egui::is_offscreen_wgpu_available() {
        return;
    }

    let (sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_async_screenshot_immediate_status_and_drain");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let shots_dir = sandbox.join("async_shots");
    std::fs::create_dir_all(&shots_dir).expect("create async_shots");

    for msg in [
        scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
            shots_dir.to_string_lossy().to_string(),
        ),
        scry_runtime::ShellSettingsMessage::SaveScreenshotsDir,
    ] {
        shell.apply_settings_event(scry_runtime::SettingsEvent::ui(msg, false));
    }

    shell.submit_url("/g/thread/710100");
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active thread tab");

    let thread = Thread::new(vec![
        Post {
            no: 710_100,
            resto: 0,
            time: 1_710_710_100,
            name: "Anonymous".to_string(),
            sub: Some("Async Offscreen Egui".to_string()),
            com: Some("Immediate status before off-thread wgpu completes".to_string()),
            ..Default::default()
        },
        Post {
            no: 710_101,
            resto: 710_100,
            time: 1_710_710_110,
            name: "Anonymous".to_string(),
            com: Some("Second post in thread".to_string()),
            ..Default::default()
        },
    ]);
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(&repo, false, tab_id, "g", 710_100, false, Ok(thread)),
    );

    // Trigger PostScreenshot (`Shift+S` / ScreenshotSelectedPosts) without draining background completion yet!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(scry_plugin_chan::model::command::ChanCommand::ScreenshotSelectedPosts),
    );

    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.screenshot_status()),
        Some("Capturing screenshot..."),
        "Triggering screenshot in scry-egui must immediately set in-progress status before worker finishes"
    );
    assert!(
        shell.sandbox_clipboard().is_none(),
        "Clipboard must remain empty before background screenshot completion is drained"
    );

    // Navigate the tab to Catalog while the screenshot is still in flight on the background worker!
    shell.submit_url("/g/catalog");

    assert!(
        shell.wait_for_pending_screenshots(std::time::Duration::from_secs(10)),
        "In-flight background screenshot must finish within timeout"
    );
    assert_eq!(shell.pending_screenshot_count(), 0);

    let mut saved_pngs = Vec::new();
    find_png_files(&shots_dir, &mut saved_pngs);
    assert_eq!(
        saved_pngs.len(),
        1,
        "Point-in-time ChanScreenshotJob must complete cleanly even after tab navigated away"
    );
    let shot = image::open(&saved_pngs[0])
        .expect("open saved async PNG")
        .into_rgba8();
    assert!(
        shot.width() >= 200 && shot.height() >= 40,
        "unexpected screenshot dimensions: {:?}",
        shot.dimensions()
    );

    match shell.sandbox_clipboard() {
        Some(ClipboardPayload::RgbaImage {
            width,
            height,
            rgba,
        }) => {
            assert_eq!((*width, *height), shot.dimensions());
            assert_eq!(rgba.len(), (*width as usize) * (*height as usize) * 4);
        }
        other => panic!("expected RgbaImage in sandbox_clipboard after drain, got {other:?}"),
    }
}

#[cfg(feature = "egui")]
#[test]
fn test_egui_out_of_order_overlapping_screenshots_preserve_newer_clipboard_and_both_files() {
    use std::sync::{Arc, Condvar, Mutex};

    struct ReorderingEguiChanView {
        inner: scry_plugin_chan::egui_view::ChanEguiView,
        fast_finished: Arc<(Mutex<bool>, Condvar)>,
    }

    impl scry_egui::PluginView<scry_plugin_chan::ChanCore> for ReorderingEguiChanView {
        fn ui(
            &mut self,
            ui: &mut egui::Ui,
            core: &scry_plugin_chan::ChanCore,
            tab_id: scry_core::TabId,
            route: &scry_plugin_chan::model::tab::ChanRoute,
            snap: scry_runtime::PluginSnapshot<
                '_,
                scry_plugin_chan::model::tab::ChanRoute,
                scry_plugin_chan::model::session::TabSession,
                scry_runtime::MediaStore,
            >,
            ctx: &scry_egui::EguiViewContext<'_>,
            emit: &mut dyn FnMut(Message),
        ) {
            self.inner.ui(ui, core, tab_id, route, snap, ctx, emit);
        }

        fn render_screenshot(&self) -> Option<scry_egui::OffscreenScreenshotRenderer> {
            let fast_finished = Arc::clone(&self.fast_finished);
            Some(Arc::new(move |payload, _private_bytes| {
                let job = payload
                    .downcast_ref::<scry_plugin_chan::core::screenshot::ChanScreenshotJob>()
                    .ok_or_else(|| "invalid job".to_string())?;
                let is_multi_post = job.plan.post_nos.len() > 1;
                if is_multi_post && scry_runtime::screenshot_worker_concurrency() >= 2 {
                    let (lock, cvar) = &*fast_finished;
                    let mut done = lock.lock().expect("lock");
                    let deadline =
                        std::time::Instant::now() + std::time::Duration::from_millis(800);
                    while !*done {
                        let now = std::time::Instant::now();
                        if now >= deadline {
                            break;
                        }
                        let (next, res) = cvar
                            .wait_timeout(done, deadline.saturating_duration_since(now))
                            .expect("wait");
                        done = next;
                        if res.timed_out() {
                            break;
                        }
                    }
                }
                let (w, h, color) = if is_multi_post {
                    (24_u32, 48_u32, [220_u8, 30, 40, 255])
                } else {
                    (10_u32, 12_u32, [20_u8, 210, 60, 255])
                };
                let img = RgbaImage::from_pixel(w, h, Rgba(color));
                let mut png_bytes = Vec::new();
                image::DynamicImage::ImageRgba8(img.clone())
                    .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
                    .expect("encode png");
                if !is_multi_post {
                    let (lock, cvar) = &*fast_finished;
                    *lock.lock().expect("lock") = true;
                    cvar.notify_all();
                }
                Ok(scry_runtime::RenderedScreenshot {
                    width: w,
                    height: h,
                    rgba: Arc::new(img.into_raw()),
                    png_bytes,
                })
            }))
        }
    }

    if scry_runtime::screenshot_worker_concurrency() < 2 {
        return;
    }

    let sandbox = TestSandbox::new("egui_out_of_order_screenshots");
    let profile =
        ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox).with_toolkit_id("egui");
    let mut router = ViewRouter::new();
    router.register_core_and_view(
        scry_plugin_chan::ChanCore::new_plugin(),
        ReorderingEguiChanView {
            inner: scry_plugin_chan::egui_view::ChanEguiView::new(),
            fast_finished: Arc::new((Mutex::new(false), Condvar::new())),
        },
    );
    let mut init_tree: TabTree<PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let mut shell = BrowserShell::new_with_tree(profile, router, init_tree);
    let shots_dir = sandbox.join("reordered_shots");
    std::fs::create_dir_all(&shots_dir).expect("create reordered_shots");
    for msg in [
        SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SaveSiteConfig,
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }
    for msg in [
        scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
            shots_dir.to_string_lossy().to_string(),
        ),
        scry_runtime::ShellSettingsMessage::SaveScreenshotsDir,
    ] {
        shell.apply_settings_event(scry_runtime::SettingsEvent::ui(msg, false));
    }

    shell.submit_url("/g/thread/720100");
    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab");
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
            tab_id,
            "g",
            720_100,
            false,
            Ok(Thread::new(vec![
                Post {
                    no: 720_100,
                    resto: 0,
                    time: 1_710_720_100,
                    name: "Anonymous".to_string(),
                    sub: Some("Reordered Egui".to_string()),
                    com: Some("OP".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 720_101,
                    resto: 720_100,
                    time: 1_710_720_110,
                    name: "Anonymous".to_string(),
                    com: Some("Reply".to_string()),
                    ..Default::default()
                },
            ])),
        ),
    );

    // Dispatch seq 1 (full thread -> 24x48, waits for seq 2) then seq 2 (single post -> 10x12, finishes first)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(scry_plugin_chan::model::command::ChanCommand::ScreenshotThread),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(scry_plugin_chan::model::command::ChanCommand::ScreenshotSelectedPosts),
    );
    assert!(shell.wait_for_pending_screenshots(std::time::Duration::from_secs(10)));

    let mut saved_pngs = Vec::new();
    find_png_files(&shots_dir, &mut saved_pngs);
    assert_eq!(
        saved_pngs.len(),
        2,
        "Both overlapping non-private screenshots must write their PNG files to disk"
    );

    match shell.sandbox_clipboard() {
        Some(ClipboardPayload::RgbaImage { width, height, .. }) => {
            assert_eq!(
                (*width, *height),
                (10, 12),
                "Newer seq 2 (10x12) must win sandbox_clipboard over older seq 1 (24x48)"
            );
        }
        other => panic!("expected 10x12 RgbaImage in sandbox_clipboard, got {other:?}"),
    }
    let status = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .and_then(|s| s.screenshot_status())
        .unwrap_or("");
    assert!(
        status.contains("-p720100.png"),
        "Newer seq 2 status banner must win over older seq 1, got {status:?}"
    );
}

#[cfg(feature = "egui-wgpu")]
#[test]
fn test_egui_private_tab_in_flight_screenshot_cancelled_on_all_private_closed_without_leak() {
    let _wgpu_guard = WGPU_OFFSCREEN_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !scry_egui::is_offscreen_wgpu_available() {
        return;
    }

    let (sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_private_tab_in_flight_screenshot_epoch_cancel");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let shots_dir = sandbox.join("priv_epoch_shots");
    std::fs::create_dir_all(&shots_dir).expect("create priv_epoch_shots");
    for msg in [
        scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
            shots_dir.to_string_lossy().to_string(),
        ),
        scry_runtime::ShellSettingsMessage::SaveScreenshotsDir,
    ] {
        shell.apply_settings_event(scry_runtime::SettingsEvent::ui(msg, false));
    }

    let wid = shell.workspace().focused_id().expect("primary wid");
    shell.execute_shell_command(Some(wid), ShellCommand::NewPrivateWindow);
    let priv_wid = shell.workspace().focused_id().expect("priv wid");
    shell.submit_url("/g/thread/889100");
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let priv_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("private tab id");

    let priv_tim = 1_710_889_100_444_u64;
    let priv_post = Post {
        no: 889_100,
        resto: 0,
        time: 1_710_889_100,
        name: "Anonymous".to_string(),
        com: Some("Ephemeral private post cancelled on AllPrivateClosed".to_string()),
        tim: Some(priv_tim),
        filename: Some("secret_cyan".to_string()),
        ext: Some(".png".to_string()),
        fsize: Some(16_000),
        w: Some(200),
        h: Some(150),
        tn_w: Some(200),
        tn_h: Some(150),
        ..Default::default()
    };
    let mut cyan_png = Vec::new();
    image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(200, 150, Rgba([20, 220, 220, 255])))
        .write_to(&mut Cursor::new(&mut cyan_png), ImageFormat::Png)
        .expect("encode cyan png");
    let thumb_ephem = scry_plugin_chan::model::repository::ChanRepository::private_thread_thumbnail_key(
        "g",
        889_100,
        &priv_post,
    );
    shell
        .media_store_mut()
        .store_private_bytes(&thumb_ephem, cyan_png.clone());
    let repo_ref = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    if let Ok(mut g) = repo_ref.private_bytes().write()
        && let MediaKey::Ephemeral(k) = &thumb_ephem
    {
        g.insert(k.clone(), std::sync::Arc::from(cyan_png));
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo_ref,
            true,
            priv_tid,
            "g",
            889_100,
            false,
            Ok(Thread::new(vec![priv_post])),
        ),
    );

    // Trigger PrivateTab screenshot onto background wgpu worker
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(scry_plugin_chan::model::command::ChanCommand::ScreenshotSelectedPosts),
    );

    // Immediately close the PrivateWindow (`AllPrivateClosed`) BEFORE draining background completion!
    shell.execute_shell_command(Some(priv_wid), ShellCommand::CloseActiveTab);
    assert!(
        shell.workspace().all_private_live_tab_ids().is_empty(),
        "All private tabs must now be closed"
    );

    // Drain background screenshot worker completion after AllPrivateClosed
    assert!(shell.wait_for_pending_screenshots(std::time::Duration::from_secs(10)));

    let mut leaked_pngs = Vec::new();
    find_png_files(&sandbox, &mut leaked_pngs);
    assert!(
        leaked_pngs.is_empty(),
        "Zero PNG files may be written when PrivateTab closes mid-screenshot, found {leaked_pngs:?}"
    );
    assert!(
        shell.sandbox_clipboard().is_none(),
        "PrivateTab screenshot finishing after AllPrivateClosed must NEVER leak to sandbox_clipboard"
    );
    assert!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .last_clipboard_payload
            .is_none(),
        "PrivateTab screenshot finishing after AllPrivateClosed must NEVER leak to last_clipboard_payload"
    );
}

#[cfg(feature = "egui")]
fn find_png_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                find_png_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("png") {
                out.push(path);
            }
        }
    }
}

#[cfg(feature = "egui-wgpu")]
#[test]
fn test_gui_post_and_thread_screenshots_via_shortcuts_selection_gallery_and_clipboard() {
    let _wgpu_guard = WGPU_OFFSCREEN_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !scry_egui::is_offscreen_wgpu_available() {
        return;
    }

    let (sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_gui_screenshots_s_shift_s_selection_gallery");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));

    let shots_dir = sandbox.join("custom_screenshots");
    std::fs::create_dir_all(&shots_dir).expect("create shots dir");

    for msg in [
        scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
            shots_dir.to_string_lossy().to_string(),
        ),
        scry_runtime::ShellSettingsMessage::SaveScreenshotsDir,
    ] {
        shell.apply_settings_event(scry_runtime::SettingsEvent::ui(msg, false));
    }
    for msg in [
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
        SettingsMessage::NumericInputChanged {
            field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
            value: "720".to_string(),
        },
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }

    let store = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .maintenance()
        .archive()
        .clone();

    let op_time = 1_710_700_000_u64;
    let op_tim = 1_710_700_000_111_u64;
    let reply_tim = 1_710_700_000_222_u64;
    let posts = vec![
        Post {
            no: 700_100,
            resto: 0,
            time: op_time,
            name: "Anonymous".to_string(),
            sub: Some("Offscreen WGPU Thread".to_string()),
            com: Some("&gt;&gt;700101 Short OP with striped chart".to_string()),
            tim: Some(op_tim),
            filename: Some("stripes".to_string()),
            ext: Some(".png".to_string()),
            fsize: Some(48_000),
            w: Some(1200),
            h: Some(600),
            tn_w: Some(250),
            tn_h: Some(125),
            ..Default::default()
        },
        Post {
            no: 700_101,
            resto: 700_100,
            time: op_time + 10,
            name: "Anonymous".to_string(),
            com: Some("Nested reply body".to_string()),
            tim: Some(reply_tim),
            filename: Some("thumb_two".to_string()),
            ext: Some(".png".to_string()),
            fsize: Some(12_000),
            w: Some(320),
            h: Some(240),
            tn_w: Some(125),
            tn_h: Some(94),
            ..Default::default()
        },
        Post {
            no: 700_102,
            resto: 700_100,
            time: op_time + 20,
            name: "Anonymous".to_string(),
            com: Some("Third reply in thread".to_string()),
            ..Default::default()
        },
        Post {
            no: 700_103,
            resto: 700_100,
            time: op_time + 30,
            name: "Anonymous".to_string(),
            com: Some("Fourth reply for multi-post selection".to_string()),
            ..Default::default()
        },
    ];
    let thread = Thread::new(posts);
    store
        .save_thread("g", 700_100, &thread)
        .expect("save thread");

    // Write high-contrast vertical stripes PNG for OP full image + thumbnail, and blue thumbnail for 700101
    let thread_dir = store.thread_dir("g", op_time, 700_100);
    let thumbs_dir = store.thread_thumbnails_dir("g", op_time, 700_100);
    let mut stripe_img = RgbaImage::new(1200, 600);
    for (x, _y, px) in stripe_img.enumerate_pixels_mut() {
        let v = if (x / 6).is_multiple_of(2) { 255_u8 } else { 0_u8 };
        *px = Rgba([v, v, v, 255]);
    }
    let mut stripe_png = Vec::new();
    image::DynamicImage::ImageRgba8(stripe_img)
        .write_to(&mut Cursor::new(&mut stripe_png), ImageFormat::Png)
        .expect("encode stripes");
    store
        .write_media_file(&thread_dir.join(format!("{op_tim}.png")), &stripe_png)
        .expect("write full op png");
    store
        .write_media_file(&thumbs_dir.join(format!("{op_tim}s.jpg")), &stripe_png)
        .expect("write op thumb");

    let mut blue_png = Vec::new();
    image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(125, 94, Rgba([40, 110, 235, 255])))
        .write_to(&mut Cursor::new(&mut blue_png), ImageFormat::Png)
        .expect("encode blue thumb");
    store
        .write_media_file(&thumbs_dir.join(format!("{reply_tim}s.jpg")), &blue_png)
        .expect("write reply thumb");

    shell.submit_url("/g/thread/700100");
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active thread tab");

    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(&repo, false, tab_id, "g", 700_100, false, Ok(thread)),
    );
    // Expand OP image inline + nest >>700101 under OP
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandMedia(vec![700_100])),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![700_100],
            target: scry_plugin_chan::model::api::post::QuoteTarget::Local(700_101),
        }),
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );

    // 1. Press `S` (Shift+S -> ScreenshotSelectedPosts) -> focused OP post (with expanded image & nested reply) in Tight mode (`crop_to_content_width = true`)
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::P,
        egui::Modifiers::SHIFT,
        Some("P"),
    );

    let mut saved_pngs = Vec::new();
    find_png_files(&shots_dir, &mut saved_pngs);
    assert_eq!(
        saved_pngs.len(),
        1,
        "pressing `S` (Shift+S) must persist 1 PNG screenshot to configured directory"
    );
    let shot1 = image::open(&saved_pngs[0])
        .expect("open focused post PNG")
        .into_rgba8();
    assert!(
        shot1.width() <= 750 && shot1.width() >= 380,
        "Tight-mode post screenshot must crop width to <= 750px (max_card_width 720 + margin), got {}",
        shot1.width()
    );
    assert!(shot1.height() >= 250);

    // Verify sandbox clipboard received matching RgbaImage!
    match shell.sandbox_clipboard() {
        Some(ClipboardPayload::RgbaImage {
            width,
            height,
            rgba,
        }) => {
            assert_eq!((*width, *height), shot1.dimensions());
            assert_eq!(rgba.len(), (*width as usize) * (*height as usize) * 4);
        }
        other => panic!("expected RgbaImage in sandbox_clipboard after `S`, got {other:?}"),
    }

    // Verify expanded striped chart pixels actually rendered with crisp contrast!
    let sample_y = 180.min(shot1.height().saturating_sub(1));
    let mut min_luma = 255_u8;
    let mut max_luma = 0_u8;
    for x in 40..shot1.width().min(360) {
        let luma = shot1.get_pixel(x, sample_y).0[0];
        min_luma = min_luma.min(luma);
        max_luma = max_luma.max(luma);
    }
    assert!(
        max_luma.saturating_sub(min_luma) >= 200,
        "expanded disk PNG stripes must render crisply in offscreen wgpu screenshot, got min={min_luma} max={max_luma}"
    );

    // 2. Use `Alt+S` (TogglePostSelection) + `j` to select 2 posts via keyboard, then `S` (Shift+S) -> PostSelection screenshot!
    std::fs::remove_file(&saved_pngs[0]).expect("clear shot1");
    // Step down past nested [700100, 700101] onto root 700101, mark with Alt+S, step to 700102, mark with Alt+S
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::J,
        egui::Modifiers::NONE,
        None,
    );
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::J,
        egui::Modifiers::NONE,
        None,
    );
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::S,
        egui::Modifiers::ALT,
        None,
    );
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::J,
        egui::Modifiers::NONE,
        None,
    );
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::S,
        egui::Modifiers::ALT,
        None,
    );
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::P,
        egui::Modifiers::SHIFT,
        None,
    );

    saved_pngs.clear();
    find_png_files(&shots_dir, &mut saved_pngs);
    assert_eq!(saved_pngs.len(), 1, "PostSelection `S` must save PNG");
    let sel_shot = image::open(&saved_pngs[0]).expect("open selection PNG");
    assert!(sel_shot.height() >= 120);
    std::fs::remove_file(&saved_pngs[0]).expect("clear sel_shot");

    // 3. Switch to Expand width mode and press `Ctrl+Shift+S` (ScreenshotThread) -> Full Thread unvirtualized screenshot!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Expand,
        )),
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let ctrl_shift = egui::Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    };
    send_key_and_drain(&mut shell, &ctx, screen, egui::Key::P, ctrl_shift, None);

    saved_pngs.clear();
    find_png_files(&shots_dir, &mut saved_pngs);
    assert_eq!(
        saved_pngs.len(),
        1,
        "Ctrl+Shift+S full thread screenshot must save PNG"
    );
    let full_shot = image::open(&saved_pngs[0]).expect("open full thread PNG");
    assert!(
        full_shot.width() >= 950,
        "Expand-mode full thread screenshot must span stream viewport width, got {}",
        full_shot.width()
    );
    assert!(
        full_shot.height() > shot1.height(),
        "Full 4-post thread screenshot ({}) must be taller than single OP screenshot ({})",
        full_shot.height(),
        shot1.height()
    );
    std::fs::remove_file(&saved_pngs[0]).expect("clear full_shot");

    // 4. Switch to Gallery mode and press `Ctrl+Shift+S` -> Gallery cards screenshot!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)),
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    send_key_and_drain(&mut shell, &ctx, screen, egui::Key::P, ctrl_shift, None);

    saved_pngs.clear();
    find_png_files(&shots_dir, &mut saved_pngs);
    assert_eq!(saved_pngs.len(), 1, "Gallery mode Ctrl+Shift+S must save PNG");
    let gal_shot = image::open(&saved_pngs[0]).expect("open gallery PNG");
    assert!(gal_shot.width() >= 400 && gal_shot.height() >= 150);
}

#[cfg(feature = "egui-wgpu")]
#[test]
fn test_screenshot_suppresses_interactive_chrome_and_private_tab_captures_private_bytes_without_disk_trace() {
    let _wgpu_guard = WGPU_OFFSCREEN_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_screenshot_chrome_free_and_private_tab");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));

    // Part A: Verify `render_posts_unvirtualized` (`for_screenshot = true`) suppresses all interactive chrome!
    let op_time = 1_710_800_000_u64;
    let tim_root = 1_710_800_000_111_u64;
    let tim_nested = 1_710_800_000_222_u64;
    let store = ArchiveStore::new(sandbox.join("chrome_check_archive"));
    let thread = Thread {
        posts: vec![
            Post {
                no: 800_100,
                resto: 0,
                time: op_time,
                name: "Anonymous".to_string(),
                com: Some("&gt;&gt;800101 Root (You) post".to_string()),
                tim: Some(tim_root),
                filename: Some("big_root".to_string()),
                ext: Some(".png".to_string()),
                fsize: Some(64_000),
                w: Some(2400),
                h: Some(1600),
                tn_w: Some(250),
                tn_h: Some(166),
                ..Default::default()
            },
            Post {
                no: 800_101,
                resto: 800_100,
                time: op_time + 10,
                name: "Anonymous".to_string(),
                com: Some("Nested reply with oversized image".to_string()),
                tim: Some(tim_nested),
                filename: Some("big_nested".to_string()),
                ext: Some(".png".to_string()),
                fsize: Some(64_000),
                w: Some(2400),
                h: Some(1600),
                tn_w: Some(250),
                tn_h: Some(166),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    store.save_thread("g", 800_100, &thread).expect("save thread");
    let tdir = store.thread_dir("g", op_time, 800_100);
    let mut big_png = Vec::new();
    image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(2400, 1600, Rgba([60, 150, 210, 255])))
        .write_to(&mut Cursor::new(&mut big_png), ImageFormat::Png)
        .expect("encode big png");
    store
        .write_media_file(&tdir.join(format!("{tim_root}.png")), &big_png)
        .expect("write root big");
    store
        .write_media_file(&tdir.join(format!("{tim_nested}.png")), &big_png)
        .expect("write nested big");

    let repo_for_job = scry_plugin_chan::model::repository::ChanRepository::with_fixtures(
        scry_plugin_chan::model::api::ChanSite::default(),
        sandbox.join("chrome_check_archive"),
    );
    repo_for_job
        .maintenance()
        .warm_thread_media("g", 800_100, &thread);
    let mut session = scry_plugin_chan::model::session::TabSession::with_thread(thread);
    session.record_live_you_post(Some("g"), 800_100, "secretpw");
    session.toggle_post_selection(800_100);
    session.open_delete_confirmation(800_100, "g", true, "secretpw");
    let _ = session.toggle_quote_at_path(vec![800_100], 800_101);
    let tab_kind = scry_plugin_chan::model::tab::TabKind::View(scry_plugin_chan::model::tab::ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 800_100,
        title: "OP".to_string(),
        site: "4chan".to_string(),
    });
    let _ = session.toggle_media_at_path(&tab_kind, vec![800_100], &[], false);
    let _ = session.toggle_media_at_path(&tab_kind, vec![800_100, 800_101], &[], false);

    let job = scry_plugin_chan::core::screenshot::ChanScreenshotJob {
        tab_id: 1,
        tab_kind,
        plan: scry_plugin_chan::model::session::ScreenshotPlan {
            single_thread: Some(("g".to_string(), 800_100)),
            post_nos: vec![800_100],
            view_mode: ThreadViewMode::All,
            filename: "shot.png".to_string(),
        },
        session,
        compiled_filters: Vec::new(),
        repo: repo_for_job,
        is_private: false,
        render_width: 960.0,
        render_height: 800.0,
        font_scale: 1.0,
        op_comment_max_height: 0.0,
        post_card_width_mode: PostCardWidthMode::Expand,
        post_card_max_width: 960.0,
        gallery_layout_mode: scry_plugin_chan::model::settings::GalleryLayoutMode::Tight,
        show_flag_names: false,
        crop_to_content_width: false,
        effective_theme: scry_core::ThemePreset::Dark.colors(),
        save_dest: None,
        copy_to_clipboard: false,
    };

    let inspected_texts = scry_plugin_chan::egui_view::screenshot::inspect_screenshot_rendered_texts(&job);
    // Content state MUST be preserved:
    assert!(inspected_texts.iter().any(|t| t.contains("(You)")));
    assert!(inspected_texts.iter().any(|t| t.contains("Nested reply with oversized image")));
    // Interactive & transient chrome MUST be omitted:
    for banned_chrome in [
        "[1:1]",
        "[Fit]",
        "🗑",
        "Delete #",
        "☐",
        "✓",
        "✕",
        "MATCH",
        "Thread #800100",
    ] {
        assert!(
            !inspected_texts.iter().any(|t| t.contains(banned_chrome)),
            "for_screenshot=true leaked interactive chrome '{banned_chrome}' in texts: {inspected_texts:?}"
        );
    }

    // Part B: PrivateTab screenshot captures RAM-only `private://` image into clipboard with ZERO disk writes!
    if !scry_egui::is_offscreen_wgpu_available() {
        return;
    }

    let priv_shots_dir = sandbox.join("priv_shots_must_stay_empty");
    std::fs::create_dir_all(&priv_shots_dir).expect("create priv_shots_dir");
    for msg in [
        scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
            priv_shots_dir.to_string_lossy().to_string(),
        ),
        scry_runtime::ShellSettingsMessage::SaveScreenshotsDir,
    ] {
        shell.apply_settings_event(scry_runtime::SettingsEvent::ui(msg, false));
    }

    let wid = shell.workspace().focused_id().expect("primary wid");
    shell.execute_shell_command(Some(wid), ShellCommand::NewPrivateTab);
    shell.submit_url("/g/thread/888999");
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let priv_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("private tab id");
    assert!(
        shell
            .focused_tree()
            .and_then(|t| t.get_node(priv_tid))
            .expect("priv node")
            .is_private
    );

    // Seed magenta PNG exclusively into RAM `SharedPrivateBytes` under `ChanClient`'s ephemeral key format!
    let priv_tim = 1_710_888_999_555_u64;
    let priv_post = Post {
        no: 888_999,
        resto: 0,
        time: 1_710_888_999,
        name: "Anonymous".to_string(),
        com: Some("Private ephemeral media post".to_string()),
        tim: Some(priv_tim),
        filename: Some("secret_magenta".to_string()),
        ext: Some(".png".to_string()),
        fsize: Some(16_000),
        w: Some(200),
        h: Some(150),
        tn_w: Some(200),
        tn_h: Some(150),
        ..Default::default()
    };

    let mut magenta_png = Vec::new();
    image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(200, 150, Rgba([230, 30, 210, 255])))
        .write_to(&mut Cursor::new(&mut magenta_png), ImageFormat::Png)
        .expect("encode magenta png");

    // Store under both full and thumbnail ephemeral keys resolved by `ChanRepository` when `is_private == true`
    let repo_ref = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let thumb_ephem = scry_plugin_chan::model::repository::ChanRepository::private_thread_thumbnail_key(
        "g",
        888_999,
        &priv_post,
    );
    shell
        .media_store_mut()
        .store_private_bytes(&thumb_ephem, magenta_png.clone());
    if let Ok(mut g) = repo_ref.private_bytes().write()
        && let MediaKey::Ephemeral(k) = &thumb_ephem
    {
        g.insert(k.clone(), std::sync::Arc::from(magenta_png));
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo_ref,
            true,
            priv_tid,
            "g",
            888_999,
            false,
            Ok(Thread::new(vec![priv_post])),
        ),
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );

    // Unfocus URL bar (focused by NewPrivateTab), then press `S` (Shift+S) to capture PrivateTab post screenshot
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::Escape,
        egui::Modifiers::NONE,
        None,
    );
    send_key_and_drain(
        &mut shell,
        &ctx,
        screen,
        egui::Key::P,
        egui::Modifiers::SHIFT,
        Some("P"),
    );

    // Zero PNG files may be written to disk for a PrivateTab!
    let mut leaked_files = Vec::new();
    find_png_files(&priv_shots_dir, &mut leaked_files);
    assert!(
        leaked_files.is_empty(),
        "PrivateTab screenshot must NEVER write PNG files to disk, found {leaked_files:?}"
    );

    // Clipboard MUST hold the rendered RgbaImage containing the private magenta thumbnail!
    let (w, h, rgba) = match shell.sandbox_clipboard() {
        Some(ClipboardPayload::RgbaImage {
            width,
            height,
            rgba,
        }) => (*width, *height, rgba.clone()),
        other => panic!("expected RgbaImage in sandbox_clipboard for PrivateTab, got {other:?}"),
    };
    let priv_img = RgbaImage::from_raw(w, h, (*rgba).clone()).expect("priv rgba image");
    let found_magenta = priv_img
        .pixels()
        .any(|px| px.0[0] > 190 && px.0[1] < 80 && px.0[2] > 170);
    assert!(
        found_magenta,
        "PrivateTab offscreen screenshot must render RAM-only private:// magenta image into pixels!"
    );
}

#[cfg(feature = "egui-wgpu")]
#[test]
fn test_cli_screenshot_routes_through_egui_wgpu() {
    let _wgpu_guard = WGPU_OFFSCREEN_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let sandbox = TestSandbox::new("egui_cli_screenshot_routing");
    let mut settings_ctrl = scry_runtime::SettingsController::load(
        ShellProfile::sandboxed("scry-chan", "scry-chan", true, &sandbox).with_toolkit_id("egui"),
    );
    let _ = settings_ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetGlobalTheme(ThemePreset::Light.id().to_string()),
            false,
        ),
        &mut scry_runtime::RuntimeRouter::new(),
    );
    let egui_profile = settings_ctrl.profile().clone();

    let chan_ctx = egui_profile.load_resolved_plugin_context(CHAN_PLUGIN_ID);
    let store = ArchiveStore::new(chan_ctx.default_data_subdir("storage"));
    store
        .save_thread(
            "g",
            950_100,
            &Thread {
                posts: vec![Post {
                    no: 950_100,
                    resto: 0,
                    time: 1_710_950_000,
                    name: "Anonymous".to_string(),
                    sub: Some("Headless CLI Egui Shot".to_string()),
                    com: Some("Rendered via execute_plugin_cli with toolkit_id=egui".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .expect("save cli thread");

    let out_png = sandbox.join("cli_egui_light_shot.png");
    let cli_res = scry_plugin_chan::execute_plugin_cli(
        &egui_profile,
        "screenshot",
        &[
            "/g/950100".to_string(),
            "--posts".to_string(),
            "950100".to_string(),
            "--width".to_string(),
            "800".to_string(),
            "-o".to_string(),
            out_png.to_string_lossy().to_string(),
        ],
    );

    if scry_egui::is_offscreen_wgpu_available() {
        assert_eq!(
            cli_res,
            Ok(()),
            "CLI screenshot with toolkit_id=egui and feature=egui must succeed"
        );
        assert!(out_png.exists(), "CLI output PNG must exist on disk");
        let decoded = image::open(&out_png).expect("open CLI PNG").into_rgba8();
        assert_eq!(decoded.width(), 800);
        assert!(decoded.height() >= 40);
        // Corner background pixel (2, 2) must match Light theme bg_base (#f5f6fa -> ~[245, 246, 250])!
        let corner = decoded.get_pixel(2, 2).0;
        assert!(
            corner[0] > 220 && corner[1] > 220 && corner[2] > 225,
            "CLI egui screenshot must honor resolved Light theme from shell.json, got corner={corner:?}"
        );

        // Also verify multi-plugin `scry chan screenshot ...` dispatch via `resolve_and_dispatch_cli`!
        let scry_sandbox = TestSandbox::new("scry_multi_plugin_cli_egui_screenshot");
        let scry_prof = ShellProfile::multi_plugin("scry", "scry")
            .with_toolkit_id("egui")
            .with_profile_dir(&scry_sandbox)
            .with_ipc_enabled(false);
        let scry_chan_ctx = scry_prof.load_resolved_plugin_context(CHAN_PLUGIN_ID);
        let scry_store = ArchiveStore::new(scry_chan_ctx.default_data_subdir("storage"));
        scry_store
            .save_thread(
                "g",
                950_200,
                &Thread {
                    posts: vec![Post {
                        no: 950_200,
                        resto: 0,
                        time: 1_710_950_200,
                        name: "Anonymous".to_string(),
                        com: Some("Multi-plugin scry chan screenshot via egui".to_string()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )
            .expect("save scry thread");
        let scry_out = scry_sandbox.join("scry_chan_shot.png");
        let router = scry_runtime::RuntimeRouter::new().with_plugin(ChanPlugin::new_plugin());
        let scry_cli_res = scry_runtime::resolve_and_dispatch_cli(
            &router,
            scry_prof,
            &[
                "chan".to_string(),
                "screenshot".to_string(),
                "/g/950200".to_string(),
                "--width".to_string(),
                "720".to_string(),
                "-o".to_string(),
                scry_out.to_string_lossy().to_string(),
            ],
        );
        assert!(
            matches!(
                scry_cli_res,
                Ok(scry_runtime::RuntimeCliOutcome::SubcommandExecuted)
            ),
            "multi-plugin `scry chan screenshot` must execute cleanly via egui, got {scry_cli_res:?}"
        );
        let scry_decoded = image::open(&scry_out).expect("open scry CLI PNG");
        assert_eq!(scry_decoded.width(), 720);
    } else {
        assert_eq!(cli_res, Err(1));
    }
}

fn collect_rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
}

fn strip_cfg_test_module(source: &str) -> String {
    let before_test = source
        .split("#![cfg(test)]")
        .next()
        .unwrap_or(source)
        .split("#[cfg(test)]")
        .next()
        .unwrap_or(source)
        .split("#[cfg(all(test")
        .next()
        .unwrap_or(source);
    before_test
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn strip_launch_standalone_macro(source: &str) -> String {
    let Some(start) = source.find("macro_rules! launch_standalone") else {
        return source.to_string();
    };
    let mut depth = 0usize;
    let mut saw_open = false;
    let mut end = source.len();
    for (offset, ch) in source[start..].char_indices() {
        if ch == '{' {
            depth += 1;
            saw_open = true;
        } else if ch == '}' && depth > 0 {
            depth -= 1;
            if saw_open && depth == 0 {
                end = start + offset + ch.len_utf8();
                break;
            }
        }
    }
    format!("{}{}", &source[..start], &source[end..])
}

#[test]
fn test_all_scry_crates_cross_toolkit_zero_contamination_zero_http_and_zero_unwrap_guards() {
    let ws_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    // 1. All scry workspace crate `src` directories exist, are non-empty, and have zero production `.unwrap(` / `.expect(`
    let crate_src_dirs = [
        "src",
        "crates/scry-core/src",
        "crates/scry-runtime/src",
        "crates/scry-iced/src",
        "crates/scry-egui/src",
        "crates/scry-plugin-notes/src",
        "crates/scry-plugin-chan/src",
        "crates/scry-plugin-x/src",
        "crates/scry-chan/src",
        "crates/scry-x/src",
    ];
    assert_eq!(crate_src_dirs.len(), 10);
    let mut all_prod_rs = Vec::new();
    for rel in crate_src_dirs {
        let dir = ws_root.join(rel);
        assert!(dir.is_dir(), "Missing workspace crate dir {}", dir.display());
        let before = all_prod_rs.len();
        collect_rs_files(&dir, &mut all_prod_rs);
        assert!(all_prod_rs.len() > before);
    }
    for file in &all_prod_rs {
        let content = std::fs::read_to_string(file).expect("read rs file");
        let non_test = strip_cfg_test_module(&content);
        assert!(
            !non_test.contains(".unwrap("),
            "Production .unwrap() found in {}",
            file.display()
        );
        assert!(
            !non_test.contains(".expect("),
            "Production .expect() found in {}",
            file.display()
        );
    }

    // 2. Zero `iced` crate dependencies or source imports in `scry-egui` and in non-`iced`
    //    modules of `scry-plugin-chan` and `scry-plugin-notes`
    let egui_toml =
        std::fs::read_to_string(ws_root.join("crates/scry-egui/Cargo.toml")).expect("egui toml");
    for banned in ["iced", "scry-iced", "tiny-skia", "tiny_skia"] {
        assert!(
            !egui_toml.contains(banned),
            "scry-egui/Cargo.toml must not reference `{banned}`"
        );
    }
    let mut non_iced_rs = Vec::new();
    collect_rs_files(&ws_root.join("crates/scry-egui/src"), &mut non_iced_rs);
    collect_rs_files(
        &ws_root.join("crates/scry-plugin-chan/src/model"),
        &mut non_iced_rs,
    );
    collect_rs_files(
        &ws_root.join("crates/scry-plugin-chan/src/core"),
        &mut non_iced_rs,
    );
    collect_rs_files(
        &ws_root.join("crates/scry-plugin-chan/src/egui_view"),
        &mut non_iced_rs,
    );
    non_iced_rs.push(ws_root.join("crates/scry-plugin-chan/src/cli.rs"));
    non_iced_rs.push(ws_root.join("crates/scry-plugin-notes/src/egui_view.rs"));
    for rel in ["model", "client", "core", "egui_view"] {
        collect_rs_files(
            &ws_root.join("crates/scry-plugin-x/src").join(rel),
            &mut non_iced_rs,
        );
    }
    non_iced_rs.push(ws_root.join("crates/scry-plugin-x/src/cli.rs"));

    for file in &non_iced_rs {
        let content = std::fs::read_to_string(file).expect("read non-iced rs");
        let non_test = strip_cfg_test_module(&content);
        for banned in [
            "scry_iced",
            "iced::",
            "use iced",
            "crate::gui",
            "crate::iced_view",
            "tiny_skia",
            "tiny-skia",
        ] {
            assert!(
                !non_test.contains(banned),
                "{} must not import or reference Iced ('{banned}')",
                file.display()
            );
        }
    }

    // 3. Zero `egui` imports in `scry-core`, `scry-runtime`, and `scry-iced`
    let mut zero_egui_rs = Vec::new();
    collect_rs_files(&ws_root.join("crates/scry-core/src"), &mut zero_egui_rs);
    collect_rs_files(&ws_root.join("crates/scry-runtime/src"), &mut zero_egui_rs);
    collect_rs_files(&ws_root.join("crates/scry-iced/src"), &mut zero_egui_rs);
    collect_rs_files(
        &ws_root.join("crates/scry-plugin-chan/src/gui"),
        &mut zero_egui_rs,
    );
    zero_egui_rs.push(ws_root.join("crates/scry-plugin-notes/src/iced_view.rs"));
    for rel in ["model", "client", "core", "iced_view"] {
        collect_rs_files(
            &ws_root.join("crates/scry-plugin-x/src").join(rel),
            &mut zero_egui_rs,
        );
    }
    zero_egui_rs.push(ws_root.join("crates/scry-plugin-x/src/cli.rs"));

    for file in &zero_egui_rs {
        let content = std::fs::read_to_string(file).expect("read zero-egui rs");
        let raw_non_test = strip_cfg_test_module(&content);
        let non_test = if file.ends_with("crates/scry-runtime/src/lib.rs") {
            strip_launch_standalone_macro(&raw_non_test)
        } else {
            raw_non_test
        };
        for banned in [
            "scry_egui",
            "egui::",
            "use egui",
            "eframe::",
            "use eframe",
            "egui_extras",
            "egui_virtual_list",
            "egui_wgpu",
            "crate::egui_view",
        ] {
            assert!(
                !non_test.contains(banned),
                "{} must not import or reference egui ('{banned}')",
                file.display()
            );
        }
    }

    // 4. Zero `http` image-loader feature in `scry-egui` & complete `eframe` desktop features
    let root_toml = std::fs::read_to_string(ws_root.join("Cargo.toml")).expect("root Cargo.toml");
    let eframe_line = root_toml
        .lines()
        .find(|l| l.trim_start().starts_with("eframe ="))
        .expect("eframe line");
    assert!(eframe_line.contains("default-features = false"));
    for req_feat in [
        "\"accesskit\"",
        "\"clipboard\"",
        "\"default_fonts\"",
        "\"links\"",
        "\"system_fonts\"",
        "\"wayland\"",
        "\"x11\"",
    ] {
        assert!(
            eframe_line.contains(req_feat),
            "workspace eframe must enable `{req_feat}`: {eframe_line}"
        );
    }
    let egui_extras_line = root_toml
        .lines()
        .find(|l| l.trim_start().starts_with("egui_extras"))
        .expect("egui_extras line");
    assert!(egui_extras_line.contains("default-features = false"));
    for banned_http in ["\"http\"", "\"all_loaders\"", "ehttp"] {
        assert!(!egui_extras_line.contains(banned_http) && !egui_toml.contains(banned_http));
    }

    // 5. Toolkit-free CLI screenshot job & OS clipboard helpers live in `core/screenshot.rs` (not duplicated in `gui/` or `egui_view/`)
    for view_shot_rel in [
        "crates/scry-plugin-chan/src/gui/screenshot.rs",
        "crates/scry-plugin-chan/src/egui_view/screenshot.rs",
    ] {
        let shot_src = std::fs::read_to_string(ws_root.join(view_shot_rel)).expect("read shot rs");
        let prod_shot = strip_cfg_test_module(&shot_src);
        assert!(
            !prod_shot.contains("wl-copy") && !prod_shot.contains("xclip"),
            "{view_shot_rel} must delegate system clipboard PNG copy to core::screenshot"
        );
        assert!(
            !prod_shot.contains("from_cli_screenshot_request_with_config"),
            "{view_shot_rel} must delegate CLI screenshot job construction to ChanScreenshotJob::from_cli_request"
        );
    }
    let egui_theme_src =
        std::fs::read_to_string(ws_root.join("crates/scry-egui/src/theme.rs")).expect("theme rs");
    assert!(
        !egui_theme_src.contains("from_str_radix"),
        "scry-egui/src/theme.rs must parse hex colors via scry_core::parse_hex_rgba"
    );
}

#[cfg(feature = "egui-wgpu")]
#[test]
fn test_egui_offscreen_screenshot_renders_multi_attachment_post_and_gallery_tiles() {
    use scry_plugin_chan::core::screenshot::ChanScreenshotJob;
    use scry_plugin_chan::egui_view::screenshot::{
        inspect_screenshot_rendered_texts, render_chan_screenshot_job,
    };
    use scry_plugin_chan::model::api::endpoint::{ChanSite, SiteId};
    use scry_plugin_chan::model::api::post::PostAttachment;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::repository::ChanRepository;
    use scry_plugin_chan::model::session::{ScreenshotPlan, TabSession};
    use scry_plugin_chan::model::settings::{AppSettings, GalleryLayoutMode};
    use scry_plugin_chan::model::tab::{ChanTabKindExt, TabKind};

    let sandbox = TestSandbox::new("egui_shot_multi_attachment");
    let site_id = SiteId::eight_chan_moe();
    let store = ArchiveStore::with_site(sandbox.path(), site_id.clone());
    let op_time = 1_725_300_000_u64;
    let sha_0: String = std::iter::repeat_n('7', 64).collect();
    let sha_1: String = std::iter::repeat_n('8', 64).collect();

    let make_png = |w: u32, h: u32, rgba: [u8; 4]| -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba(rgba));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .unwrap();
        buf
    };

    let att_0 = PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
        site_id: &site_id,
        board: "tech",
        thread_no: 790_100,
        post_time: op_time,
        index: 0,
        sha256: &sha_0,
        filename: "alpha_plot",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: 18_000,
        w: Some(640),
        h: Some(360),
        tn_w: Some(200),
        tn_h: Some(112),
        spoiler: false,
        remote_url: format!("/.media/{sha_0}.png"),
        remote_thumb_url: format!("/.media/t_{sha_0}"),
    });
    let att_1 = PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
        site_id: &site_id,
        board: "tech",
        thread_no: 790_100,
        post_time: op_time,
        index: 1,
        sha256: &sha_1,
        filename: "beta_plot",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: 19_000,
        w: Some(640),
        h: Some(360),
        tn_w: Some(200),
        tn_h: Some(112),
        spoiler: false,
        remote_url: format!("/.media/{sha_1}.png"),
        remote_thumb_url: format!("/.media/t_{sha_1}"),
    });
    let mut op = Post {
        no: 790_100,
        resto: 0,
        time: op_time,
        name: "Anonymous".to_string(),
        sub: Some("Two Attachments Offscreen".to_string()),
        com: Some(
            "<span class=\"pinkText\">&lt;pink screenshot</span>\n<span class=\"diceRoll\" title=\"3, 5\">2d6 = 8</span>"
                .to_string(),
        ),
        attachments: vec![att_0, att_1],
        site_id: Some(site_id.clone()),
        origin_board: Some("tech".to_string()),
        ..Default::default()
    };
    op.sync_legacy_fields_from_primary_attachment();
    let mut thread = Thread::new(vec![op]);
    thread.stamp_context(&site_id, "tech", 790_100);
    store.save_thread("tech", 790_100, &thread).unwrap();

    let tdir = store.thread_dir("tech", op_time, 790_100);
    let thumb_dir = store.thread_thumbnails_dir("tech", op_time, 790_100);
    for (sha, col) in [(&sha_0, [220, 50, 50, 255]), (&sha_1, [50, 120, 230, 255])] {
        store
            .write_media_file(&tdir.join(format!("{sha}.png")), &make_png(640, 360, col))
            .unwrap();
        store
            .write_media_file(
                &thumb_dir.join(format!("t_{sha}.png")),
                &make_png(160, 90, col),
            )
            .unwrap();
    }

    let settings = AppSettings {
        storage_directory: sandbox.path().to_path_buf(),
        ..AppSettings::default()
    };
    let repo = ChanRepository::with_fixtures_and_registry(
        ChanSite::eight_chan_moe(),
        settings.site_registry.clone(),
        sandbox.path(),
    );
    let tab_kind = TabKind::thread("tech", 790_100, "Two Attachments Offscreen", "8chan.moe");
    let mut session = TabSession::with_thread(thread);
    let _ = session.toggle_focused_post_all_attachments(&tab_kind, &[]);
    let _ = ChanCommand::TogglePostAttachmentsExpand;

    let mut job_all = ChanScreenshotJob {
        tab_id: 1,
        tab_kind: tab_kind.clone(),
        plan: ScreenshotPlan {
            post_nos: vec![790_100],
            single_thread: Some(("tech".to_string(), 790_100)),
            view_mode: ThreadViewMode::All,
            filename: "multi_all.png".to_string(),
        },
        session: session.clone(),
        compiled_filters: Vec::new(),
        repo: repo.clone(),
        is_private: false,
        render_width: 900.0,
        render_height: 800.0,
        font_scale: 1.0,
        op_comment_max_height: 0.0,
        post_card_width_mode: PostCardWidthMode::Expand,
        post_card_max_width: 0.0,
        gallery_layout_mode: GalleryLayoutMode::Tight,
        show_flag_names: false,
        crop_to_content_width: false,
        effective_theme: scry_core::CustomColors::default(),
        save_dest: None,
        copy_to_clipboard: false,
    };

    let all_texts = inspect_screenshot_rendered_texts(&job_all);
    assert!(
        all_texts.iter().any(|t| t.contains("[1/2] alpha_plot.png")),
        "egui screenshot All mode must render attachment 1 sub-header: {all_texts:?}"
    );
    assert!(
        all_texts.iter().any(|t| t.contains("[2/2] beta_plot.png")),
        "egui screenshot All mode must render attachment 2 sub-header: {all_texts:?}"
    );
    assert!(
        all_texts.iter().any(|t| t.contains("<pink screenshot")),
        "egui screenshot All mode must render 8chan.moe rich comment text: {all_texts:?}"
    );

    job_all.plan.view_mode = ThreadViewMode::Gallery;
    job_all.session.set_view_mode_raw(ThreadViewMode::Gallery);
    let gal_texts = inspect_screenshot_rendered_texts(&job_all);
    assert!(
        gal_texts.iter().any(|t| t.contains("#790100 [1/2]"))
            && gal_texts.iter().any(|t| t.contains("#790100 [2/2]")),
        "egui screenshot Gallery mode must render both attachment tiles: {gal_texts:?}"
    );

    let _wgpu_guard = WGPU_OFFSCREEN_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !scry_egui::is_offscreen_wgpu_available() {
        return;
    }

    job_all.plan.view_mode = ThreadViewMode::All;
    job_all.session.set_view_mode_raw(ThreadViewMode::All);
    let rendered_all = render_chan_screenshot_job(&job_all).expect("render egui multi-att All");
    assert_eq!(rendered_all.width, 900);
    assert!(rendered_all.height > 500);
    assert!(!rendered_all.png_bytes.is_empty());

    job_all.plan.view_mode = ThreadViewMode::Gallery;
    job_all.session.set_view_mode_raw(ThreadViewMode::Gallery);
    let rendered_gal = render_chan_screenshot_job(&job_all).expect("render egui multi-att Gallery");
    assert_eq!(rendered_gal.width, 900);
    assert!(rendered_gal.height > 150);
    assert!(!rendered_gal.png_bytes.is_empty());
}

