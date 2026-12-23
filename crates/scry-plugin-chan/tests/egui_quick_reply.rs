#![cfg(feature = "egui")]

use scry_core::{ShellTabKind, TabTree, TestSandbox};
use scry_egui::{BrowserShell, DockablePanelId, PluginRoute, ShellProfile, ViewRouter};
use scry_plugin_chan::core::{PostStreamMessage, QuickReplyMessage};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::model::draft::PostDestination;
use scry_plugin_chan::model::settings::SettingsMessage;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin, Message, QUICK_REPLY_PANEL_KEY};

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

fn find_text_center(output: &egui::FullOutput, needle: &str) -> Option<egui::Pos2> {
    fn search_shape(shape: &egui::epaint::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::epaint::Shape::Text(t) => {
                if t.galley.text().contains(needle) {
                    let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                    return Some(rect.center());
                }
                None
            }
            egui::epaint::Shape::Vec(vec) => vec.iter().find_map(|s| search_shape(s, needle)),
            _ => None,
        }
    }
    for clipped in &output.shapes {
        if let Some(p) = search_shape(&clipped.shape, needle) {
            return Some(p);
        }
    }
    None
}

fn click_at(shell: &mut BrowserShell, ctx: &egui::Context, screen: egui::Rect, pos: egui::Pos2) -> egui::FullOutput {
    shell.run_headless_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    shell.run_headless_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    )
}

fn press_key(
    shell: &mut BrowserShell,
    ctx: &egui::Context,
    screen: egui::Rect,
    key: egui::Key,
    modifiers: egui::Modifiers,
) -> egui::FullOutput {
    shell.run_headless_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        },
    )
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
    for msg in [
        SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SaveSiteConfig,
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }
    (sandbox, shell, ctx)
}

fn open_url_and_settle(
    shell: &mut BrowserShell,
    ctx: &egui::Context,
    screen: egui::Rect,
    url: &str,
) -> scry_core::TabId {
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

fn send_thread_loaded(
    shell: &mut BrowserShell,
    is_private: bool,
    tab_id: scry_core::TabId,
    board: &str,
    thread_no: u64,
    thread: Thread,
) {
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_thread(&repo, is_private, tab_id, board, thread_no, false, Ok(thread)),
    );
}

#[test]
fn test_quick_reply_docked_and_detached_composer_quoting_destinations_and_preview() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_composer_destinations_preview");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/700");
    let posts = vec![
        Post {
            no: 700,
            resto: 0,
            sub: Some("Egui Composer Thread".to_string()),
            com: Some("OP 700".to_string()),
            ..Default::default()
        },
        Post {
            no: 701,
            resto: 700,
            com: Some("First reply".to_string()),
            ..Default::default()
        },
    ];
    send_thread_loaded(&mut shell, false, tab_id, "g", 700, Thread::new(posts));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::TogglePostYou(701)),
    );
    shell.run_headless_frame(&ctx, frame_input());

    // Focus post #701 (j) and press q to quote into Quick Reply
    press_key(&mut shell, &ctx, screen, egui::Key::J, egui::Modifiers::NONE);
    press_key(&mut shell, &ctx, screen, egui::Key::Q, egui::Modifiers::NONE);
    let out_open = shell.run_headless_frame(&ctx, frame_input());

    // Docked QuickReplyPanel must render title, destination, keep-open toggle, comment editor, attachment controls, and submit button
    assert!(
        contains_rendered_substr(&out_open, "Reply — /g/ #700"),
        "Docked QuickReplyPanel window title must reflect Reply destination; got texts: {:?}",
        rendered_texts(&out_open)
    );
    assert!(contains_rendered_substr(&out_open, "Keep Open"));
    assert!(contains_rendered_substr(&out_open, "Sage"));
    assert!(contains_rendered_substr(&out_open, "Edit"));
    assert!(contains_rendered_substr(&out_open, "Preview"));
    assert!(contains_rendered_substr(&out_open, "Spoiler"));
    assert!(contains_rendered_substr(&out_open, "Randomize Filename"));
    assert!(contains_rendered_substr(&out_open, "Post Reply"));

    // Comment input must be focused by ChanCore's FocusTarget::PluginInput(ComposerBody) and hold >>701
    let comment_id = scry_plugin_chan::egui_view::egui_plugin_input_id(
        &scry_runtime::PluginInputRole::ComposerBody,
    );
    assert!(
        ctx.memory(|m| m.has_focus(comment_id)),
        "Opening QuickReply via quote must focus ComposerBody TextEdit"
    );
    let comment_rect: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::unique(("chan_egui_qr_comment_rect", tab_id))))
        .expect("QuickReplyPanel must record laid-out comment editor rect");
    assert!(
        comment_rect.height() >= 110.0,
        "Comment editor must enforce 110px minimum height floor, got {:.1}",
        comment_rect.height()
    );

    // Type additional multiline comment text while focused (single-key 'j'/'q' must NOT fire navigation!)
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Text(">greentext quote line\njust typing q and j".to_string())],
            ..Default::default()
        },
    );
    let draft_comment = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().comment.clone())
        .unwrap_or_default();
    assert_eq!(
        draft_comment,
        ">>701\n>greentext quote line\njust typing q and j"
    );

    // Toggle Sage button by clicking it in UI
    let sage_pos = find_text_center(&out_open, "Sage").expect("Sage button in QuickReplyPanel");
    let out_sage = click_at(&mut shell, &ctx, screen, sage_pos);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.draft().options.as_str()),
        Some("sage")
    );

    // Switch to Preview mode by clicking "Preview"
    let preview_pos = find_text_center(&out_sage, "Preview").expect("Preview button");
    let out_preview = click_at(&mut shell, &ctx, screen, preview_pos);
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.draft().preview_mode)
    );
    assert!(
        contains_rendered_substr(&out_preview, ">>701\u{00A0}(You)"),
        "Preview mode must annotate >>701 (You) with a non-breaking space"
    );
    assert!(
        contains_rendered_substr(&out_preview, "[sage]"),
        "Preview mode must display [sage] indicator"
    );
    assert!(contains_rendered_substr(&out_preview, "No. preview"));

    // Switch PostDestination to New Thread -> updates panel header to "✏ New Thread — /g/" and submit button to "Create Thread"
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::DestinationChanged(PostDestination::NewThread {
                board_code: "g".to_string(),
            }),
        ),
    );
    let out_new_thread = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_new_thread, "New Thread — /g/"));
    assert!(contains_rendered_substr(&out_new_thread, "Create Thread"));

    // Switch back to Reply destination and detach QuickReplyPanel via Alt+d
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::DestinationChanged(PostDestination::Reply {
                board_code: "g".to_string(),
                thread_no: 700,
            }),
        ),
    );
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::D,
        egui::Modifiers {
            alt: true,
            ..Default::default()
        },
    );
    let _panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_id);
    assert!(
        shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY)
            && shell
                .settings()
                .dockable_panels
                .get("chan:quick_reply")
                .is_some_and(|prefs| prefs.detached),
        "Alt+d must detach QuickReplyPanel into AuxiliaryWindow viewport"
    );

    // Switch active browser tab to /a/ -> detached QuickReplyPanel must remain rendered and bound to /g/ #700!
    let other_tab = open_url_and_settle(&mut shell, &ctx, screen, "/a/");
    assert_ne!(other_tab, tab_id);
    let out_detached = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_detached, "Top"),
        "Detached QuickReplyPanel must render detached chrome ('Top' + Dock icon) even when another tab is active"
    );
    assert!(
        contains_rendered_substr(&out_detached, "Post Reply"),
        "Detached QuickReplyPanel must remain bound to /g/ #700 composer body"
    );
}

fn make_solid_png_bytes(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        raw.extend_from_slice(&rgba);
    }
    let img = image::RgbaImage::from_raw(w, h, raw).expect("valid rgba buffer");
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("encode png");
    out
}

#[test]
fn test_quick_reply_ctrl_v_clipboard_text_and_png_paste() {
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::command::ChanCommand;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_ctrl_v_text_and_png_paste");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    // Seed ArchiveStore with thread #750 and a 4x4 PNG attachment before opening the URL
    let storage_dir = shell
        .router()
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin")
        .settings
        .storage_directory
        .clone();
    let store = ArchiveStore::new(&storage_dir);
    let png_bytes = make_solid_png_bytes(4, 4, [40, 180, 240, 255]);
    let op = Post {
        no: 750,
        resto: 0,
        time: 1_710_750_000,
        com: Some("Copied text from OP".to_string()),
        tim: Some(1_710_750_001),
        filename: Some("diagram".to_string()),
        ext: Some(".png".to_string()),
        w: Some(4),
        h: Some(4),
        tn_w: Some(4),
        tn_h: Some(4),
        fsize: Some(png_bytes.len() as u64),
        ..Default::default()
    };
    let seeded_thread = Thread::new(vec![op.clone()]);
    store
        .save_thread("g", 750, &seeded_thread)
        .expect("save seeded thread");
    let orig_path = store
        .thread_dir("g", 1_710_750_000, 750)
        .join("1710750001.png");
    store
        .write_media_file(&orig_path, &png_bytes)
        .expect("write test png");

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/750");
    send_thread_loaded(&mut shell, false, tab_id, "g", 750, seeded_thread);
    shell.run_headless_frame(&ctx, frame_input());

    // 1. Copy post text -> open Quick Reply -> press Ctrl+v while comment TextEdit is focused
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::CopyPostText),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::Open),
    );
    shell.run_headless_frame(&ctx, frame_input());

    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::V,
        egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());
    let comment_after_text_paste = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().comment.clone())
        .unwrap_or_default();
    assert!(
        comment_after_text_paste.contains("Copied text from OP"),
        "Ctrl+v with text on clipboard must paste text into comment editor, got: {comment_after_text_paste:?}"
    );

    // 2. Copy post media (RGBA image) -> clear ChanCore's internal shortcut cache so BrowserShell's
    //    ClipboardReadRequest(Text -> Image) pipeline runs -> press Ctrl+v while focused!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::CopyPostMedia),
    );
    shell
        .router_mut()
        .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin mut")
        .last_clipboard_payload = None;

    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::V,
        egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    let out_attached = shell.run_headless_frame(&ctx, frame_input());

    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.draft().clipboard_image_png.is_some()),
        "Ctrl+v while comment editor is focused must attach PNG image via ClipboardReadRequest when clipboard holds an image"
    );
    assert!(contains_rendered_substr(
        &out_attached,
        "Attached image from clipboard"
    ));

    // 3. Switch to Preview mode (Ctrl+p) -> renders clipboard.png label and preview thumbnail texture
    let out_preview = press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::P,
        egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    assert!(contains_rendered_substr(&out_preview, "clipboard.png"));
    assert!(
        ctx.data(|d| d
            .get_temp::<egui::Rect>(egui::Id::unique(("chan_egui_qr_preview_thumb_rect", tab_id)))
            .is_some()),
        "Preview mode with attached clipboard PNG must render a thumbnail image"
    );

    // 4. Click Clear Attachment ('✕' in file row) -> clears clipboard_image_png and file_path
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(tab_id, QuickReplyMessage::ClearAttachment),
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.draft().clipboard_image_png.is_none() && s.draft().file_path.is_none()),
        "Clearing attachment must reset clipboard_image_png and file_path"
    );
}

#[test]
fn test_interactive_two_layer_captcha_slider_mouse_drag_arrow_nudging_and_submission() {
    use scry_plugin_chan::model::api::{CaptchaChallenge, PostSubmissionOutcome};
    use scry_plugin_chan::model::archive_store::ArchiveStore;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_two_layer_captcha_slider_and_submit");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/810");
    send_thread_loaded(
        &mut shell,
        false,
        tab_id,
        "g",
        810,
        Thread {
            posts: vec![Post {
                no: 810,
                resto: 0,
                time: 1_710_810_000,
                com: Some("OP 810".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::Open),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::CommentChanged(">>810\nTesting interactive slider".to_string()),
        ),
    );
    shell.run_headless_frame(&ctx, frame_input());

    let fg_png = make_solid_png_bytes(220, 80, [20, 20, 20, 180]);
    let bg_png = make_solid_png_bytes(300, 80, [220, 220, 220, 255]);
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::CaptchaLoaded {
                tab_id,
                result: Ok(CaptchaChallenge {
                    challenge: "slider_chal_810".to_string(),
                    ttl: 120,
                    cd: 3,
                    img_width: 220,
                    img_height: 80,
                    bg_width: 300,
                    img_png_bytes: fg_png,
                    bg_png_bytes: Some(bg_png),
                    ..Default::default()
                }),
            },
        ),
    );
    let out_cap = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_cap, "Slide:"),
        "Legacy 2-layer CAPTCHA must render Slide control; got: {:?}",
        rendered_texts(&out_cap)
    );

    // ChanCore requests focus on CaptchaAnswer when legacy 2-layer challenge loads
    let answer_id = scry_plugin_chan::egui_view::egui_plugin_input_id(
        &scry_runtime::PluginInputRole::CaptchaAnswer,
    );
    assert!(
        ctx.memory(|m| m.has_focus(answer_id)),
        "CaptchaLoaded on 2-layer CAPTCHA must focus CaptchaAnswer TextEdit"
    );

    // Mouse drag across the multi-layer egui::Painter puzzle canvas -> aligns captcha_slider_offset
    let puzzle_rect: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::unique(("chan_egui_qr_captcha_puzzle_rect", tab_id))))
        .expect("2-layer CAPTCHA must record painted puzzle_rect");
    let start_pos = puzzle_rect.center();
    let drag_pos = start_pos + egui::vec2(28.0, 0.0);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(start_pos),
                egui::Event::PointerButton {
                    pos: start_pos,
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
            events: vec![egui::Event::PointerMoved(drag_pos)],
            ..Default::default()
        },
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerButton {
                pos: drag_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());

    let dragged_offset = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().captcha_slider_offset)
        .unwrap_or(0.0);
    assert!(
        (dragged_offset - 28.0).abs() < 1.0,
        "Mouse dragging puzzle canvas by +28px must update captcha_slider_offset to ~28.0, got {dragged_offset}"
    );

    // Focus the puzzle canvas via Shift+Tab cycling from CaptchaAnswer (or Tab cycling) and nudge with ArrowRight & Shift+ArrowRight
    let solver_id = scry_plugin_chan::egui_view::egui_plugin_input_id(
        &scry_runtime::PluginInputRole::CaptchaChallenge,
    );
    ctx.memory_mut(|m| m.request_focus(solver_id));
    shell.run_headless_frame(&ctx, frame_input());

    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::ArrowRight,
        egui::Modifiers::NONE,
    );
    let after_arrow = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().captcha_slider_offset)
        .unwrap_or(0.0);
    assert!(
        after_arrow > dragged_offset,
        "ArrowRight when CAPTCHA puzzle is focused must nudge offset right ({after_arrow} > {dragged_offset})"
    );

    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::ArrowRight,
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    let after_shift_arrow = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().captcha_slider_offset)
        .unwrap_or(0.0);
    assert!(
        after_shift_arrow > after_arrow,
        "Shift+ArrowRight when CAPTCHA puzzle is focused must nudge offset right ({after_shift_arrow} > {after_arrow})"
    );

    // Tab forward from puzzle -> slider -> CaptchaAnswer TextEdit, type solution, and submit
    press_key(&mut shell, &ctx, screen, egui::Key::Tab, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, frame_input());
    press_key(&mut shell, &ctx, screen, egui::Key::Tab, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, frame_input());
    assert!(
        ctx.memory(|m| m.has_focus(answer_id)),
        "Tab cycling from puzzle -> slider -> answer must land on CaptchaAnswer TextEdit"
    );

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Text("WXYZ".to_string())],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.draft().captcha_response.as_str()),
        Some("WXYZ")
    );

    // Complete submission -> records post #811 as (You) in TabSession & ArchiveStore and closes unpinned QuickReply
    let storage_dir = shell
        .router()
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin")
        .settings
        .storage_directory
        .clone();
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::PostSubmitted {
                tab_id,
                is_new_thread: false,
                password: "del_secret_810".to_string(),
                subject: String::new(),
                comment: ">>810\nTesting interactive slider".to_string(),
                result: Ok(PostSubmissionOutcome {
                    board: "g".to_string(),
                    thread_no: 810,
                    post_no: 811,
                    set_cookies: Vec::new(),
                }),
            },
        ),
    );
    shell.run_headless_frame(&ctx, frame_input());

    assert!(
        !shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY),
        "Unpinned QuickReplyPanel must close after successful PostSubmitted"
    );
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.is_you_post(811)),
        "Submitted post #811 must be tracked as (You) in TabSession"
    );
    let store = ArchiveStore::new(&storage_dir);
    let mut persisted_pwd: Option<String> = None;
    for _ in 0..50 {
        if let Some(pwd) = store.get_user_posts_for_thread("g", 810).get(&811).cloned() {
            persisted_pwd = Some(pwd);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(persisted_pwd.as_deref(), Some("del_secret_810"));
}

#[test]
fn test_multi_task_captcha_wizard_and_private_tab_texture_eviction() {
    use scry_core::ShellCommand;
    use scry_plugin_chan::model::api::posting::CaptchaTask;
    use scry_plugin_chan::model::api::CaptchaChallenge;

    let (sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_multitask_captcha_private_eviction");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    // Open a PrivateTab and navigate to /g/thread/920
    shell.execute_shell_command(None, ShellCommand::NewPrivateTab);
    let priv_tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/920");
    assert!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&priv_tab_id))
            .is_some_and(|n| n.is_private),
        "Active tab must be a PrivateTab"
    );

    send_thread_loaded(
        &mut shell,
        true,
        priv_tab_id,
        "g",
        920,
        Thread {
            posts: vec![Post {
                no: 920,
                resto: 0,
                time: 1_710_920_000,
                com: Some("Private OP".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::Open),
    );

    let tile_png = make_solid_png_bytes(48, 48, [120, 60, 200, 255]);
    let challenge = CaptchaChallenge {
        challenge: "priv_multitask_920".to_string(),
        ttl: 120,
        cd: 3,
        tasks: vec![
            CaptchaTask {
                prompt_text: "Select matching shape 1".to_string(),
                prompt_images_png: vec![tile_png.clone()],
                title_image_png: None,
                items_png: vec![
                    tile_png.clone(),
                    tile_png.clone(),
                    tile_png.clone(),
                    tile_png.clone(),
                ],
            },
            CaptchaTask {
                prompt_text: "Select matching shape 2".to_string(),
                prompt_images_png: Vec::new(),
                title_image_png: Some(tile_png.clone()),
                items_png: vec![tile_png.clone(), tile_png.clone(), tile_png],
            },
        ],
        ..Default::default()
    };
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            priv_tab_id,
            QuickReplyMessage::CaptchaLoaded {
                tab_id: priv_tab_id,
                result: Ok(challenge),
            },
        ),
    );
    let out_step1 = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_step1, "Step 1/2"));
    assert!(contains_rendered_substr(
        &out_step1,
        "Select matching shape 1"
    ));

    // Verify CAPTCHA textures were loaded in RAM into egui's TextureManager with ZERO disk files written for /g/920
    let has_captcha_tex_before: bool = ctx
        .tex_manager()
        .read()
        .allocated()
        .any(|(_, meta)| meta.name.contains("chan_qr_captcha_"));
    assert!(
        has_captcha_tex_before,
        "Multi-task CAPTCHA images must be uploaded to egui TextureManager in RAM"
    );
    let g_archive_dir = sandbox.path().join("data/plugins/chan/g");
    assert!(
        !g_archive_dir.exists(),
        "PrivateTab CAPTCHA loading must never write files to disk"
    );

    // Step 1/2: press '2' -> selects item index 1 and advances wizard to Step 2/2
    let out_step2 = press_key(&mut shell, &ctx, screen, egui::Key::Num2, egui::Modifiers::NONE);
    assert!(contains_rendered_substr(&out_step2, "Step 2/2"));
    assert!(contains_rendered_substr(
        &out_step2,
        "Select matching shape 2"
    ));

    // Step 2/2: press ArrowRight twice -> focused_captcha_item_idx == 2, then press Space -> completes "12"
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::ArrowRight,
        egui::Modifiers::NONE,
    );
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::ArrowRight,
        egui::Modifiers::NONE,
    );
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::Space,
        egui::Modifiers::NONE,
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(priv_tab_id))
            .map(|s| (s.draft().captcha_response.clone(), s.draft().is_captcha_complete())),
        Some(("12".to_string(), true))
    );

    // Close the PrivateTab -> cached CAPTCHA TextureHandles must drop and purge from egui TextureManager!
    shell.execute_shell_command(None, ShellCommand::CloseActiveTab);
    shell.run_headless_frame(&ctx, frame_input());

    let has_captcha_tex_after: bool = ctx
        .tex_manager()
        .read()
        .allocated()
        .any(|(_, meta)| meta.name.contains("chan_qr_captcha_"));
    assert!(
        !has_captcha_tex_after,
        "Closing PrivateTab must purge all cached CAPTCHA TextureHandles from egui TextureManager"
    );
}

#[test]
fn test_post_card_inline_delete_confirmation_bar_buttons_toggle_and_shortcuts() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_post_card_inline_delete_confirm");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/980");
    let posts = vec![
        Post {
            no: 980,
            resto: 0,
            time: 1_710_980_000,
            com: Some("OP 980".to_string()),
            ..Default::default()
        },
        Post {
            no: 995,
            resto: 980,
            time: 1_710_980_005,
            tim: Some(1_710_980_005),
            filename: Some("evidence".to_string()),
            ext: Some(".png".to_string()),
            w: Some(400),
            h: Some(300),
            tn_w: Some(125),
            tn_h: Some(94),
            fsize: Some(42_000),
            com: Some("My reply with image".to_string()),
            ..Default::default()
        },
        Post {
            no: 996,
            resto: 980,
            time: 1_710_980_006,
            com: Some("Second reply for full delete".to_string()),
            ..Default::default()
        },
    ];
    send_thread_loaded(&mut shell, false, tab_id, "g", 980, Thread::new(posts));
    shell.run_headless_frame(&ctx, frame_input());

    // Focus post #981 (j); pressing Shift+D before marking (You) must NOT open delete_confirm
    press_key(&mut shell, &ctx, screen, egui::Key::J, egui::Modifiers::NONE);
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::D,
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.delete_confirm().is_none()),
        "DeleteSelectedPost must ignore non-(You) posts"
    );

    // Mark post #981 as (You) via Shift+Y, then open inline delete confirmation via Shift+D
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::Y,
        egui::Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        },
    );
    let out_del_open = press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::D,
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );

    assert!(
        contains_rendered_substr(&out_del_open, "Delete #995?"),
        "Inline delete confirmation bar must render inside PostCard #995; got: {:?}",
        rendered_texts(&out_del_open)
    );
    assert!(contains_rendered_substr(&out_del_open, "Image only"));
    assert!(contains_rendered_substr(&out_del_open, "File Only"));
    assert!(contains_rendered_substr(&out_del_open, "Delete Post"));
    assert!(contains_rendered_substr(&out_del_open, "Cancel"));

    // ConfirmationSecret input must receive focus automatically
    let secret_id = scry_plugin_chan::egui_view::egui_plugin_input_id(
        &scry_runtime::PluginInputRole::ConfirmationSecret,
    );
    assert!(
        ctx.memory(|m| m.has_focus(secret_id)),
        "Opening inline delete bar must focus ConfirmationSecret password input"
    );

    // Escape shortcut dismisses delete confirmation bar
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::Escape,
        egui::Modifiers::NONE,
    );
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.delete_confirm().is_none()),
        "Escape must dismiss active delete_confirm bar"
    );

    // Re-open via Shift+D, click Cancel button in UI -> dismisses delete_confirm
    let out_reopen1 = press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::D,
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    let cancel_pos = find_text_center(&out_reopen1, "Cancel").expect("Cancel button in delete bar");
    click_at(&mut shell, &ctx, screen, cancel_pos);
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.delete_confirm().is_none()),
        "Clicking Cancel must dismiss active delete_confirm bar"
    );

    // Re-open via Shift+D, test wrong password error, then override password + toggle "Image only"
    let _out_reopen2 = press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::D,
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    // First test wrong password error feedback in the inline confirmation bar
    scry_egui::focus_and_select_all_text_edit(&ctx, secret_id, 256);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Text("wrong".to_string())],
            ..Default::default()
        },
    );
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::Enter,
        egui::Modifiers::NONE,
    );
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.run_headless_frame(&ctx, frame_input());
        if shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.delete_confirm())
            .and_then(|c| c.error.as_ref())
            .is_some()
        {
            break;
        }
    }
    let out_err = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_err, "Password incorrect"),
        "Failed deletion must display inline error inside PostCard delete bar"
    );

    // Now override password with valid secret, toggle "Image only", and click "🗑 Delete File"
    scry_egui::focus_and_select_all_text_edit(&ctx, secret_id, 256);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Text("override_pwd_981".to_string())],
            ..Default::default()
        },
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.delete_confirm())
            .map(|c| c.password.as_str()),
        Some("override_pwd_981")
    );

    let img_only_pos =
        find_text_center(&out_err, "Image only").expect("Image only checkbox in delete bar");
    let out_after_toggle = click_at(&mut shell, &ctx, screen, img_only_pos);
    assert!(
        contains_rendered_substr(&out_after_toggle, "🗑 Delete File"),
        "Checking 'Image only' must switch primary button label to '🗑 Delete File'"
    );
    let confirm_pos = find_text_center(&out_after_toggle, "🗑 Delete File")
        .expect("Confirm delete button in delete bar");
    // Press + release on "🗑 Delete File" -> dispatches ConfirmDelete { image_only: true } (sets is_deleting = true before async task drains)
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(confirm_pos),
                egui::Event::PointerButton {
                    pos: confirm_pos,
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
            events: vec![egui::Event::PointerButton {
                pos: confirm_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );

    // Apply image-only completion on #995 and verify filedeleted = Some(1) while deleted remains None
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::DeleteCompleted {
                tab_id,
                board_code: "g".to_string(),
                post_no: 995,
                image_only: true,
                result: Ok(()),
            },
        ),
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.thread_data())
            .and_then(|td| td.posts.iter().find(|p| p.no == 995))
            .and_then(|p| p.filedeleted),
        Some(1),
        "Image-only deletion via 'Image only' toggle must mark post #995 filedeleted = Some(1)"
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.thread_data())
            .and_then(|td| td.posts.iter().find(|p| p.no == 995))
            .and_then(|p| p.deleted),
        None,
        "Image-only deletion must NOT mark post.deleted"
    );

    // Re-open delete bar on #996 via PostCard '🗑' header button and press Enter shortcut -> full post deletion
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(&ctx, frame_input());
    send_thread_loaded(
        &mut shell,
        false,
        tab_id,
        "g",
        980,
        Thread {
            posts: vec![
                Post {
                    no: 980,
                    resto: 0,
                    time: 1_710_980_000,
                    com: Some("OP 980".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 996,
                    resto: 980,
                    time: 1_710_980_006,
                    com: Some("Second reply for full delete".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::TogglePostYou(996)),
    );
    let out_before_full = shell.run_headless_frame(&ctx, frame_input());
    // Find the Trash SVG icon button rendered in #996's header
    let trash_tex_id = scry_egui::icons::icon_texture(&ctx, scry_core::IconId::Trash, 11.0)
        .expect("trash icon texture")
        .id();
    let trash_pos = {
        fn find_mesh_center(
            shape: &egui::epaint::Shape,
            tex: egui::TextureId,
        ) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Mesh(m) if m.texture_id == tex => {
                    Some(m.calc_bounds().center())
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| find_mesh_center(s, tex)),
                _ => None,
            }
        }
        out_before_full
            .shapes
            .iter()
            .find_map(|c| find_mesh_center(&c.shape, trash_tex_id))
            .expect("PostCard Trash SVG header button on #996")
    };
    click_at(&mut shell, &ctx, screen, trash_pos);
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .is_some_and(|s| s.delete_confirm().is_some_and(|c| c.post_no == 996)),
        "Clicking PostCard '🗑' header icon must open inline delete confirmation bar for #996"
    );
    // Enter valid password and press Enter shortcut -> dispatches ConfirmDelete { image_only: false }
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::Text("valid_del_996".to_string())],
            ..Default::default()
        },
    );
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::Enter,
        egui::Modifiers::NONE,
    );
    // Settle any fixture refresh, then apply full-post DeleteCompleted and verify ghost post + Deleted badge
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(&ctx, frame_input());
    send_thread_loaded(
        &mut shell,
        false,
        tab_id,
        "g",
        980,
        Thread {
            posts: vec![
                Post {
                    no: 980,
                    resto: 0,
                    time: 1_710_980_000,
                    com: Some("OP 980".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 996,
                    resto: 980,
                    time: 1_710_980_006,
                    com: Some("Second reply for full delete".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::DeleteCompleted {
                tab_id,
                board_code: "g".to_string(),
                post_no: 996,
                image_only: false,
                result: Ok(()),
            },
        ),
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.thread_data())
            .and_then(|td| td.posts.iter().find(|p| p.no == 996))
            .and_then(|p| p.deleted),
        Some(1)
    );
    let out_deleted = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_deleted, "Deleted"),
        "Deleted ghost post #996 must remain visible with Deleted badge"
    );
}

#[test]
fn test_quick_reply_trilinear_mipmap_textures_and_custom_site_signin_label() {
    use scry_plugin_chan::model::api::CaptchaChallenge;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_mipmaps_and_custom_signin");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    // Configure custom ChanSite sys_base
    for msg in [
        SettingsMessage::SiteSysBaseChanged("https://sys.customboard.example".to_string()),
        SettingsMessage::SaveSiteConfig,
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/750");
    send_thread_loaded(
        &mut shell,
        false,
        tab_id,
        "g",
        750,
        Thread {
            posts: vec![Post {
                no: 750,
                resto: 0,
                com: Some("OP 750".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());

    // Open Quick Reply (`q`), attach clipboard PNG + CAPTCHA, then trigger email verification error
    press_key(&mut shell, &ctx, screen, egui::Key::Q, egui::Modifiers::NONE);
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::ClipboardPngPicked(make_solid_png_bytes(8, 8, [40, 180, 90, 255])),
        ),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(tab_id, QuickReplyMessage::SetPreviewMode(true)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::CaptchaLoaded {
                tab_id,
                result: Ok(CaptchaChallenge {
                    challenge: "chal_mipmap_check".to_string(),
                    ttl: 120,
                    cd: 5,
                    img_width: 180,
                    img_height: 60,
                    img_png_bytes: make_solid_png_bytes(180, 60, [20, 20, 20, 255]),
                    bg_width: 260,
                    bg_png_bytes: Some(make_solid_png_bytes(260, 60, [220, 220, 220, 255])),
                    ..Default::default()
                }),
            },
        ),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::PostSubmitted {
                tab_id,
                is_new_thread: false,
                password: "pw".to_string(),
                subject: String::new(),
                comment: ">>750".to_string(),
                result: Err(
                    "Posting from this IP range requires you to verify your email address."
                        .to_string(),
                ),
            },
        ),
    );

    let out = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        !contains_rendered_substr(&out, "Verify Email")
            && !contains_rendered_substr(&out, "Paste Cookie")
            && !contains_rendered_substr(&out, "Paste 4chan_pass"),
        "Quick Reply must not render Verify Email or Paste Cookie buttons, got texts: {:?}",
        rendered_texts(&out)
    );
    assert!(
        contains_rendered_substr(&out, "🔐 Auth Settings"),
        "Quick Reply email verification error must direct the user to Auth Settings, got texts: {:?}",
        rendered_texts(&out)
    );

    // Inspect allocated `chan_qr_` textures in `ctx.tex_manager()` for trilinear mipmapping
    let expected_opts = scry_egui::trilinear_mipmap_texture_options();
    {
        let tex_mgr = ctx.tex_manager();
        let reader = tex_mgr.read();
        let qr_textures: Vec<_> = reader
            .allocated()
            .filter(|(_, meta)| meta.name.starts_with("chan_qr_"))
            .collect();
        assert!(
            qr_textures.len() >= 3,
            "Expected clipboard preview + fg + bg CAPTCHA textures allocated (got {})",
            qr_textures.len()
        );
        for (_, meta) in qr_textures {
            assert_eq!(
                meta.options, expected_opts,
                "QuickReply texture '{}' must use trilinear_mipmap_texture_options()",
                meta.name
            );
        }
    }

    // Clicking `🔐 Auth Settings` opens the `chan:auth` Settings section where custom `signin_url()` is rendered
    let auth_settings_pos =
        find_text_center(&out, "🔐 Auth Settings").expect("🔐 Auth Settings button");
    let out_settings = click_at(&mut shell, &ctx, screen, auth_settings_pos);
    assert!(
        contains_rendered_substr(&out_settings, "Open sys.customboard.example/signin"),
        "Auth Settings sign-in button must derive host from ChanSite::signin_url(), got texts: {:?}",
        rendered_texts(&out_settings)
    );
    assert!(
        !contains_rendered_substr(&out_settings, "sys.4chan.org/signin"),
        "Auth Settings sign-in button must not hardcode sys.4chan.org/signin when ChanSite is customized"
    );
}

#[test]
fn test_multi_viewport_keyboard_routing_secondary_window_settings_and_detached_quick_reply() {
    use scry_core::ShellCommand;
    use scry_plugin_chan::model::command::ChanCommand;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_multi_viewport_key_routing");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let primary_wid = shell.workspace().focused_id().expect("primary wid");
    let op_tim = 1_710_770_000_111_u64;
    let store = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .maintenance()
        .archive()
        .clone();
    let op_time = 1_710_770_000_u64;
    let thread_dir = store.thread_dir("g", op_time, 770);
    store
        .write_media_file(
            &thread_dir.join(format!("{op_tim}.png")),
            &make_solid_png_bytes(16, 16, [200, 80, 40, 255]),
        )
        .expect("write media");
    let thread = Thread {
        posts: vec![Post {
            no: 770,
            resto: 0,
            time: op_time,
            com: Some("OP 770".to_string()),
            tim: Some(op_tim),
            filename: Some("clip".to_string()),
            ext: Some(".png".to_string()),
            fsize: Some(1024),
            w: Some(16),
            h: Some(16),
            tn_w: Some(16),
            tn_h: Some(16),
            ..Default::default()
        }],
        ..Default::default()
    };
    store.save_thread("g", 770, &thread).expect("save thread");
    let g_tid = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/770");
    send_thread_loaded(&mut shell, false, g_tid, "g", 770, thread);
    shell.run_headless_frame(&ctx, frame_input());

    // Copy post media to populate clipboard with an RGBA image, then open & detach QuickReply for g_tid
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::CopyPostMedia),
    );
    shell
        .router_mut()
        .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan mut")
        .last_clipboard_payload = None;

    press_key(&mut shell, &ctx, screen, egui::Key::Q, egui::Modifiers::NONE);
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::D,
        egui::Modifiers {
            alt: true,
            ..Default::default()
        },
    );
    let panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, g_tid);
    let panel_vp = scry_egui::panel_viewport_id(&panel_id);
    assert!(
        shell
            .plugin_header_context(CHAN_PLUGIN_ID)
            .is_panel_detached(QUICK_REPLY_PANEL_KEY)
    );

    // Switch primary_wid to a different tab (`/a/`) so g_tid is NOT the active tab in primary_wid!
    let a_tid = open_url_and_settle(&mut shell, &ctx, screen, "/a/");
    assert_ne!(a_tid, g_tid);

    // Open a secondary BrowserShell window (`sec_wid`)
    shell.execute_shell_command(Some(primary_wid), ShellCommand::NewWindow);
    let sec_wid = shell.workspace().focused_id().expect("sec wid");
    assert_ne!(sec_wid, primary_wid);
    let sec_vp = shell.viewport_id_for_window(sec_wid);

    // 1. Focus primary_wid via WindowFocused(true) on ROOT, then focus sec_wid via WindowFocused(true) on sec_vp!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: egui::ViewportId::ROOT,
            screen_rect: Some(screen),
            events: vec![egui::Event::WindowFocused(true)],
            ..Default::default()
        },
    );
    assert_eq!(shell.workspace().focused_id(), Some(primary_wid));

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: sec_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::WindowFocused(true)],
            ..Default::default()
        },
    );
    assert_eq!(shell.workspace().focused_id(), Some(sec_wid));

    // Focus primary_wid again, then send Ctrl+t with `viewport_id: sec_vp` -> adds tab in `sec_wid`, NOT `primary_wid`!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: egui::ViewportId::ROOT,
            screen_rect: Some(screen),
            events: vec![egui::Event::WindowFocused(true)],
            ..Default::default()
        },
    );
    let primary_tab_count_before = shell
        .workspace()
        .window(primary_wid)
        .expect("primary")
        .tab_tree()
        .nodes
        .len();
    let sec_tab_count_before = shell
        .workspace()
        .window(sec_wid)
        .expect("sec")
        .tab_tree()
        .nodes
        .len();

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: sec_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::T,
                physical_key: Some(egui::Key::T),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    assert_eq!(shell.workspace().focused_id(), Some(sec_wid));
    assert_eq!(
        shell
            .workspace()
            .window(primary_wid)
            .expect("primary")
            .tab_tree()
            .nodes
            .len(),
        primary_tab_count_before
    );
    assert_eq!(
        shell
            .workspace()
            .window(sec_wid)
            .expect("sec")
            .tab_tree()
            .nodes
            .len(),
        sec_tab_count_before + 1
    );

    // 2. SettingsWindow viewport: background tab shortcuts (Ctrl+t, x) must NOT fire, and Escape closes SettingsWindow!
    scry_egui::unfocus_all(&ctx);
    shell.open_settings(Some("appearance"));
    assert!(shell.settings().is_window_open());
    let settings_vp = BrowserShell::settings_viewport_id();
    let sec_tabs_with_settings = shell
        .workspace()
        .window(sec_wid)
        .expect("sec")
        .tab_tree()
        .nodes
        .len();

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: settings_vp,
            screen_rect: Some(screen),
            events: vec![
                egui::Event::Key {
                    key: egui::Key::T,
                    physical_key: Some(egui::Key::T),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        ctrl: true,
                        ..Default::default()
                    },
                },
                egui::Event::Key {
                    key: egui::Key::X,
                    physical_key: Some(egui::Key::X),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    assert!(shell.settings().is_window_open());
    assert_eq!(
        shell
            .workspace()
            .window(sec_wid)
            .expect("sec")
            .tab_tree()
            .nodes
            .len(),
        sec_tabs_with_settings,
        "Keys pressed inside SettingsWindow must never trigger background browser tab shortcuts"
    );

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: settings_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert!(
        !shell.settings().is_window_open(),
        "Escape inside SettingsWindow must close SettingsWindow"
    );
    assert!(
        shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY),
        "Closing SettingsWindow via Escape must leave detached QuickReplyPanel open"
    );

    // 3. Detached QuickReplyPanel (`panel_vp` for `g_tid`) while `sec_wid` is focused and `primary_wid` is on `a_tid`:
    //    - Ctrl+v attaches clipboard PNG onto `g_tid`
    //    - Tab cycles focus without firing background tab commands
    //    - Ctrl+Enter submits `g_tid`'s draft
    //    - Alt+d docks `panel_id`, and Escape closes `panel_id`!
    scry_egui::unfocus_all(&ctx);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: panel_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::V,
                physical_key: Some(egui::Key::V),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(g_tid))
            .is_some_and(|s| s.draft().clipboard_image_png.is_some()),
        "Ctrl+v inside detached QuickReplyPanel must attach clipboard image onto owning g_tid"
    );

    // Tab focus cycle inside detached panel
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: panel_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: Some(egui::Key::Tab),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert!(
        ctx.memory(|m| m.focused().is_some()),
        "Tab inside detached QuickReplyPanel must cycle widget focus"
    );

    // Ctrl+Enter submits g_tid's draft end-to-end via FixtureTransport -> records (You) post on thread #770!
    assert!(store.get_user_posts_for_thread("g", 770).is_empty());
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(g_tid, QuickReplyMessage::ToggleKeepOpen),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            g_tid,
            QuickReplyMessage::CommentChanged("Detached submit test".to_string()),
        ),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            g_tid,
            QuickReplyMessage::CaptchaLoaded {
                tab_id: g_tid,
                result: Ok(scry_plugin_chan::model::api::CaptchaChallenge {
                    challenge: "noop".to_string(),
                    ..Default::default()
                }),
            },
        ),
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: panel_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    for _ in 0..8 {
        if !store.get_user_posts_for_thread("g", 770).is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        !store.get_user_posts_for_thread("g", 770).is_empty(),
        "Ctrl+Enter inside detached QuickReplyPanel must submit g_tid's draft onto thread #770"
    );

    // Alt+d inside detached QuickReplyPanel toggles detach off (docks back into browser window)
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: panel_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::D,
                physical_key: Some(egui::Key::D),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    alt: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    assert!(
        !shell
            .settings()
            .dockable_panels
            .get("chan:quick_reply")
            .is_some_and(|p| p.detached),
        "Alt+d inside detached QuickReplyPanel must dock the panel back"
    );

    // Re-detach panel_id and press Escape (while input unfocused) inside panel_vp -> closes panel_id!
    shell.handle_dockable_panel_ui_action(
        Some(primary_wid),
        &panel_id,
        scry_egui::DockablePanelUiAction::ToggleDetach,
    );
    assert!(shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY));
    scry_egui::unfocus_all(&ctx);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: panel_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert!(
        !shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY),
        "Escape inside detached QuickReplyPanel (when input unfocused) must close that panel"
    );
}

#[test]
fn test_quick_reply_detached_panel_declares_post_window_instance_and_scry_chan_class() {
    let sandbox = TestSandbox::new("egui_qr_wm_class");
    let profile =
        ShellProfile::sandboxed("scry-chan", "scry-chan", true, &sandbox).with_toolkit_id("egui");
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    let mut tree: TabTree<PluginRoute> = TabTree::new();
    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let mut shell = BrowserShell::new_with_tree(profile, router, tree);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    shell.run_headless_frame(&ctx, frame_input());

    let tid = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/901");
    send_thread_loaded(
        &mut shell,
        false,
        tid,
        "g",
        901,
        Thread {
            posts: vec![Post {
                no: 901,
                resto: 0,
                sub: Some("WM Class Thread".to_string()),
                com: Some("Testing detached WM_CLASS instance".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());

    assert_eq!(shell.settings().profile().app_id, "scry-chan");
    assert_eq!(
        shell.panel_meta(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, Some(tid)),
        None,
        "Closed Quick Reply must not report open panel metadata"
    );

    press_key(&mut shell, &ctx, screen, egui::Key::Q, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, frame_input());

    let meta = shell
        .panel_meta(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, Some(tid))
        .expect("Opened Quick Reply must return EguiPanelMeta");
    assert_eq!(
        meta.window_instance.as_deref(),
        Some("post"),
        "Quick Reply panel metadata must request X11 WM_CLASS instance 'post'"
    );
    assert_eq!(
        scry_egui::format_wm_class_bytes(
            meta.window_instance.as_deref().unwrap_or(QUICK_REPLY_PANEL_KEY),
            &shell.settings().profile().app_id,
        ),
        b"post\0scry-chan\0"
    );
    assert_eq!(
        scry_egui::format_wm_class_bytes("settings", &shell.settings().profile().app_id),
        b"settings\0scry-chan\0"
    );
}

#[test]
fn test_egui_quoting_posts_inserts_at_cursor_position_not_at_end() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_quote_at_cursor_position");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/7500");
    let posts = vec![
        Post {
            no: 7500,
            resto: 0,
            sub: Some("Cursor Quote Thread".to_string()),
            com: Some("OP 7500".to_string()),
            ..Default::default()
        },
        Post {
            no: 7501,
            resto: 7500,
            com: Some("Reply 7501".to_string()),
            ..Default::default()
        },
        Post {
            no: 7502,
            resto: 7500,
            com: Some("Reply 7502".to_string()),
            ..Default::default()
        },
    ];
    send_thread_loaded(&mut shell, false, tab_id, "g", 7500, Thread::new(posts));
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::Open),
    );
    shell.run_headless_frame(&ctx, raw());
    shell.run_headless_frame(&ctx, raw());

    // Enter two lines `"First line\nSecond line"` in the focused Quick Reply comment editor
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::Text("First line".to_string()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: Some(egui::Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Text("Second line".to_string()),
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, raw());

    // Move cursor to the start of `"Second line"` (`Home` on line 2 = byte 11)
    press_key(&mut shell, &ctx, screen, egui::Key::Home, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, raw());

    // Click `#7501` in the post stream -> must insert `>>7501\n` between `"First line\n"` and `"Second line"`!
    let num_7501_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_number_id(Some(tab_id), 7501, false),
    )
    .expect("#7501 post number rect");
    click_at(&mut shell, &ctx, screen, num_7501_rect.center());
    shell.run_headless_frame(&ctx, raw());

    let draft_mid = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().comment.clone())
        .unwrap_or_default();
    assert_eq!(
        draft_mid, "First line\n>>7501\nSecond line",
        "Clicking #7501 with cursor at start of line 2 must insert at cursor, not at end"
    );

    // Typing immediately after quoting must continue at the cursor position right after `>>7501\n`!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::Text("Middle reply".to_string()),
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
    shell.run_headless_frame(&ctx, raw());

    // Move cursor to very beginning of document (3x ArrowUp + Home -> byte 0) and click `#7502`!
    for _ in 0..4 {
        press_key(&mut shell, &ctx, screen, egui::Key::ArrowUp, egui::Modifiers::NONE);
    }
    press_key(&mut shell, &ctx, screen, egui::Key::Home, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, raw());

    let num_7502_rect = scry_egui::card_rect_by_id(
        &ctx,
        scry_plugin_chan::egui_view::egui_post_number_id(Some(tab_id), 7502, false),
    )
    .expect("#7502 post number rect");
    click_at(&mut shell, &ctx, screen, num_7502_rect.center());
    shell.run_headless_frame(&ctx, raw());

    let draft_top = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft().comment.clone())
        .unwrap_or_default();
    assert_eq!(
        draft_top,
        ">>7502\nFirst line\n>>7501\nMiddle reply\nSecond line",
        "Clicking #7502 with cursor at document start must insert at byte 0, not at end"
    );
}

#[test]
fn test_egui_quick_reply_min_dimensions_narrow_wrapping_and_dismissible_notifications() {
    use scry_plugin_chan::core::{QUICK_REPLY_MIN_HEIGHT, QUICK_REPLY_MIN_WIDTH};
    use scry_plugin_chan::model::api::PostSubmissionOutcome;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_min_size_wrap_dismiss");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/7600");
    send_thread_loaded(
        &mut shell,
        false,
        tab_id,
        "g",
        7600,
        Thread::new(vec![Post {
            no: 7600,
            resto: 0,
            sub: Some("QR Layout Test".to_string()),
            com: Some("OP".to_string()),
            ..Default::default()
        }]),
    );
    shell.run_headless_frame(&ctx, raw());

    // Open Quick Reply with Keep Open ON, detach into standalone viewport, and verify min dimensions!
    press_key(&mut shell, &ctx, screen, egui::Key::Q, egui::Modifiers::NONE);
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(tab_id, QuickReplyMessage::ToggleKeepOpen),
    );
    press_key(
        &mut shell,
        &ctx,
        screen,
        egui::Key::D,
        egui::Modifiers {
            alt: true,
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, raw());

    let meta = shell
        .panel_meta(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, Some(tab_id))
        .expect("Quick Reply panel_meta");
    assert_eq!(meta.min_width, QUICK_REPLY_MIN_WIDTH);
    assert_eq!(meta.min_height, QUICK_REPLY_MIN_HEIGHT);

    let panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_id);
    let panel_vp = scry_egui::panel_viewport_id(&panel_id);

    // Populate both `status_info` ("✓ Post #7699 submitted!") and an Email Verification `status_error`
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::PostSubmitted {
                tab_id,
                is_new_thread: false,
                password: "pw".to_string(),
                subject: String::new(),
                comment: "Test reply".to_string(),
                result: Ok(PostSubmissionOutcome {
                    board: "g".to_string(),
                    post_no: 7699,
                    thread_no: 7600,
                    set_cookies: Vec::new(),
                }),
            },
        ),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::PostSubmitted {
                tab_id,
                is_new_thread: false,
                password: "pw".to_string(),
                subject: String::new(),
                comment: "Blocked attempt".to_string(),
                result: Err(
                    "Verification required: please verify your email via sys.4chan.org/signin"
                        .to_string(),
                ),
            },
        ),
    );

    // Render detached Quick Reply at a tight 240x240 viewport inner_rect -> shell must clamp stored size to `>= 360x420`!
    let cramped_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240.0, 240.0));
    let mut cramped_in = raw();
    cramped_in.viewports.insert(
        panel_vp,
        egui::ViewportInfo {
            inner_rect: Some(cramped_rect),
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, cramped_in);
    let saved_prefs = shell
        .settings()
        .dockable_panels
        .get("chan:quick_reply")
        .expect("saved chan:quick_reply prefs");
    assert!(
        saved_prefs.width >= QUICK_REPLY_MIN_WIDTH - 0.5
            && saved_prefs.height >= QUICK_REPLY_MIN_HEIGHT - 0.5,
        "Detached Quick Reply resize must clamp to min {}x{}, got {}x{}",
        QUICK_REPLY_MIN_WIDTH,
        QUICK_REPLY_MIN_HEIGHT,
        saved_prefs.width,
        saved_prefs.height
    );

    // Dock back into main window at exact 360x420 min size and verify both banners render & can be closed via `✕`!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            viewport_id: panel_vp,
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::D,
                physical_key: Some(egui::Key::D),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    alt: true,
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
    );
    let mut out_banners = shell.run_headless_frame(&ctx, raw());
    for _ in 0..2 {
        out_banners = shell.run_headless_frame(&ctx, raw());
    }
    assert!(contains_rendered_substr(
        &out_banners,
        "Posted #7699"
    ));
    assert!(contains_rendered_substr(
        &out_banners,
        "Verification required"
    ));
    assert!(contains_rendered_substr(&out_banners, "🔐 Auth Settings"));
    assert!(!contains_rendered_substr(&out_banners, "Verify Email"));
    assert!(!contains_rendered_substr(&out_banners, "Paste Cookie"));

    // Verify docked Quick Reply renders a single compact Iced-style header bar (not a double header)
    let hdr_title_pos =
        find_text_center(&out_banners, "Reply — /g/ #7600").expect("docked header title");
    let detach_tex_id =
        scry_egui::icons::icon_texture(&ctx, scry_core::IconId::ArrowUpRightFromSquare, 11.5)
            .expect("detach icon texture")
            .id();
    let hdr_detach_pos = {
        fn find_mesh_center(
            shape: &egui::epaint::Shape,
            tex: egui::TextureId,
        ) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Mesh(m) if m.texture_id == tex => {
                    Some(m.calc_bounds().center())
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| find_mesh_center(s, tex)),
                _ => None,
            }
        }
        out_banners
            .shapes
            .iter()
            .find_map(|c| find_mesh_center(&c.shape, detach_tex_id))
            .expect("docked header detach icon button")
    };
    let keep_open_pos =
        find_text_center(&out_banners, "Keep Open").expect("Row 1 Keep Open button");
    assert!(
        (hdr_title_pos.y - hdr_detach_pos.y).abs() < 4.0,
        "Docked header title ({:?}) and ↗ Detach ({:?}) must share a single compact header row",
        hdr_title_pos,
        hdr_detach_pos
    );
    assert!(
        keep_open_pos.y - hdr_title_pos.y < 42.0,
        "Docked header bar must stay compact (< 42px to first form row, got {:.1}px)",
        keep_open_pos.y - hdr_title_pos.y
    );

    // Verify `✏ Edit` and `Preview` are right-aligned to the right of `Comment (...)` and `Subj`
    let subj_pos = find_text_center(&out_banners, "Subj").expect("Subj toggle");
    let edit_pos = find_text_center(&out_banners, "Edit").expect("Edit toggle");
    let preview_pos = find_text_center(&out_banners, "Preview").expect("Preview toggle");
    assert!(
        edit_pos.x > subj_pos.x + 20.0 && preview_pos.x > edit_pos.x + 20.0,
        "✏ Edit ({:?}) and Preview ({:?}) must be right-aligned after Subj ({:?})",
        edit_pos,
        preview_pos,
        subj_pos
    );
    assert!(
        (edit_pos.y - preview_pos.y).abs() < 4.0,
        "✏ Edit ({:?}) and Preview ({:?}) must sit on the same row",
        edit_pos,
        preview_pos
    );

    // Find the `✕` button on the same y-band as `"Posted #7699"` and click it!
    let info_pos =
        find_text_center(&out_banners, "Posted #7699").expect("info banner text");
    let err_pos =
        find_text_center(&out_banners, "Verification required").expect("error banner text");

    fn find_close_btn_near_y(output: &egui::FullOutput, target_y: f32) -> Option<egui::Pos2> {
        let mut best: Option<(f32, egui::Pos2)> = None;
        fn walk(
            shape: &egui::epaint::Shape,
            target_y: f32,
            best: &mut Option<(f32, egui::Pos2)>,
        ) {
            match shape {
                egui::epaint::Shape::Text(ts) if ts.galley.text().trim() == "✕" => {
                    let center = ts.pos + ts.galley.size() * 0.5;
                    let dy = (center.y - target_y).abs();
                    if dy < 24.0 && best.is_none_or(|(b_dy, _)| dy < b_dy) {
                        *best = Some((dy, center));
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk(s, target_y, best);
                    }
                }
                _ => {}
            }
        }
        for cs in &output.shapes {
            walk(&cs.shape, target_y, &mut best);
        }
        best.map(|(_, p)| p)
    }

    let dismiss_info_pos =
        find_close_btn_near_y(&out_banners, info_pos.y).expect("✕ button on status_info banner");
    let out_after_info_close = click_at(&mut shell, &ctx, screen, dismiss_info_pos);
    assert!(
        !contains_rendered_substr(&out_after_info_close, "Posted #7699"),
        "Clicking ✕ on status_info must dismiss 'Posted #7699'"
    );
    assert!(
        contains_rendered_substr(&out_after_info_close, "Verification required"),
        "Dismissing status_info must leave status_error intact until dismissed"
    );

    let err_pos2 = find_text_center(&out_after_info_close, "Verification required")
        .expect("error banner still visible");
    let dismiss_err_pos = find_close_btn_near_y(&out_after_info_close, err_pos2.y)
        .expect("✕ button on status_error banner");
    let out_after_err_close = click_at(&mut shell, &ctx, screen, dismiss_err_pos);
    assert!(
        !contains_rendered_substr(&out_after_err_close, "Verification required"),
        "Clicking ✕ on status_error must dismiss error banner"
    );

    let out_settled = shell.run_headless_frame(&ctx, raw());
    let post_reply_pos =
        find_text_center(&out_settled, "Post Reply").expect("Post Reply button");
    let prefs_settled = shell
        .settings()
        .dockable_panels
        .get("chan:quick_reply")
        .expect("settled chan:quick_reply prefs");
    let panel_bottom_y = prefs_settled.y.unwrap_or(0.0) + prefs_settled.height;
    assert!(
        panel_bottom_y - post_reply_pos.y <= 26.0,
        "Post Reply button ({:?}) must sit flush against bottom padding of Quick Reply panel (bottom_y={:.1}, gap={:.1}px)",
        post_reply_pos,
        panel_bottom_y,
        panel_bottom_y - post_reply_pos.y
    );
    let _ = err_pos;
}

#[test]
fn test_egui_eight_chan_quick_reply_multiboard_multi_attachments_image_captcha_and_bypass() {
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::posting::{ImageTextCaptcha, PostWriteError};
    use scry_plugin_chan::model::api::SiteId;

    let (sandbox, mut shell, ctx) = create_sandboxed_chan_egui_shell("egui_qr_8chan_moe_full");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let file_one = sandbox.path().join("one.png");
    let file_two = sandbox.path().join("two.png");
    let png_1x1 = {
        let mut buf = Vec::new();
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([40, 120, 220, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode png");
        buf
    };
    std::fs::write(&file_one, &png_1x1).expect("write one.png");
    std::fs::write(&file_two, &png_1x1).expect("write two.png");

    // Open 8chan.moe multiboard `/v+tech/`
    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "https://8chan.moe/v+tech/");
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .for_site(&SiteId::eight_chan_moe());
    let index = IndexPage {
        threads: vec![
            PageThread::new(vec![Post {
                no: 9101,
                origin_board: Some("tech".to_string()),
                site_id: Some(SiteId::eight_chan_moe()),
                sub: Some("Gentoo Thread".to_string()),
                com: Some("Compiling kernel".to_string()),
                ..Default::default()
            }]),
            PageThread::new(vec![Post {
                no: 9202,
                origin_board: Some("v".to_string()),
                site_id: Some(SiteId::eight_chan_moe()),
                sub: Some("Retro RPGs".to_string()),
                com: Some("Chrono Trigger".to_string()),
                ..Default::default()
            }]),
        ],
    };
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::prepared_board(&repo, false, tab_id, "v+tech", 1, Ok(index)),
    );
    shell.run_headless_frame(&ctx, raw());

    // Open Quick Reply via `QuickReplyMessage::Open`
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(tab_id, QuickReplyMessage::Open),
    );
    let mut out = shell.run_headless_frame(&ctx, raw());
    for _ in 0..2 {
        out = shell.run_headless_frame(&ctx, raw());
    }

    // Header title must include `[8chan.moe]` and concrete single board `/tech/`, NEVER `/v+tech/`!
    assert!(
        contains_rendered_substr(&out, "New Thread — [8chan.moe] /tech/"),
        "Quick Reply header on 8chan.moe multiboard must project concrete board + site tag, got: {:?}",
        rendered_texts(&out)
    );
    assert!(!contains_rendered_substr(&out, "New Thread — /v+tech/"));

    // Toggle Sage -> on LynxChan, `sage` boolean toggles WITHOUT writing "sage" into `options` (`email`)!
    let sage_pos = find_text_center(&out, "Sage").expect("Sage toggle button");
    let _ = click_at(&mut shell, &ctx, screen, sage_pos);
    {
        let tabs = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("tabs");
        let sess = tabs.get(tab_id).expect("session");
        assert!(sess.draft().sage, "LynxChan Sage toggle must set draft.sage = true");
        assert!(
            sess.draft().options.is_empty(),
            "LynxChan Sage toggle must not pollute visible Options/email field"
        );
    }

    // Attach 3 files (`one.png`, `two.png`, and clipboard PNG) -> render all 3 chips and remove `two.png` (idx 1)
    for msg in [
        QuickReplyMessage::FilePicked(Some(file_one.clone())),
        QuickReplyMessage::FilePicked(Some(file_two.clone())),
        QuickReplyMessage::ClipboardPngPicked(png_1x1.clone()),
    ] {
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::QuickReplyForTab(tab_id, msg),
        );
    }
    for _ in 0..2 {
        out = shell.run_headless_frame(&ctx, raw());
    }
    assert!(contains_rendered_substr(&out, "one.png"));
    assert!(contains_rendered_substr(&out, "two.png"));
    assert!(contains_rendered_substr(&out, "clipboard.png"));

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(tab_id, QuickReplyMessage::RemoveAttachment(1)),
    );
    for _ in 0..2 {
        out = shell.run_headless_frame(&ctx, raw());
    }
    assert!(contains_rendered_substr(&out, "one.png"));
    assert!(!contains_rendered_substr(&out, "two.png"));
    assert!(contains_rendered_substr(&out, "clipboard.png"));

    // Load `/captcha.js` ImageText challenge -> must render 6-char input + `✓ Verify` pre-solve button!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::ImageCaptchaLoaded {
                tab_id,
                result: Ok(ImageTextCaptcha {
                    captcha_id: "6630aabbccdd112233445566".to_string(),
                    image_bytes: png_1x1.clone(),
                    width: 180,
                    height: 60,
                    ttl_secs: 300,
                    pre_solved: false,
                    set_cookies: Vec::new(),
                }),
            },
        ),
    );
    for _ in 0..2 {
        out = shell.run_headless_frame(&ctx, raw());
    }
    assert!(
        contains_rendered_substr(&out, "✓ Verify"),
        "LynxChan ImageText CAPTCHA must render ✓ Verify pre-validation button, got: {:?}",
        rendered_texts(&out)
    );

    // Block bypass (`status: "bypassable"`, PoW off) -> renders `✓ Renew Bypass` when image CAPTCHA is loaded!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::SitePostSubmitted {
                tab_id,
                site_id: SiteId::eight_chan_moe(),
                is_new_thread: true,
                password: "pw".to_string(),
                subject: "Sub".to_string(),
                comment: "Body".to_string(),
                result: Err(PostWriteError::BlockBypassRequired {
                    can_renew_via_captcha: true,
                    domain: "8chan.moe".to_string(),
                    open_url: "https://8chan.moe/".to_string(),
                    message: "Block bypass required on 8chan.moe.".to_string(),
                }),
            },
        ),
    );
    for _ in 0..2 {
        out = shell.run_headless_frame(&ctx, raw());
    }
    assert!(
        contains_rendered_substr(&out, "✓ Renew Bypass"),
        "BlockBypassRequired (PoW off) with loaded CAPTCHA must render ✓ Renew Bypass button"
    );

    // Attack-mode PoW (`can_renew_via_captcha: false`) -> surfaces Open in Browser + Import/Paste Cookies!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReplyForTab(
            tab_id,
            QuickReplyMessage::SitePostSubmitted {
                tab_id,
                site_id: SiteId::eight_chan_moe(),
                is_new_thread: true,
                password: "pw".to_string(),
                subject: "Sub".to_string(),
                comment: "Body".to_string(),
                result: Err(PostWriteError::BlockBypassRequired {
                    can_renew_via_captcha: false,
                    domain: "8chan.moe".to_string(),
                    open_url: "https://8chan.moe/".to_string(),
                    message: "Attack-mode PoW bypass required on 8chan.moe.".to_string(),
                }),
            },
        ),
    );
    for _ in 0..2 {
        out = shell.run_headless_frame(&ctx, raw());
    }
    assert!(contains_rendered_substr(&out, "Open in Browser"));
    assert!(contains_rendered_substr(&out, "Import Cookies"));
    assert!(contains_rendered_substr(&out, "Paste Cookies"));
}

#[test]
fn test_egui_quick_reply_idle_no_rapid_repaint_oscillation() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_qr_rapid_repaint_repro");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let mut sim_time = 1.0_f64;
    let mut next_input = |sc: egui::Rect| {
        sim_time += 0.016;
        egui::RawInput {
            screen_rect: Some(sc),
            time: Some(sim_time),
            predicted_dt: 0.016,
            ..Default::default()
        }
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/700");
    let posts = vec![Post {
        no: 700,
        resto: 0,
        sub: Some("Rapid Repaint Repro".to_string()),
        com: Some("OP 700".to_string()),
        ..Default::default()
    }];
    send_thread_loaded(&mut shell, false, tab_id, "g", 700, Thread::new(posts));
    shell.run_headless_frame(&ctx, next_input(screen));

    // Open Quick Reply
    press_key(&mut shell, &ctx, screen, egui::Key::Q, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, next_input(screen));

    // Unfocus comment TextEdit so cursor blink (~500ms) doesn't obscure rapid 0ms repaints
    ctx.memory_mut(|m| {
        if let Some(f) = m.focused() {
            m.surrender_focus(f);
        }
    });

    // Sweep docked panel across comment lengths and check that repaint_delay settles (no 0ms loop)
    // and comment_rect does not oscillate across frames 6..15.
    let comment_rect_key = egui::Id::unique(("chan_egui_qr_comment_rect", tab_id));

    let assert_settles_without_oscillation =
        |shell: &mut BrowserShell,
         sim_time: &mut f64,
         label: &str,
         frame_rect: egui::Rect,
         check_all_viewports: bool| {
            // Warm up 5 frames so any one-shot layout settle completes
            for _ in 0..5 {
                *sim_time += 0.016;
                let _ = shell.run_headless_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(frame_rect),
                        time: Some(*sim_time),
                        predicted_dt: 0.016,
                        ..Default::default()
                    },
                );
            }
            // Observe 10 idle frames: zero rect oscillation and at most a single one-shot
            // periodic shell tick (never a continuous or multi-frame rapid repaint loop).
            let mut rapid_frames = 0usize;
            let mut cur_consecutive_rapid = 0usize;
            let mut max_consecutive_rapid = 0usize;
            let mut rects = Vec::new();
            let mut delays = Vec::new();
            for _ in 0..10 {
                *sim_time += 0.016;
                let out = shell.run_headless_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(frame_rect),
                        time: Some(*sim_time),
                        predicted_dt: 0.016,
                        ..Default::default()
                    },
                );
                let delay = if check_all_viewports {
                    out.viewport_output
                        .values()
                        .map(|v| v.repaint_delay)
                        .min()
                        .unwrap_or(std::time::Duration::MAX)
                } else {
                    out.viewport_output
                        .get(&egui::ViewportId::ROOT)
                        .map(|v| v.repaint_delay)
                        .unwrap_or(std::time::Duration::MAX)
                };
                delays.push(delay);
                if delay < std::time::Duration::from_millis(50) {
                    rapid_frames += 1;
                    cur_consecutive_rapid += 1;
                    max_consecutive_rapid = max_consecutive_rapid.max(cur_consecutive_rapid);
                } else {
                    cur_consecutive_rapid = 0;
                }
                let r: Option<egui::Rect> = ctx.data(|d| d.get_temp(comment_rect_key));
                rects.push(r);
            }
            let rect_oscillated = rects.windows(2).any(|w| w[0] != w[1]);
            assert!(
                rapid_frames <= 2 && max_consecutive_rapid <= 2 && !rect_oscillated,
                "{label}: rapid repaint / oscillation detected! rapid_frames={rapid_frames}/10 max_consecutive_rapid={max_consecutive_rapid} rect_oscillated={rect_oscillated} delays={delays:?} rects={rects:?}"
            );
        };

    // 1. Docked Quick Reply across comment lengths and dynamic banner growth/shrink
    for line_count in [0usize, 3, 6, 8, 10, 12, 16] {
        let comment = (0..line_count)
            .map(|i| format!("Line {i} of text that wraps around inside the quick reply input"))
            .collect::<Vec<_>>()
            .join("\n");
        shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            Message::QuickReply(QuickReplyMessage::CommentChanged(comment)),
        );
        assert_settles_without_oscillation(
            &mut shell,
            &mut sim_time,
            &format!("DOCKED lines={line_count}"),
            screen,
            false,
        );
    }

    // Dynamic bottom-height growth & shrink (status_info / status_error banners)
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::PasteOrAttachClipboard),
    );
    assert_settles_without_oscillation(
        &mut shell,
        &mut sim_time,
        "DOCKED after banner growth",
        screen,
        false,
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::DismissStatusError),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::DismissStatusInfo),
    );
    assert_settles_without_oscillation(
        &mut shell,
        &mut sim_time,
        "DOCKED after banner dismiss",
        screen,
        false,
    );

    // 2. Detached Quick Reply across widths around bottom-section wrap thresholds
    press_key(&mut shell, &ctx, screen, egui::Key::D, egui::Modifiers::ALT);
    sim_time += 0.016;
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(sim_time),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );

    for &(w, h) in &[
        (420.0_f32, 460.0_f32),
        (360.0, 420.0),
        (340.0, 380.0),
        (320.0, 340.0),
        (300.0, 320.0),
        (280.0, 300.0),
        (380.0, 300.0),
        (380.0, 350.0),
        (380.0, 400.0),
    ] {
        let det_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        for line_count in [0usize, 4, 8, 14] {
            let comment = (0..line_count)
                .map(|i| format!("Line {i} of text that wraps around inside the quick reply input"))
                .collect::<Vec<_>>()
                .join("\n");
            shell.send_plugin_message::<ChanPlugin>(
                CHAN_PLUGIN_ID,
                Message::QuickReply(QuickReplyMessage::CommentChanged(comment)),
            );
            assert_settles_without_oscillation(
                &mut shell,
                &mut sim_time,
                &format!("DETACHED {w}x{h} lines={line_count}"),
                det_screen,
                true,
            );
        }
    }

    // 3. Egui parity check: ArrowUp from end of a wrapped paragraph steps up one visual line
    let wrapped = "This is a fairly long paragraph in the quick reply comment box that wraps across at least three visual lines without any hard newline characters inside it at all.";
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::CommentChanged(wrapped.to_string())),
    );
    let comment_id = scry_plugin_chan::egui_view::egui_plugin_input_id(
        &scry_runtime::PluginInputRole::ComposerBody,
    );
    let det_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(380.0, 400.0));
    sim_time += 0.016;
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(det_screen),
            time: Some(sim_time),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    ctx.memory_mut(|m| m.request_focus(comment_id));
    if let Some(mut st) = egui::TextEdit::load_state(&ctx, comment_id) {
        let end = wrapped.chars().count();
        st.cursor
            .set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(
                end,
            ))));
        st.store(&ctx, comment_id);
    }
    sim_time += 0.016;
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(det_screen),
            time: Some(sim_time),
            predicted_dt: 0.016,
            events: vec![egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    let after_up = egui::TextEdit::load_state(&ctx, comment_id)
        .and_then(|st| st.cursor.char_range())
        .map(|r| r.primary.index.0)
        .unwrap_or(0);
    assert!(
        after_up > 0 && after_up < wrapped.chars().count(),
        "egui Quick Reply ArrowUp from end of wrapped paragraph must step up one visual line, got char index {after_up}"
    );
}






