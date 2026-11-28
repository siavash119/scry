#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use bough_core::{AuthRecoveryKind, DomainKeyCode, KeyPressInput, ShellCommand, TestSandbox};
use bough_plugin_x::client::XEndpoints;
use bough_plugin_x::{
    XMessage, XPlugin, X_COMPOSER_PANEL_KEY, X_PLUGIN_ID,
};
use bough_runtime::ClipboardReadData;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_sample_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(24, 24, image::Rgba([60, 140, 240, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

async fn spawn_composer_shell_mock_server(
    reject_226: Arc<Mutex<bool>>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let paths_hit = Arc::new(Mutex::new(Vec::<String>::new()));
    let paths_c = Arc::clone(&paths_hit);

    let mut key_bytes = [0x33u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    );

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let paths_log = Arc::clone(&paths_c);
            let reject_flag = Arc::clone(&reject_226);
            let html = signing_html.clone();
            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(16_384);
                let mut tmp = [0u8; 16_384];
                let mut header_end: Option<usize> = None;
                let mut content_len = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.split("\r\n").skip(1) {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(hend) = header_end
                        && buf.len() >= hend + content_len
                    {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..header_end.unwrap_or(buf.len())]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = path.split('?').next().unwrap_or(path);
                paths_log.lock().expect("lock").push(path.to_string());

                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.into_bytes()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.ends_with("/TweetDetail") => {
                        let detail = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [
                                            {
                                                "entryId": "tweet-200",
                                                "content": {
                                                    "entryType": "TimelineTimelineItem",
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "200",
                                                                "core": {"user_results": {"result": {"rest_id": "999", "legacy": {"name": "Focal Rust", "screen_name": "focal_rust", "description": ""}}}},
                                                                "legacy": {
                                                                    "id_str": "200",
                                                                    "full_text": "Focal post 200",
                                                                    "created_at": "Sat Nov 28 05:02:00 +0000 2026",
                                                                    "favorite_count": 5,
                                                                    "bookmark_count": 1,
                                                                    "retweet_count": 2
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            },
                                            {
                                                "entryId": "conversationthread-201",
                                                "content": {
                                                    "entryType": "TimelineTimelineModule",
                                                    "items": [{
                                                        "entryId": "conversationthread-201-tweet-201",
                                                        "item": {
                                                            "itemContent": {
                                                                "itemType": "TimelineTweet",
                                                                "tweet_results": {
                                                                    "result": {
                                                                        "__typename": "Tweet",
                                                                        "rest_id": "201",
                                                                        "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "My Dev", "screen_name": "my_dev", "description": ""}}}},
                                                                        "legacy": {
                                                                            "id_str": "201",
                                                                            "full_text": "My own reply 201",
                                                                            "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                                            "in_reply_to_status_id_str": "200",
                                                                            "in_reply_to_screen_name": "focal_rust"
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }]
                                                }
                                            }
                                        ]
                                    }]
                                }
                            }
                        });
                        (200, "application/json", detail.to_string().into_bytes())
                    }
                    "/i/media/upload.json" => {
                        if path.contains("command=APPEND") {
                            (204, "text/plain", Vec::new())
                        } else {
                            (
                                200,
                                "application/json",
                                br#"{"media_id_string":"9001"}"#.to_vec(),
                            )
                        }
                    }
                    "/i/api/1.1/media/metadata/create.json" => (200, "application/json", b"{}".to_vec()),
                    _ if path_only.ends_with("/CreateTweet") => {
                        if *reject_flag.lock().expect("lock") {
                            let err = r#"{"errors":[{"code":226,"message":"Automated request rejected"}]}"#;
                            (200, "application/json", err.as_bytes().to_vec())
                        } else {
                            let created = serde_json::json!({
                                "data": {
                                    "create_tweet": {
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "999202",
                                                "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "My Dev", "screen_name": "my_dev", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "999202",
                                                    "full_text": "Posted from DockablePanel!",
                                                    "created_at": "Sat Nov 28 06:00:00 +0000 2026",
                                                    "in_reply_to_status_id_str": "200",
                                                    "in_reply_to_screen_name": "focal_rust"
                                                }
                                            }
                                        }
                                    }
                                }
                            });
                            (200, "application/json", created.to_string().into_bytes())
                        }
                    }
                    _ if path_only.ends_with("/FavoriteTweet")
                        || path_only.ends_with("/CreateBookmark")
                        || path_only.ends_with("/CreateRetweet")
                        || path_only.ends_with("/DeleteTweet") =>
                    {
                        (200, "application/json", b"{\"data\":{\"ok\":true}}".to_vec())
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };

                let head = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });
    (format!("http://{addr}"), paths_hit)
}

#[tokio::test]
async fn iced_and_egui_composer_dockable_panel_target_chips_media_publish_and_card_confirmations() {
    use bough_iced::PluginView as _;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;

    let reject_226 = Arc::new(Mutex::new(false));
    let (base, paths_hit) = spawn_composer_shell_mock_server(Arc::clone(&reject_226)).await;

    // =========================================================================
    // Part A: bough-iced BrowserShell workspace-scoped DockablePanel & XCards
    // =========================================================================
    let iced_sandbox = TestSandbox::new("iced_x_composer_e2e");
    let drop_png_path = iced_sandbox.join("dropped_photo.png");
    std::fs::write(&drop_png_path, make_sample_png()).expect("write png");

    let iced_profile =
        bough_runtime::ShellProfile::sandboxed("bough", "Bough", false, &iced_sandbox);
    let router = bough_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let (mut iced_shell, _) = bough_iced::BrowserShell::new(iced_profile, router);
    iced_shell.enable_headless_task_capture();

    if let Some(core) = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=iced_tok; ct0=iced_csrf; twid=u%3D777", false);
        core.cookie_store.save().expect("save");
    }

    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/focal_rust/status/200".to_string(),
        ),
    ));
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    iced_shell.settle_plugin_tasks_async().await;

    let tab_id = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab");

    let press_iced_key = |shell: &mut bough_iced::BrowserShell, ch: char, shift: bool| {
        let code = match ch.to_ascii_lowercase() {
            'a' => DomainKeyCode::KeyA,
            'q' => DomainKeyCode::KeyQ,
            'f' => DomainKeyCode::KeyF,
            'b' => DomainKeyCode::KeyB,
            'r' => DomainKeyCode::KeyR,
            'd' => DomainKeyCode::KeyD,
            'j' => DomainKeyCode::KeyJ,
            _ => DomainKeyCode::Other,
        };
        let mut input = KeyPressInput::char(ch.to_string(), code);
        if shift {
            input = input.with_shift();
        }
        let _ = shell.update(bough_iced::ShellMessage::KeyPressed {
            window_id: None,
            input,
            is_input_focused: false,
        });
    };

    // 1. Press 'a' -> mounts workspace-scoped "x_composer" DockablePanel with New Post target!
    assert!(!iced_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY));
    press_iced_key(&mut iced_shell, 'a', false);
    assert!(iced_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY));
    assert_eq!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .target
            .chip_label(),
        "New Post"
    );

    // Verify XIcedView exposes ComposerBody widget ID for keyboard focus!
    let iced_view = bough_plugin_x::XIcedView::new();
    assert!(
        iced_view
            .resolve_input_widget_id(&bough_runtime::PluginInputRole::ComposerBody)
            .is_some(),
        "XIcedView must resolve PluginInputRole::ComposerBody widget ID"
    );

    // 2. Press 'q' on focused post 200 -> updates target chip to "Replying to @focal_rust #200"!
    press_iced_key(&mut iced_shell, 'q', false);
    assert!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .target
            .chip_label()
            .contains("Replying to @focal_rust")
    );

    // 3. Switch to a NewBlankTab -> workspace-scoped composer remains open across tab switches!
    let _ = iced_shell.update(bough_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    assert!(
        iced_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY),
        "workspace-scoped x_composer panel must remain mounted across tab switches"
    );
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::TabSelected(tab_id),
    ));

    // 4. Attach clipboard PNG + alt-text, trigger 226 challenge -> halts & renders AuthRecoveryBanner, then succeed!
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ComposerTextChanged {
            is_private: false,
            text: "Posted from DockablePanel!".to_string(),
        },
    );
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::DraftClipboardRead {
            is_private: false,
            data: ClipboardReadData {
                text: None,
                image_png: Some(make_sample_png()),
            },
        },
    );
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SetDraftAttachmentAltText {
            is_private: false,
            index: 0,
            alt_text: "Pasted PNG alt".to_string(),
        },
    );

    *reject_226.lock().expect("lock") = true;
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SubmitComposerDraft {
            is_private: false,
            active_tab: Some(tab_id),
        },
    );
    iced_shell.settle_plugin_tasks_async().await;
    assert_eq!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .auth_recovery
            .as_ref()
            .map(|r| r.kind),
        Some(AuthRecoveryKind::AccountLocked)
    );

    // Render full Iced shell + open composer panel + AuthRecoveryBanner + inline Repost confirmation via tiny-skia!
    press_iced_key(&mut iced_shell, 'R', true);
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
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
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 840.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }

    // Clear 226 lock, reset circuit breaker, and submit successfully -> reply 999202 appended!
    *reject_226.lock().expect("lock") = false;
    if let Some(core) = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.client.reset_circuit_breaker();
    }
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SubmitComposerDraft {
            is_private: false,
            active_tab: Some(tab_id),
        },
    );
    iced_shell.settle_plugin_tasks_async().await;
    assert!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .is_empty(),
        "draft must clear after successful CreateTweet"
    );
    assert!(
        iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .get(tab_id)
            .unwrap()
            .thread
            .as_ref()
            .unwrap()
            .contains_status(999_202)
    );

    // =========================================================================
    // Part B: bough-egui BrowserShell workspace-scoped DockablePanel & XCards
    // =========================================================================
    let egui_sandbox = TestSandbox::new("egui_x_composer_e2e");
    let egui_profile = bough_runtime::ShellProfile::sandboxed("bough", "Bough", false, &egui_sandbox)
        .with_toolkit_id("egui");
    let egui_router = bough_egui::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let mut egui_shell = bough_egui::BrowserShell::new(egui_profile, egui_router);

    if let Some(core) = egui_shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=egui_tok; ct0=egui_csrf; twid=u%3D777", false);
        core.cookie_store.save().expect("save");
    }

    let ctx = egui::Context::default();
    egui_shell.install_loaders(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));

    async fn pump_egui(
        shell: &mut bough_egui::BrowserShell,
        ctx: &egui::Context,
        screen: egui::Rect,
    ) {
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(8)).await;
            shell.run_headless_frame(
                ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
        }
    }

    egui_shell.submit_url("https://x.com/focal_rust/status/200");
    pump_egui(&mut egui_shell, &ctx, screen).await;

    let egui_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui tab");

    // Drag-and-drop a file into Iced BrowserShell + open composer via 'a' in egui BrowserShell!
    let iced_wid = iced_shell.focused_window_id().expect("iced window id");
    let _ = iced_shell.update(bough_iced::ShellMessage::FileDropped(
        iced_wid,
        drop_png_path.clone(),
    ));
    assert_eq!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .attachments
            .len(),
        1,
        "FileDropped must attach media to XDraft"
    );

    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Text("a".to_string()),
            ],
            ..Default::default()
        },
    );
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::DraftFilePicked {
            is_private: false,
            path: Some(drop_png_path),
        },
    );
    assert!(
        egui_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY),
        "pressing 'a' must mount x_composer in egui"
    );
    assert_eq!(
        egui_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .attachments
            .len(),
        1
    );

    // Check panel_meta badge reflects New Post -> QuotePost -> Reply!
    let meta_new = egui_shell
        .panel_meta(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY, Some(egui_tid))
        .expect("egui composer panel_meta");
    assert_eq!(meta_new.badge_text.as_deref(), Some("New Post"));

    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::OpenComposerQuote {
            tab_id: Some(egui_tid),
            status_id: 200,
            author_handle: "focal_rust".to_string(),
        },
    );
    let meta_quote = egui_shell
        .panel_meta(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY, Some(egui_tid))
        .expect("quote meta");
    assert!(
        meta_quote
            .badge_text
            .as_deref()
            .unwrap_or("")
            .contains("Quoting @focal_rust")
    );

    // Stage inline Repost & Delete prompts and run headless egui frames to exercise full panel + card rendering!
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::PromptRepostChoice {
            tab_id: egui_tid,
            status_id: 200,
        },
    );
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::PromptDeletePost {
            tab_id: egui_tid,
            status_id: 201,
        },
    );
    pump_egui(&mut egui_shell, &ctx, screen).await;

    // Unfocus the composer body TextEdit (`OpenComposerQuote` focused `ComposerBody`!) so single-key
    // stream shortcuts ('f' Like, 'b' Bookmark) dispatch to the focused XCard!
    bough_egui::unfocus_all(&ctx);
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
    );

    // Toggle Like ('f') + Bookmark ('s') via keyboard in egui!
    paths_hit.lock().expect("lock").clear();
    for (key, txt) in [(egui::Key::F, "f"), (egui::Key::S, "s")] {
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::Text(txt.to_string()),
                ],
                ..Default::default()
            },
        );
    }
    pump_egui(&mut egui_shell, &ctx, screen).await;

    let hit = paths_hit.lock().expect("lock").clone();
    assert!(hit.iter().any(|p| p.ends_with("/FavoriteTweet")));
    assert!(hit.iter().any(|p| p.ends_with("/CreateBookmark")));
}
