#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use base64::Engine as _;
use scry_core::{DomainKeyCode, DomainNamedKey, KeyPressInput, MediaExpansionMode, TestSandbox};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::model::post::{ConversationDisplayMode, XSubKey};
use scry_plugin_x::{
    HomeTimelineMode, XFilterAction, XFilterKind, XFilterRule, XMessage, XPlugin, XRoute,
    X_PLUGIN_ID,
};
use image::{ImageBuffer, Rgba};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct KeybindMockStats {
    repost_hits: AtomicUsize,
    create_tweet_hits: AtomicUsize,
}

fn make_png(w: u32, h: u32) -> Vec<u8> {
    let img = ImageBuffer::from_fn(w, h, |x, y| Rgba([(x % 255) as u8, (y % 255) as u8, 180, 255]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("png");
    out
}

async fn spawn_keybind_mock_server() -> (String, Arc<KeybindMockStats>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let stats = Arc::new(KeybindMockStats {
        repost_hits: AtomicUsize::new(0),
        create_tweet_hits: AtomicUsize::new(0),
    });
    let stats_bg = Arc::clone(&stats);
    let thumb_png = Arc::new(make_png(240, 180));
    let orig_png = Arc::new(make_png(1200, 900));

    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = Arc::new(format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    ));

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let st = Arc::clone(&stats_bg);
            let html = Arc::clone(&signing_html);
            let t_png = Arc::clone(&thumb_png);
            let o_png = Arc::clone(&orig_png);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65_536];
                let mut total = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if let Some(hdr_end) = buf[..total]
                        .windows(4)
                        .position(|w| w == b"\r\n\r\n")
                        .map(|i| i + 4)
                    {
                        let hdr_str = String::from_utf8_lossy(&buf[..hdr_end]);
                        let cl = hdr_str
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.trim()
                                    .eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if total >= hdr_end + cl {
                            break;
                        }
                    }
                    if total == buf.len() {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");
                let p = path.split('?').next().unwrap_or(path);

                let (status, ct, body): (u16, &str, Vec<u8>) = match (method, p) {
                    ("GET", "/" | "/i/embed") => (200, "text/html", html.as_bytes().to_vec()),
                    ("GET", "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js") => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    ("GET", _) if p.starts_with("/media/") => {
                        if path.contains("name=orig") {
                            (200, "image/png", (*o_png).clone())
                        } else {
                            (200, "image/png", (*t_png).clone())
                        }
                    }
                    ("GET", _) if p.ends_with("/TweetDetail") => {
                        // Post 901 (ancestor), Post 902 (focal with 2 media tiles & possibly_sensitive), Post 903 (reply quoting 901!)
                        let p901 = serde_json::json!({
                            "__typename": "Tweet",
                            "rest_id": "901",
                            "core": { "user_results": { "result": { "rest_id": "u_901", "legacy": { "name": "Anc Alice", "screen_name": "anc_alice", "description": "" } } } },
                            "legacy": {
                                "id_str": "901",
                                "full_text": "Root ancestor post 901",
                                "created_at": "Sat Nov 28 10:01:00 +0000 2026"
                            }
                        });
                        let p902 = serde_json::json!({
                            "__typename": "Tweet",
                            "rest_id": "902",
                            "core": { "user_results": { "result": { "rest_id": "u_902", "legacy": { "name": "Focal Bob", "screen_name": "focal_bob", "description": "" } } } },
                            "legacy": {
                                "id_str": "902",
                                "full_text": "Focal media post 902",
                                "created_at": "Sat Nov 28 10:02:00 +0000 2026",
                                "in_reply_to_status_id_str": "901",
                                "in_reply_to_screen_name": "anc_alice",
                                "possibly_sensitive": true,
                                "extended_entities": {
                                    "media": [
                                        {
                                            "id_str": "m_902_0",
                                            "type": "photo",
                                            "media_url_https": "https://pbs.twimg.com/media/m_902_0.png",
                                            "original_info": { "width": 1200, "height": 900 }
                                        },
                                        {
                                            "id_str": "m_902_1",
                                            "type": "photo",
                                            "media_url_https": "https://pbs.twimg.com/media/m_902_1.png",
                                            "original_info": { "width": 1200, "height": 900 }
                                        }
                                    ]
                                }
                            }
                        });
                        let p903 = serde_json::json!({
                            "__typename": "Tweet",
                            "rest_id": "903",
                            "core": { "user_results": { "result": { "rest_id": "u_903", "legacy": { "name": "Reply Carol", "screen_name": "reply_carol", "description": "" } } } },
                            "quoted_status_result": { "result": p901.clone() },
                            "legacy": {
                                "id_str": "903",
                                "full_text": "Reply quoting ancestor 901 with spoiler_stub word",
                                "created_at": "Sat Nov 28 10:03:00 +0000 2026",
                                "in_reply_to_status_id_str": "902",
                                "in_reply_to_screen_name": "focal_bob"
                            }
                        });
                        let j = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [
                                            { "entryId": "tweet-901", "content": { "entryType": "TimelineTimelineItem", "itemContent": { "itemType": "TimelineTweet", "tweet_results": { "result": p901 } } } },
                                            { "entryId": "tweet-902", "content": { "entryType": "TimelineTimelineItem", "itemContent": { "itemType": "TimelineTweet", "tweet_results": { "result": p902 } } } },
                                            { "entryId": "tweet-903", "content": { "entryType": "TimelineTimelineItem", "itemContent": { "itemType": "TimelineTweet", "tweet_results": { "result": p903 } } } }
                                        ]
                                    }]
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/HomeLatestTimeline") || p.ends_with("/HomeTimeline") => {
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": [] }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", "/1.1/trends/available.json") => (
                        200,
                        "application/json",
                        br#"[{"name":"Worldwide","placeType":{"name":"Supername"},"woeid":1,"country":"","parentid":0}]"#.to_vec(),
                    ),
                    ("GET", "/1.1/trends/place.json") => (
                        200,
                        "application/json",
                        br##"[{"trends":[{"name":"#RustLang","query":"%23RustLang","tweet_volume":12000}],"locations":[{"name":"Worldwide","woeid":1}]}]"##.to_vec(),
                    ),
                    ("POST", _) if p.ends_with("/CreateRetweet") => {
                        st.repost_hits.fetch_add(1, Ordering::SeqCst);
                        (
                            200,
                            "application/json",
                            br#"{"data":{"create_retweet":{"retweet_results":{"result":{"rest_id":"9990"}}}}}"#.to_vec(),
                        )
                    }
                    ("POST", _)
                        if p.ends_with("/CreateTweet") || p.ends_with("/CreateNoteTweet") =>
                    {
                        st.create_tweet_hits.fetch_add(1, Ordering::SeqCst);
                        let resp = serde_json::json!({
                            "data": {
                                "notetweet_create": {
                                    "tweet_results": {
                                        "result": {
                                            "__typename": "Tweet",
                                            "rest_id": "904",
                                            "core": { "user_results": { "result": { "rest_id": "4242", "legacy": { "name": "Me", "screen_name": "me", "description": "" } } } },
                                            "legacy": {
                                                "id_str": "904",
                                                "full_text": "Mouseless reply submitted",
                                                "created_at": "Sat Nov 28 10:05:00 +0000 2026",
                                                "in_reply_to_status_id_str": "902",
                                                "in_reply_to_screen_name": "focal_bob"
                                            }
                                        }
                                    }
                                },
                                "create_tweet": {
                                    "tweet_results": {
                                        "result": {
                                            "__typename": "Tweet",
                                            "rest_id": "904",
                                            "core": { "user_results": { "result": { "rest_id": "4242", "legacy": { "name": "Me", "screen_name": "me", "description": "" } } } },
                                            "legacy": {
                                                "id_str": "904",
                                                "full_text": "Mouseless reply submitted",
                                                "created_at": "Sat Nov 28 10:05:00 +0000 2026",
                                                "in_reply_to_status_id_str": "902",
                                                "in_reply_to_screen_name": "focal_bob"
                                            }
                                        }
                                    }
                                }
                            }
                        });
                        (200, "application/json", resp.to_string().into_bytes())
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };

                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    (format!("http://{addr}"), stats)
}

fn press_iced_key(
    shell: &mut scry_iced::BrowserShell,
    input: KeyPressInput,
    is_input_focused: bool,
) {
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input,
        is_input_focused,
    });
}

#[tokio::test]
async fn complete_mouseless_keybindings_operate_across_browsing_media_jump_list_filters_and_composer_in_iced_and_egui() {
    let (origin, stats) = spawn_keybind_mock_server().await;

    // =========================================================================
    // 1. Iced BrowserShell: 100% Mouseless Workflow
    // =========================================================================
    let sandbox = TestSandbox::new("iced_x_mouseless");
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let x_plugin = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let router = scry_iced::ViewRouter::new().with_plugin(x_plugin);
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_kb; ct0=csrf_kb; twid=u%3D4242",
            false,
        );
    }

    // Open thread 902 (items: [901 (idx 0), 902 focal (idx 1), 903 reply (idx 2)])
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/focal_bob/status/902".to_string(),
        ),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;
    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tid");

    // Focal post 902 starts focused at idx 1
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx),
        Some(1)
    );

    // Media tile keybinds on focused post 902 (`possibly_sensitive == true`, 2 tiles):
    // Press '1e' -> reveals sensitive blur on tile 0; press '1e' again -> expands tile 0 (Fit)!
    press_iced_key(&mut shell, KeyPressInput::char("1", DomainKeyCode::Digit1), false);
    press_iced_key(&mut shell, KeyPressInput::char("e", DomainKeyCode::KeyE), false);
    assert!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .is_some_and(|s| {
                s.stream
                    .is_sensitive_revealed(902, Some(&XSubKey::MediaTile(0)))
            })
    );
    press_iced_key(&mut shell, KeyPressInput::char("1", DomainKeyCode::Digit1), false);
    press_iced_key(&mut shell, KeyPressInput::char("e", DomainKeyCode::KeyE), false);
    shell.settle_plugin_tasks_async().await;
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.media_expansion_mode(902, Some(&XSubKey::MediaTile(0)))),
        Some(MediaExpansionMode::Fit)
    );

    // Press '}' -> cycles to tile 1 (and transfers Fit expansion to tile 1), then '{' -> back to tile 0!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("}", DomainKeyCode::BracketRight).with_shift(),
        false,
    );
    shell.settle_plugin_tasks_async().await;
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        Some(XSubKey::MediaTile(1))
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::char("{", DomainKeyCode::BracketLeft).with_shift(),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.stream.sub_focus),
        Some(XSubKey::MediaTile(0))
    );

    // Press 'z' -> toggles 1:1 full-resolution zoom on tile 0; press 'e' -> collapses inline media!
    press_iced_key(&mut shell, KeyPressInput::char("z", DomainKeyCode::KeyZ), false);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.media_expansion_mode(902, Some(&XSubKey::MediaTile(0)))),
        Some(MediaExpansionMode::FullResolution)
    );
    press_iced_key(&mut shell, KeyPressInput::char("e", DomainKeyCode::KeyE), false);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.media_expansion_mode(902, Some(&XSubKey::MediaTile(0)))),
        Some(MediaExpansionMode::Thumbnail)
    );

    // Add a CollapseStub rule for "spoiler_stub", step 'j' to idx 2 (#903), press 'e' to expand stub!
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::AddFilterRule(XFilterRule::new(
            XFilterKind::Keyword,
            "spoiler_stub",
            XFilterAction::CollapseStub,
        )),
    );
    press_iced_key(&mut shell, KeyPressInput::char("j", DomainKeyCode::KeyJ), false);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx),
        Some(2)
    );
    press_iced_key(&mut shell, KeyPressInput::char("e", DomainKeyCode::KeyE), false);
    assert!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .is_some_and(|s| s.stream.is_filter_stub_expanded(903))
    );

    // StreamJumpList: #903 quotes in-stream post #901 (idx 0).
    // Press 'Alt+q' (activate quoted post) -> jumps focus to idx 0 and records #903 in jump_list!
    // Press 'Ctrl+o' -> jumps back to idx 2 (#903); press 'Ctrl+i' -> jumps forward to idx 0 (#901)!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("q", DomainKeyCode::KeyQ).with_alt(),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx),
        Some(0)
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx),
        Some(2)
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::char("i", DomainKeyCode::KeyI).with_ctrl(),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx),
        Some(0)
    );

    // Filter & View Mode keybinds: 'Alt+r' (Hide Reposts), 'i' (Media Only), 'v' (Threaded <-> Flat), 'u' (Auto-Refresh)
    press_iced_key(
        &mut shell,
        KeyPressInput::char("r", DomainKeyCode::KeyR).with_alt(),
        false,
    );
    press_iced_key(&mut shell, KeyPressInput::char("i", DomainKeyCode::KeyI), false);
    press_iced_key(&mut shell, KeyPressInput::char("v", DomainKeyCode::KeyV), false);
    press_iced_key(&mut shell, KeyPressInput::char("u", DomainKeyCode::KeyU), false);
    {
        let tstate = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tstate");
        assert!(tstate.hide_reposts());
        assert!(tstate.media_only());
        assert_eq!(tstate.display_mode(), ConversationDisplayMode::ThreadedTree);
        assert!(tstate.auto_refresh);
    }
    // Toggle 'i' off so all 3 posts remain visible, focus #902
    press_iced_key(&mut shell, KeyPressInput::char("i", DomainKeyCode::KeyI), false);
    press_iced_key(&mut shell, KeyPressInput::char("j", DomainKeyCode::KeyJ), false);

    // Mouseless Repost confirm & Escape cancel:
    // Press 'R' -> opens pending_repost_confirm; press 'Escape' -> cancels it;
    // press 'R' -> opens again; press 'Enter' -> confirms repost!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("R", DomainKeyCode::KeyR).with_shift(),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.pending_repost_confirm),
        Some(902)
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .and_then(|s| s.pending_repost_confirm),
        None
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::char("R", DomainKeyCode::KeyR).with_shift(),
        false,
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        false,
    );
    shell.settle_plugin_tasks_async().await;
    assert_eq!(stats.repost_hits.load(Ordering::SeqCst), 1);

    // Mouseless Composer workflow:
    // Press 'q' -> opens composer targeting Reply #902;
    // while input is focused (`is_input_focused = true`), press 'Alt+m' -> enables long_form;
    // set draft text and press 'Ctrl+Enter' (`is_input_focused = true`) -> submits CreateTweet;
    // press 'Escape' (`is_input_focused = false`) -> closes x_composer panel!
    press_iced_key(&mut shell, KeyPressInput::char("q", DomainKeyCode::KeyQ), false);
    assert!(
        shell
            .shell_core()
            .dockable_panels()
            .keys()
            .any(|k| k.panel_key == "x_composer" && shell.shell_core().dockable_panels()[k].is_open)
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt(),
        true,
    );
    assert!(
        shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .is_some_and(|c| c.composer.normal.draft.long_form)
    );
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ComposerTextChanged {
            is_private: false,
            text: "Mouseless reply submitted".to_string(),
        },
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter).with_ctrl(),
        true,
    );
    shell.settle_plugin_tasks_async().await;
    assert_eq!(stats.create_tweet_hits.load(Ordering::SeqCst), 1);

    press_iced_key(
        &mut shell,
        KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        false,
    );
    assert!(
        !shell
            .shell_core()
            .dockable_panels()
            .values()
            .any(|p| p.is_open)
    );

    // Mouseless sub-tab cycling (`]` / `[`) on HomeTimeline and Location Picker (`L` / `Escape`) on Trends
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;
    press_iced_key(
        &mut shell,
        KeyPressInput::char("]", DomainKeyCode::BracketRight),
        false,
    );
    shell.settle_plugin_tasks_async().await;
    let home_tid = shell.focused_tree().and_then(|t| t.active_tab_id).expect("home_tid");
    let cur_route = shell
        .focused_tree()
        .and_then(|t| t.nodes.get(&home_tid))
        .and_then(|n| n.kind.as_view())
        .and_then(|pr| pr.typed::<XRoute>());
    assert_eq!(
        cur_route,
        Some(XRoute::HomeTimeline {
            mode: HomeTimelineMode::ForYou
        })
        .as_ref()
    );

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/explore".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;
    let trends_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("trends_tid");
    press_iced_key(
        &mut shell,
        KeyPressInput::char("T", DomainKeyCode::KeyT)
            .with_alt()
            .with_shift(),
        false,
    );
    assert!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(trends_tid))
            .is_some_and(|s| s.location_picker_open)
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        false,
    );
    assert!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(trends_tid))
            .is_some_and(|s| !s.location_picker_open)
    );

    // =========================================================================
    // 2. egui BrowserShell: Mouseless Key Events End-to-End
    // =========================================================================
    let egui_sandbox = TestSandbox::new("egui_x_mouseless");
    let egui_profile =
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let egui_router = scry_egui::ViewRouter::new().with_plugin(x_egui);
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_kb; ct0=csrf_kb; twid=u%3D4242",
            false,
        );
    }
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));

    egui_shell.submit_url("https://x.com/focal_bob/status/902");
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );
    }
    let egui_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_tid");

    // Send real egui key events ('H', 'u', 'v', 'j') through egui_shell.run_headless_frame!
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::R,
                physical_key: Some(egui::Key::R),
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
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::Key {
                    key: egui::Key::U,
                    physical_key: Some(egui::Key::U),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Key {
                    key: egui::Key::V,
                    physical_key: Some(egui::Key::V),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Key {
                    key: egui::Key::J,
                    physical_key: Some(egui::Key::J),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );

    {
        let est = egui_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(egui_tid))
            .expect("egui XTabSession");
        assert!(est.hide_reposts());
        assert!(est.auto_refresh);
        assert_eq!(est.display_mode(), ConversationDisplayMode::ThreadedTree);
        assert_eq!(est.stream.focused_idx, 2);
    }
}

#[tokio::test]
async fn x_composer_respects_user_rebindings_and_unbindings_over_non_x_tabs_without_shadow_table() {
    let (origin, stats) = spawn_keybind_mock_server().await;
    let sandbox = TestSandbox::new("iced_x_composer_rebinds");
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let endpoints = XEndpoints::with_loopback_base(&origin);
    assert_eq!(
        endpoints.account_access_url(),
        format!("{origin}/account/access")
    );
    assert_eq!(endpoints.web_referer(), format!("{origin}/"));
    assert_eq!(endpoints.status_url(902), format!("{origin}/i/status/902"));
    assert_eq!(
        endpoints.user_status_url("rustlang", 902),
        format!("{origin}/rustlang/status/902")
    );
    assert!(endpoints.is_web_origin(&format!("{origin}/home")));
    assert!(!endpoints.is_web_origin("https://example.org/home"));

    let x_plugin = XPlugin::new().with_endpoints(endpoints);
    let router = scry_iced::ViewRouter::new().with_plugin(x_plugin);
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_kb; ct0=csrf_kb; twid=u%3D4242",
            false,
        );
    }

    // Active tab is Blank (non-X tab), and X Composer panel is docked open!
    let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::OpenComposerNewPost);
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ComposerTextChanged {
            is_private: false,
            text: "Testing custom rebinds over non-X tab".to_string(),
        },
    );

    // 1. Unbind `submit_composer` (SharedKeybind) and `toggle_composer_long_form` (X PanelKeybind) (`""` -> `[]`)
    let _ = shell.update(scry_iced::ShellMessage::Settings(
        scry_runtime::SettingsEvent::ui(
            scry_runtime::ShellSettingsMessage::SetPluginKeybind {
                plugin_id: X_PLUGIN_ID.to_string(),
                action_id: "toggle_composer_long_form".to_string(),
                raw_csv: String::new(),
            },
            false,
        ),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Settings(
        scry_runtime::SettingsEvent::ui(
            scry_runtime::ShellSettingsMessage::SetStreamKeybind {
                action_id: scry_core::STREAM_ACTION_SUBMIT_COMPOSER.to_string(),
                raw_csv: String::new(),
            },
            false,
        ),
    ));

    // Pressing default Alt+m and Ctrl+Enter / Ctrl+s MUST do nothing when unbound!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt(),
        true,
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter).with_ctrl(),
        true,
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::char("s", DomainKeyCode::KeyS).with_ctrl(),
        true,
    );
    shell.settle_plugin_tasks_async().await;
    assert!(
        !shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .is_some_and(|c| c.composer.normal.draft.long_form),
        "Unbound toggle_composer_long_form must not fire via shadow RawKeyPress"
    );
    assert_eq!(
        stats.create_tweet_hits.load(Ordering::SeqCst),
        0,
        "Unbound submit_composer must not fire via shadow RawKeyPress"
    );

    // 2. Rebind `toggle_composer_long_form` -> `Alt+g` and `submit_composer` -> `Ctrl+Shift+Enter`
    let _ = shell.update(scry_iced::ShellMessage::Settings(
        scry_runtime::SettingsEvent::ui(
            scry_runtime::ShellSettingsMessage::SetPluginKeybind {
                plugin_id: X_PLUGIN_ID.to_string(),
                action_id: "toggle_composer_long_form".to_string(),
                raw_csv: "Alt+g".to_string(),
            },
            false,
        ),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Settings(
        scry_runtime::SettingsEvent::ui(
            scry_runtime::ShellSettingsMessage::SetStreamKeybind {
                action_id: scry_core::STREAM_ACTION_SUBMIT_COMPOSER.to_string(),
                raw_csv: "Ctrl+Shift+Enter".to_string(),
            },
            false,
        ),
    ));

    press_iced_key(
        &mut shell,
        KeyPressInput::char("g", DomainKeyCode::KeyG).with_alt(),
        true,
    );
    assert!(
        shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .is_some_and(|c| c.composer.normal.draft.long_form),
        "Rebound Alt+g must toggle long_form over a non-X tab"
    );

    press_iced_key(
        &mut shell,
        KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter)
            .with_ctrl()
            .with_shift(),
        true,
    );
    shell.settle_plugin_tasks_async().await;
    assert_eq!(
        stats.create_tweet_hits.load(Ordering::SeqCst),
        1,
        "Rebound Ctrl+Shift+Enter must submit composer over a non-X tab"
    );
}

#[tokio::test]
async fn stream_jump_list_back_and_forward_restore_exact_scroll_y_and_egui_syncs_real_scroll_y() {
    use scry_runtime::ScrollOp;

    let (origin, _stats) = spawn_keybind_mock_server().await;

    // 1. Verify XCore + XIcedView emit ScrollOp::ScrollToY(exact_y) on Jump Back (Ctrl+o) & Jump Forward (Ctrl+i)
    let sandbox = TestSandbox::new("x_jump_list_scroll_y");
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_jl; ct0=csrf_jl; twid=u%3D4242", false);
    }

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/focal_bob/status/902".into()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;
    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tid");

    // Focus idx 2 (#903) at scroll_y = 275.5, then jump via 'J' (quoted #901 at idx 0) where scroll_y becomes 12.0
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::StreamFocusSynced {
            tab_id: tid,
            focused_idx: 2,
            sub_focus: None,
            scroll_y: 275.5,
        },
    );
    press_iced_key(
        &mut shell,
        KeyPressInput::char("q", DomainKeyCode::KeyQ).with_alt(),
        false,
    );
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::StreamFocusSynced {
            tab_id: tid,
            focused_idx: 0,
            sub_focus: None,
            scroll_y: 12.0,
        },
    );

    // Jump backward (`Ctrl+o`) -> must restore exact `scroll_y == 275.5` via `ScrollOp::ScrollToY(275.5)`!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| (s.stream.focused_idx, s.stream.scroll_y)),
        Some((2, 275.5)),
        "Ctrl+o Jump Back must restore exact scroll_y = 275.5"
    );

    // Jump forward (`Ctrl+i`) -> must restore exact `scroll_y == 12.0` via `ScrollOp::ScrollToY(12.0)`!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("i", DomainKeyCode::KeyI).with_ctrl(),
        false,
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| (s.stream.focused_idx, s.stream.scroll_y)),
        Some((0, 12.0)),
        "Ctrl+i Jump Forward must restore exact scroll_y = 12.0"
    );

    // Also verify directly on XCore that the emitted ScrollIntent carries `ScrollOp::ScrollToY(275.5)`!
    {
        use scry_runtime::{PluginCore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
        let ws = shell.shell_core().workspace().clone();
        let mut media = scry_runtime::MediaStore::new();
        let mut tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs").clone();
        let core = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID).expect("core");
        let out_back = core.on_event(
            PluginUpdateContext {
                active_tab: Some(tid),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_BACK.to_string()),
        );
        assert!(
            out_back
                .scroll_intents
                .iter()
                .any(|si| matches!(si.op, ScrollOp::ScrollToY(y) if (y - 275.5).abs() < 0.01)),
            "STREAM_ACTION_JUMP_BACK must emit ScrollOp::ScrollToY(275.5), got {:?}",
            out_back.scroll_intents
        );
    }

    // 2. Verify `XEguiView` syncs real viewport `scroll_y` back to `XCore` instead of overwriting with `0.0`!
    let egui_sandbox = TestSandbox::new("x_egui_scroll_y_sync");
    let egui_profile = scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
        .with_toolkit_id("egui");
    let egui_router = scry_egui::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_eg; ct0=csrf_eg; twid=u%3D4242", false);
    }
    let ctx = egui::Context::default();
    let short_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 180.0));
    egui_shell.submit_url("https://x.com/focal_bob/status/902");
    let mut sim_time = 1.0_f64;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        sim_time += 0.05;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(short_screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }
    let egui_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_tid");

    sim_time += 0.05;
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(short_screen),
            time: Some(sim_time),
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
    for _ in 0..8 {
        sim_time += 0.25;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(short_screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }
    let synced_y = egui_shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(egui_tid))
        .map(|s| s.stream.scroll_y)
        .unwrap_or(0.0);
    assert!(
        synced_y > 20.0,
        "XEguiView must sync positive viewport scroll_y back to XCore tab.stream.scroll_y, got {synced_y}"
    );
}

#[tokio::test]
async fn shared_stream_parity_g_top_t_b_align_scroll_page_alt_e_all_media_copy_text_and_mouse_nav() {
    use scry_core::VIRTUAL_STREAM_CARD_SPACING;
    use scry_plugin_x::model::post::XNestedPath;
    use scry_runtime::{
        ClipboardPayload, PluginCore, PluginEvent, PluginInputEvent, PluginStateRef,
        PluginTopology, PluginUpdateContext, ScrollAlignMode, ScrollOp, ScrollSlot,
    };

    let (origin, _stats) = spawn_keybind_mock_server().await;

    // 1. Iced BrowserShell: test single-stroke `g`, `Alt+e` multi-tile expand, `E` stream-wide expand,
    //    `y` copy text, `ArrowDown`/`ArrowUp`, `Ctrl+d`/`Ctrl+u`, `t`/`b` align edge, and `MouseNav`!
    let sandbox = TestSandbox::new("x_shared_stream_parity_iced");
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_sp; ct0=csrf_sp; twid=u%3D4242", false);
    }

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/focal_bob/status/902".into()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;
    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tid");

    // Focal post 902 starts at idx 1 (`m_902_0` and `m_902_1` images).
    // Press `Alt+e` (`toggle_post_attachments_expand`) -> expands BOTH image tiles on post 902 and downloads `:orig`!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("e", DomainKeyCode::KeyE).with_alt(),
        false,
    );
    shell.settle_plugin_tasks_async().await;
    {
        let tstate = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tstate");
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Fit,
            "Alt+e must expand image tile 0 on focused post"
        );
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(1))),
            MediaExpansionMode::Fit,
            "Alt+e must expand image tile 1 on focused post"
        );
        assert!(
            tstate.media_origs.contains_key("m_902_0") && tstate.media_origs.contains_key("m_902_1"),
            "Alt+e must download :orig media for all expanded tiles"
        );
    }

    // Press `Alt+e` again -> collapses both tiles on post 902 back to Thumbnail!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("e", DomainKeyCode::KeyE).with_alt(),
        false,
    );
    {
        let tstate = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tstate");
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Thumbnail
        );
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(1))),
            MediaExpansionMode::Thumbnail
        );
    }

    // Move focus to post 901 (idx 0, no media) via single-stroke `g` (`stream_top`)!
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::StreamFocusSynced {
            tab_id: tid,
            focused_idx: 1,
            sub_focus: None,
            scroll_y: 190.0,
        },
    );
    press_iced_key(&mut shell, KeyPressInput::char("g", DomainKeyCode::KeyG), false);
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| s.stream.focused_idx),
        Some(0),
        "Single-stroke `g` must jump immediately to top item (idx 0)"
    );

    // Press `E` (`toggle_all_inline_expand`) while focused on post 901 -> expands all visible images in stream (post 902's 2 tiles)!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("E", DomainKeyCode::KeyE).with_shift(),
        false,
    );
    {
        let tstate = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tstate");
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Fit,
            "E must expand all visible image tiles across the stream"
        );
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(1))),
            MediaExpansionMode::Fit
        );
    }
    // Press `E` again -> collapses all stream media!
    press_iced_key(
        &mut shell,
        KeyPressInput::char("E", DomainKeyCode::KeyE).with_shift(),
        false,
    );
    {
        let tstate = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .expect("tstate");
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Thumbnail
        );
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(902, Some(&XSubKey::MediaTile(1))),
            MediaExpansionMode::Thumbnail
        );
    }

    // Press `y` (`copy_post_text`) on post 901 -> copies post 901's text to clipboard!
    press_iced_key(&mut shell, KeyPressInput::char("y", DomainKeyCode::KeyY), false);
    assert_eq!(
        shell.shell_core().sandbox_clipboard(),
        Some(&ClipboardPayload::Text("Root ancestor post 901".to_string())),
        "`y` must copy focused XPost text to clipboard"
    );

    // Mouse Back (`ShellMessage::MouseBack(None)`) & Mouse Forward (`ShellMessage::MouseForward(None)`)
    // restore the jump recorded by `g` (`idx 1`, `scroll_y == 190.0`) and step forward back to `idx 0`!
    let _ = shell.update(scry_iced::ShellMessage::MouseBack(None));
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| (s.stream.focused_idx, s.stream.scroll_y)),
        Some((1, 190.0)),
        "MouseNav Back must step StreamJumpList backward identically to Ctrl+o"
    );
    let _ = shell.update(scry_iced::ShellMessage::MouseForward(None));
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tid))
            .map(|s| (s.stream.focused_idx, s.stream.scroll_y)),
        Some((0, 0.0)),
        "MouseNav Forward must step StreamJumpList forward identically to Ctrl+i"
    );

    // Verify `t` (`stream_align_top`), `b` (`stream_align_bottom`), `ArrowDown`/`ArrowUp` (`±80px`),
    // `Ctrl+d`/`Ctrl+u` (`±0.8 * viewport_height.max(400.0)`), nested-post `t`/`b` & `y`, and empty-text URL fallback!
    {
        let ws = shell.shell_core().workspace().clone();
        let mut media = scry_runtime::MediaStore::new();
        let mut tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs").clone();
        let core = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID).expect("core");
        if let Some(tab) = tabs.get_mut(tid) {
            tab.stream.focused_idx = 1; // post 902
            tab.stream.sub_focus = None;
            tab.stream.scroll_y = 100.0;
            tab.stream.viewport_height = 600.0;
        }
        let ctx = PluginUpdateContext {
            active_tab: Some(tid),
            ..Default::default()
        };

        let out_t = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_ALIGN_TOP.to_string()),
        );
        assert!(
            matches!(
                out_t.scroll_intents.as_slice(),
                [si] if si.op == ScrollOp::AlignItem {
                    item_key: 902,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                }
            ),
            "t must emit AlignEdge(top) for focused root card, got {:?}",
            out_t.scroll_intents
        );

        let out_b = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_ALIGN_BOTTOM.to_string()),
        );
        assert!(
            matches!(
                out_b.scroll_intents.as_slice(),
                [si] if si.op == ScrollOp::AlignItem {
                    item_key: 902,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top: false },
                }
            ),
            "b must emit AlignEdge(bottom) for focused root card, got {:?}",
            out_b.scroll_intents
        );

        // Nested card sub_focus `[902, 903]` -> `t` aligns sub_path `[902, 903]` and `y` copies post 903 text!
        let nested_path = XNestedPath::from_slice(&[902, 903]).expect("path");
        if let Some(tab) = tabs.get_mut(tid) {
            tab.stream.reply_tree.expand_targets(vec![902], [903]);
            tab.stream.sub_focus = Some(XSubKey::NestedPost {
                path: nested_path,
                media_tile: None,
            });
        }
        let out_nested_t = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_ALIGN_TOP.to_string()),
        );
        assert!(
            matches!(
                out_nested_t.scroll_intents.as_slice(),
                [si] if si.op == ScrollOp::AlignItem {
                    item_key: 902,
                    sub_path: Some(vec![902, 903]),
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                }
            ),
            "t on focused nested card must emit AlignEdge(top) with sub_path, got {:?}",
            out_nested_t.scroll_intents
        );

        let out_nested_y = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_COPY_TEXT.to_string()),
        );
        assert_eq!(
            out_nested_y.clipboard_write,
            Some(ClipboardPayload::Text(
                "Reply quoting ancestor 901 with spoiler_stub word".to_string()
            ))
        );

        // Empty text fallback -> canonical post URL!
        if let Some(tab) = tabs.get_mut(tid) {
            tab.stream.sub_focus = None;
            if let Some(p) = tab.find_post_mut(902) {
                p.text.clear();
            }
        }
        let out_url_y = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_COPY_TEXT.to_string()),
        );
        assert_eq!(
            out_url_y.clipboard_write,
            Some(ClipboardPayload::Text(format!("{origin}/focal_bob/status/902")))
        );

        // Scroll Down (+80), Scroll Up (-80), Page Down (+480 for 600px viewport), Page Up (-480)!
        let out_down = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_SCROLL_DOWN.to_string()),
        );
        assert_eq!(tabs.get(tid).map(|t| t.stream.scroll_y), Some(180.0));
        assert!(matches!(
            out_down.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::ScrollBy(80.0)
        ));

        let out_up = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_SCROLL_UP.to_string()),
        );
        assert_eq!(tabs.get(tid).map(|t| t.stream.scroll_y), Some(100.0));
        assert!(matches!(
            out_up.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::ScrollBy(-80.0)
        ));

        let out_pgdn = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_PAGE_DOWN.to_string()),
        );
        assert_eq!(tabs.get(tid).map(|t| t.stream.scroll_y), Some(580.0));
        assert!(matches!(
            out_pgdn.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::ScrollBy(480.0)
        ));

        let out_pgup = core.on_event(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_PAGE_UP.to_string()),
        );
        assert_eq!(tabs.get(tid).map(|t| t.stream.scroll_y), Some(100.0));
        assert!(matches!(
            out_pgup.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::ScrollBy(-480.0)
        ));

        // Direct PluginInputEvent::MouseNav { forward } check
        let _ = VIRTUAL_STREAM_CARD_SPACING;
        let mnav = core.on_input(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                media: &mut media,
            },
            PluginInputEvent::MouseNav { forward: false },
        );
        assert!(mnav.is_some());
    }

    // 2. egui BrowserShell: verify ArrowDown / PageDown scrolls viewport AND clamps focused_idx into viewport!
    let egui_sandbox = TestSandbox::new("x_shared_stream_parity_egui");
    let egui_profile = scry_egui::ShellProfile::sandboxed(
        "scry",
        "scry",
        false,
        egui_sandbox.path(),
    )
    .with_toolkit_id("egui");
    let egui_router = scry_egui::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_eg2; ct0=csrf_eg2; twid=u%3D4242", false);
    }
    let ctx = egui::Context::default();
    let short_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 220.0));
    egui_shell.submit_url("https://x.com/focal_bob/status/902");
    let mut sim_time = 1.0_f64;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        sim_time += 0.05;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(short_screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }
    let egui_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_tid");

    // Jump to top via single-stroke `g` -> focused_idx == 0, scroll_y == 0
    sim_time += 0.05;
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(short_screen),
            time: Some(sim_time),
            events: vec![egui::Event::Key {
                key: egui::Key::G,
                physical_key: Some(egui::Key::G),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    for _ in 0..4 {
        sim_time += 0.2;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(short_screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }
    assert_eq!(
        egui_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(egui_tid))
            .map(|s| s.stream.focused_idx),
        Some(0)
    );

    // Press PageDown -> viewport scrolls down and clamps focused_idx > 0 into the visible viewport!
    sim_time += 0.05;
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(short_screen),
            time: Some(sim_time),
            events: vec![egui::Event::Key {
                key: egui::Key::PageDown,
                physical_key: Some(egui::Key::PageDown),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    for _ in 0..6 {
        sim_time += 0.2;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(short_screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }
    let (clamped_idx, after_pgdn_y) = egui_shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(egui_tid))
        .map(|s| (s.stream.focused_idx, s.stream.scroll_y))
        .expect("egui state");
    assert!(
        after_pgdn_y > 40.0 && clamped_idx > 0,
        "PageDown in XEguiView must scroll viewport (y={after_pgdn_y}) and clamp focused_idx ({clamped_idx}) into view"
    );
}

#[tokio::test]
async fn test_x_multi_image_expand_scrolls_selected_tile_not_first() {
    use scry_plugin_x::client::conversation::ConversationFetchOutcome;
    use scry_plugin_x::model::post::{
        ConversationThreadData, XAuthor, XMediaAttachment, XMediaKind, XPost,
    };

    let sb_dir = TestSandbox::new("x_multi_image_scroll_selected");
    let egui_profile =
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, sb_dir.path())
            .with_toolkit_id("egui");
    let egui_router = scry_egui::ViewRouter::new().with_plugin(
        XPlugin::new().with_endpoints(XEndpoints::with_loopback_base("http://127.0.0.1:1")),
    );
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 620.0));

    egui_shell.submit_url("https://x.com/rustlang/status/9500");
    let mut sim_time = 1.0_f64;
    sim_time += 0.05;
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(sim_time),
            ..Default::default()
        },
    );
    let tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab");

    let mk_img = |idx: u8| XMediaAttachment {
        media_id: format!("m_9500_{idx}"),
        kind: XMediaKind::Image,
        thumb_url: format!("http://127.0.0.1:1/media/m_9500_{idx}?name=small"),
        full_urls: vec![format!("http://127.0.0.1:1/media/m_9500_{idx}?name=orig")],
        video_mp4_url: None,
        alt_text: None,
        width: Some(900),
        height: Some(500),
        thumb_key: None,
        full_key: None,
    };

    let author = XAuthor {
        rest_id: "100".to_string(),
        name: "Rust".to_string(),
        handle: "rustlang".to_string(),
        avatar_url: None,
        bio: String::new(),
        verified: true,
        protected: false,
    };
    let multi_post = XPost {
        status_id: 9500,
        author: author.clone(),
        text: "Four-image post testing per-tile scroll alignment".to_string(),
        is_note_tweet: false,
        created_at_unix: 1_725_000_000,
        created_at_display: "1h".to_string(),
        in_reply_to_status_id: None,
        in_reply_to_handle: None,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: vec![mk_img(0), mk_img(1), mk_img(2), mk_img(3)],
        quoted_post: None,
        poll: None,
        community_note: None,
        reply_count: 2,
        repost_count: 5,
        like_count: 10,
        bookmark_count: 0,
        view_count: Some(100),
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        is_tombstone: false,
        deleted: false,
    };

    let mut replies = Vec::new();
    for i in 1..15_u64 {
        let mut p = multi_post.clone();
        p.status_id = 9500 + i;
        p.media.clear();
        p.text = format!("Trailing reply #{i}\nLine 2\nLine 3\nLine 4");
        replies.push((p, 1));
    }

    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: tid,
            status_id: 9500,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: ConversationThreadData {
                    focal_status_id: 9500,
                    ancestors: Vec::new(),
                    focal_post: Some(multi_post),
                    replies,
                    reply_cursors: Vec::new(),
                    bottom_cursor: None,
                },
                auth_recovery: None,
            })),
        },
    );

    for _ in 0..4 {
        sim_time += 0.05;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }

    // 1. Expand tile 0 & tile 1 first so tile 2 sits well below the 620px viewport!
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ActivateMediaTile {
            tab_id: tid,
            status_id: 9500,
            tile_idx: 0,
        },
    );
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ActivateMediaTile {
            tab_id: tid,
            status_id: 9500,
            tile_idx: 1,
        },
    );
    for _ in 0..5 {
        sim_time += 0.05;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }

    // Snap back to top (`g`) so scroll_y == 0 while tiles 0 & 1 are tall (~480px each)
    sim_time += 0.05;
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(sim_time),
            events: vec![egui::Event::Key {
                key: egui::Key::G,
                physical_key: Some(egui::Key::G),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    for _ in 0..4 {
        sim_time += 0.05;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }
    let y_at_top = egui_shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(tid))
        .map_or(-1.0, |s| s.stream.scroll_y);
    assert!(y_at_top < 5.0, "expected scroll_y near 0 after `g`, got {y_at_top}");

    // 2. Activate tile 2 (the 3rd image!) -> must scroll down past expanded tiles 0 & 1 (`scroll_y > 450`)
    // rather than aligning the top of the CardMediaGrid (`tile 0`)!
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ActivateMediaTile {
            tab_id: tid,
            status_id: 9500,
            tile_idx: 2,
        },
    );
    for _ in 0..6 {
        sim_time += 0.05;
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
    }
    let y_after_tile2 = egui_shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(tid))
        .map_or(0.0, |s| s.stream.scroll_y);
    assert!(
        y_after_tile2 > 450.0,
        "Expanding 3rd image (`tile_idx = 2`) in XEguiView must scroll tile 2 into view (`scroll_y > 450`), got scroll_y = {y_after_tile2:.1}"
    );
}
