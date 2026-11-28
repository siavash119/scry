#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use bough_core::{
    AuthRecoveryKind, DomainKeyCode, KeyPressInput, MediaExpansionMode, ShellCommand, TestSandbox,
};
use bough_plugin_x::client::XEndpoints;
use bough_plugin_x::{ConversationDisplayMode, XMessage, XPlugin, XSubKey, X_PLUGIN_ID};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(40, 30, image::Rgba([30, 120, 220, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

fn make_large_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(1200, 900, image::Rgba([220, 90, 40, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode large png");
    buf.into_inner()
}

async fn spawn_thread_mock_server() -> (String, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let req_counter = Arc::new(Mutex::new(0usize));
    let counter_clone = Arc::clone(&req_counter);

    let mut key_bytes = [0x11u8; 48];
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
    let small_png = make_tiny_png();
    let orig_png = make_large_png();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let cnt = Arc::clone(&counter_clone);
            let html = signing_html.clone();
            let spng = small_png.clone();
            let opng = orig_png.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let mut total = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") || total == buf.len() {
                        break;
                    }
                }
                *cnt.lock().expect("lock") += 1;
                let raw = String::from_utf8_lossy(&buf[..total]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = path.split('?').next().unwrap_or(path);

                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.into_bytes()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.starts_with("/media/") || path_only.contains("_thumb/") => {
                        if path.contains("name=orig") {
                            (200, "image/png", opng)
                        } else {
                            (200, "image/png", spng)
                        }
                    }
                    "/tweet-result" => {
                        let j = serde_json::json!({
                            "id_str": "200",
                            "text": "Guest focal post 200",
                            "created_at": "2026-11-28T05:02:00.000Z",
                            "in_reply_to_status_id_str": "100",
                            "in_reply_to_screen_name": "alice_anc",
                            "user": {"id_str": "u2", "name": "Focal Rust", "screen_name": "focal_rust"},
                            "parent": {
                                "id_str": "100",
                                "text": "Guest ancestor 100",
                                "created_at": "2026-11-28T05:00:00.000Z",
                                "user": {"id_str": "u1", "name": "Alice Ancestor", "screen_name": "alice_anc"}
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    "/i/status/200" => {
                        let ld = serde_json::json!({
                            "@context": "https://schema.org",
                            "@type": "SocialMediaPosting",
                            "identifier": "200",
                            "articleBody": "Guest focal post 200",
                            "datePublished": "2026-11-28T05:02:00.000Z",
                            "author": {"@type": "Person", "name": "Focal Rust", "additionalName": "focal_rust"},
                            "comment": [
                                {"@type": "SocialMediaPosting", "identifier": "301", "articleBody": "SSR preview reply 1", "datePublished": "2026-11-28T05:03:00.000Z", "author": {"name": "R1", "additionalName": "r1"}},
                                {"@type": "SocialMediaPosting", "identifier": "302", "articleBody": "SSR preview reply 2", "datePublished": "2026-11-28T05:04:00.000Z", "author": {"name": "R2", "additionalName": "r2"}},
                                {"@type": "SocialMediaPosting", "identifier": "303", "articleBody": "SSR preview reply 3", "datePublished": "2026-11-28T05:05:00.000Z", "author": {"name": "R3", "additionalName": "r3"}}
                            ]
                        });
                        let ssr_html = format!(r#"<!doctype html><html><head><script type="application/ld+json">{ld}</script></head><body></body></html>"#);
                        (200, "text/html", ssr_html.into_bytes())
                    }
                    _ if path_only.ends_with("/TweetDetail") => {
                        if path.contains("cursor_expand_branch") {
                            let exp = serde_json::json!({
                                "data": {
                                    "threaded_conversation_with_injections_v2": {
                                        "instructions": [{
                                            "type": "TimelineAddToModule",
                                            "moduleItems": [{
                                                "entryId": "conversationthread-300-tweet-305",
                                                "item": {
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "305",
                                                                "core": {"user_results": {"result": {"rest_id": "u5", "legacy": {"name": "Expanded Author", "screen_name": "expanded_dev", "description": ""}}}},
                                                                "legacy": {
                                                                    "id_str": "305",
                                                                    "full_text": "Newly expanded hidden reply 305",
                                                                    "created_at": "Sat Nov 28 05:04:00 +0000 2026",
                                                                    "in_reply_to_status_id_str": "300",
                                                                    "in_reply_to_screen_name": "bob_reply"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }]
                                        }]
                                    }
                                }
                            });
                            (200, "application/json", exp.to_string().into_bytes())
                        } else {
                            let detail = serde_json::json!({
                                "data": {
                                    "threaded_conversation_with_injections_v2": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [
                                                {
                                                    "entryId": "tweet-100",
                                                    "content": {
                                                        "entryType": "TimelineTimelineItem",
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "100",
                                                                    "core": {"user_results": {"result": {"rest_id": "u1", "legacy": {"name": "Alice Ancestor", "screen_name": "alice_anc", "description": ""}}}},
                                                                    "legacy": {
                                                                        "id_str": "100",
                                                                        "full_text": "Upstream ancestor 100",
                                                                        "created_at": "Sat Nov 28 05:00:00 +0000 2026"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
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
                                                                    "core": {"user_results": {"result": {"rest_id": "u2", "legacy": {"name": "Focal Rust", "screen_name": "focal_rust", "description": ""}}}},
                                                                    "note_tweet": {"note_tweet_results": {"result": {"text": "Focal NoteTweet 200 full body text without truncation!"}}},
                                                                    "quoted_status_result": {
                                                                        "result": {
                                                                            "__typename": "Tweet",
                                                                            "rest_id": "100",
                                                                            "core": {"user_results": {"result": {"rest_id": "u1", "legacy": {"name": "Alice Ancestor", "screen_name": "alice_anc", "description": ""}}}},
                                                                            "legacy": {"id_str": "100", "full_text": "Upstream ancestor 100", "created_at": "Sat Nov 28 05:00:00 +0000 2026"}
                                                                        }
                                                                    },
                                                                    "card": {
                                                                        "legacy": {
                                                                            "name": "poll2choice_text_only",
                                                                            "binding_values": [
                                                                                {"key": "choice1_label", "value": {"string_value": "Rust"}},
                                                                                {"key": "choice1_count", "value": {"string_value": "80"}},
                                                                                {"key": "choice2_label", "value": {"string_value": "C++"}},
                                                                                {"key": "choice2_count", "value": {"string_value": "20"}},
                                                                                {"key": "counts_are_final", "value": {"boolean_value": true}}
                                                                            ]
                                                                        }
                                                                    },
                                                                    "legacy": {
                                                                        "id_str": "200",
                                                                        "full_text": "Short...",
                                                                        "created_at": "Sat Nov 28 05:02:00 +0000 2026",
                                                                        "in_reply_to_status_id_str": "100",
                                                                        "in_reply_to_screen_name": "alice_anc",
                                                                        "extended_entities": {
                                                                            "media": [
                                                                                {"id_str": "m1", "type": "photo", "media_url_https": "https://pbs.twimg.com/media/p1.png", "original_info": {"width": 1200, "height": 900}},
                                                                                {"id_str": "m2", "type": "photo", "media_url_https": "https://pbs.twimg.com/media/p2.png", "original_info": {"width": 1200, "height": 900}},
                                                                                {"id_str": "m3", "type": "video", "media_url_https": "https://pbs.twimg.com/ext_tw_video_thumb/v3.png", "original_info": {"width": 1280, "height": 720}, "video_info": {"variants": [{"bitrate": 2000000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext_tw_video/v3.mp4"}]}}
                                                                            ]
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "conversationthread-300",
                                                    "content": {
                                                        "entryType": "TimelineTimelineModule",
                                                        "items": [
                                                            {
                                                                "entryId": "conversationthread-300-tweet-300",
                                                                "item": {
                                                                    "itemContent": {
                                                                        "itemType": "TimelineTweet",
                                                                        "tweet_results": {
                                                                            "result": {
                                                                                "__typename": "Tweet",
                                                                                "rest_id": "300",
                                                                                "core": {"user_results": {"result": {"rest_id": "u3", "legacy": {"name": "Bob Reply", "screen_name": "bob_reply", "description": ""}}}},
                                                                                "quoted_status_result": {
                                                                                    "result": {
                                                                                        "__typename": "Tweet",
                                                                                        "rest_id": "999999",
                                                                                        "core": {"user_results": {"result": {"rest_id": "u9", "legacy": {"name": "External Author", "screen_name": "ext_author", "description": ""}}}},
                                                                                        "legacy": {"id_str": "999999", "full_text": "Out-of-stream quoted post", "created_at": "Sat Nov 28 04:00:00 +0000 2026"}
                                                                                    }
                                                                                },
                                                                                "legacy": {
                                                                                    "id_str": "300",
                                                                                    "full_text": "Later reply 300 at 05:10",
                                                                                    "created_at": "Sat Nov 28 05:10:00 +0000 2026",
                                                                                    "in_reply_to_status_id_str": "200",
                                                                                    "in_reply_to_screen_name": "focal_rust"
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            },
                                                            {
                                                                "entryId": "conversationthread-300-cursor-1",
                                                                "item": {
                                                                    "itemContent": {
                                                                        "itemType": "TimelineTimelineCursor",
                                                                        "cursorType": "ShowMoreThreads",
                                                                        "value": "cursor_expand_branch",
                                                                        "displayTreatment": {"actionText": "Show more replies"}
                                                                    }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                },
                                                {
                                                    "entryId": "conversationthread-301",
                                                    "content": {
                                                        "entryType": "TimelineTimelineModule",
                                                        "items": [{
                                                            "entryId": "conversationthread-301-tweet-301",
                                                            "item": {
                                                                "itemContent": {
                                                                    "itemType": "TimelineTweet",
                                                                    "tweet_results": {
                                                                        "result": {
                                                                            "__typename": "Tweet",
                                                                            "rest_id": "301",
                                                                            "core": {"user_results": {"result": {"rest_id": "u4", "legacy": {"name": "Carol Early", "screen_name": "carol_early", "description": ""}}}},
                                                                            "legacy": {
                                                                                "id_str": "301",
                                                                                "full_text": "Earlier reply 301 at 05:03",
                                                                                "created_at": "Sat Nov 28 05:03:00 +0000 2026",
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
    (format!("http://{addr}"), req_counter)
}

#[tokio::test]
async fn iced_browser_shell_renders_authenticated_and_private_conversation_threads_end_to_end() {
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;

    let (base, _) = spawn_thread_mock_server().await;
    let sandbox = TestSandbox::new("iced_x_conversation_e2e");
    let profile = bough_runtime::ShellProfile::sandboxed("bough", "Bough", false, &sandbox);

    let x_plugin = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base));
    x_plugin
        .cookie_store
        .import_from_raw_str("Cookie: auth_token=iced_auth_tok; ct0=iced_csrf", false);
    x_plugin.cookie_store.save().ok();

    let router = bough_iced::ViewRouter::new().with_plugin(x_plugin);
    let (mut shell, _) = bough_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();

    // Seed cookie after init (since init reloads cookies.json from plugin_data_dir)
    if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=iced_auth_tok; ct0=iced_csrf", false);
        core.cookie_store.save().expect("save cookies");
    }

    // Open fxtwitter mirror URL -> normalized to https://x.com/focal_rust/status/200
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged(
            "https://fxtwitter.com/focal_rust/status/200".to_string(),
        ),
    ));
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;

    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active x tab");
    assert_eq!(
        shell.active_url_input(),
        "https://x.com/focal_rust/status/200"
    );

    // 1. Verify focal XPost (index 1 after ancestor 100) is auto-focused!
    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let tstate = tabs.get(tab_id).expect("tab state");
        assert_eq!(tstate.stream.focused_idx, 1, "focal XPost must be auto-focused");
        assert_eq!(tstate.display_mode, ConversationDisplayMode::ThreadedTree);
    }

    // 2. Press '1' to expand image tile 0 inline (`Fit`), then 'z' to toggle `1:1` (`FullResolution`) zoom,
    //    and press '3' on video tile 2 to launch ExternalMediaPlayer safely in sandbox!
    let press_char = |shell: &mut bough_iced::BrowserShell, ch: char, ctrl: bool| {
        let code = match ch {
            '1' => DomainKeyCode::Digit1,
            '2' => DomainKeyCode::Digit2,
            '3' => DomainKeyCode::Digit3,
            '4' => DomainKeyCode::Digit4,
            'z' => DomainKeyCode::KeyZ,
            't' => DomainKeyCode::KeyT,
            'o' => DomainKeyCode::KeyO,
            'i' => DomainKeyCode::KeyI,
            _ => DomainKeyCode::Other,
        };
        let mut input = KeyPressInput::char(ch.to_string(), code);
        if ctrl {
            input = input.with_ctrl();
        }
        let _ = shell.update(bough_iced::ShellMessage::KeyPressed {
            window_id: None,
            input,
            is_input_focused: false,
        });
    };
    press_char(&mut shell, '1', false);
    shell.settle_plugin_tasks_async().await;
    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let tstate = tabs.get(tab_id).expect("tab state");
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(200, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Fit
        );
    }

    press_char(&mut shell, 'z', false);
    shell.settle_plugin_tasks_async().await;
    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let tstate = tabs.get(tab_id).expect("tab state");
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(200, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::FullResolution
        );
    }

    press_char(&mut shell, '3', false);
    shell.settle_plugin_tasks_async().await;
    assert!(
        shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .and_then(|c| c.last_external_media_played.as_deref())
            .is_some_and(|u| u.ends_with("v3.mp4")),
        "pressing '3' on video tile must play highest-bitrate MP4 in ExternalMediaPlayer"
    );

    // 3. Activate in-stream QuotePost (200 quotes 100) -> jumps focus to index 0 and records in StreamJumpList;
    //    Ctrl+o jumps back to 200 (index 1); Ctrl+i jumps forward to 100 (index 0)!
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ActivateQuotedPost {
            tab_id,
            origin_status_id: 200,
            quoted_status_id: 100,
            quoted_author_handle: "alice_anc".to_string(),
        },
    );
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .get(tab_id)
            .unwrap()
            .stream
            .focused_idx,
        0
    );
    press_char(&mut shell, 'o', true); // Ctrl+o jump back
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .get(tab_id)
            .unwrap()
            .stream
            .focused_idx,
        1
    );
    press_char(&mut shell, 'i', true); // Ctrl+i jump forward
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .get(tab_id)
            .unwrap()
            .stream
            .focused_idx,
        0
    );

    // 4. Out-of-stream QuotePost (300 quotes 999999) opens a child ConversationThread tab!
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ActivateQuotedPost {
            tab_id,
            origin_status_id: 300,
            quoted_status_id: 999_999,
            quoted_author_handle: "ext_author".to_string(),
        },
    );
    let child_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("child tab");
    assert_ne!(child_tid, tab_id);
    assert_eq!(
        shell.active_url_input(),
        "https://x.com/ext_author/status/999999"
    );
    // Switch back to parent tab 200
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::TabSelected(tab_id),
    ));

    // 5. Expand inline "Show more replies" cursor & toggle Threaded Tree <-> Flat Chronological ('t')
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ExpandReplyCursor {
            tab_id,
            cursor: "cursor_expand_branch".to_string(),
        },
    );
    shell.settle_plugin_tasks_async().await;
    press_char(&mut shell, 't', false);
    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).unwrap();
        let tstate = tabs.get(tab_id).unwrap();
        assert_eq!(tstate.display_mode, ConversationDisplayMode::FlatChronological);
        assert!(
            tstate
                .thread
                .as_ref()
                .unwrap()
                .contains_status(305),
            "inline reply cursor expansion must insert reply 305"
        );
    }

    // Headless tiny-skia layout verification for authenticated thread
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
    )
    .await
    .expect("headless renderer");
    {
        let mut elem = shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 840.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }

    // 6. Stash a normal closed tab first, then open and close a PrivateTab (`AllPrivateClosed`):
    //    private stashed controller MUST be evicted while normal closed-tab stash is preserved and
    //    restored on `ReopenClosedTab`!
    let normal_to_stash = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("normal active tab");
    let _ = shell.update(bough_iced::ShellMessage::ShellCmd(
        ShellCommand::CloseActiveTab,
    ));
    assert!(
        shell
            .plugin_view::<bough_plugin_x::XIcedView>(X_PLUGIN_ID)
            .is_some_and(|v| v.has_stashed_tab(normal_to_stash)),
        "Closed normal X tab must be stashed in XIcedView"
    );

    // Open PrivateWindow (`NewPrivateWindow`) -> withholds AccountCookies, reconstructs Syndication + SSR, renders AuthRecoveryBanner
    let _ = shell.update(bough_iced::ShellMessage::ShellCmd(
        ShellCommand::NewPrivateWindow,
    ));
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/focal_rust/status/200".to_string(),
        ),
    ));
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;

    let priv_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("private tab");
    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).unwrap();
        let pstate = tabs.get(priv_tid).unwrap();
        assert_eq!(
            pstate.auth_recovery.as_ref().map(|r| r.kind),
            Some(AuthRecoveryKind::GuestPartialReplies)
        );
        assert_eq!(pstate.thread.as_ref().unwrap().replies.len(), 3);
    }
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::OpenAuthRecoveryBrowser(priv_tid),
    );
    assert!(
        shell
            .external_urls_launched()
            .iter()
            .any(|u| u.starts_with("https://x.com/")),
        "AuthRecoveryBanner Open in Browser must record external launch"
    );

    {
        let mut elem = shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 840.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }

    // Close the sole PrivateTab -> triggers `AllPrivateClosed`
    let _ = shell.update(bough_iced::ShellMessage::ShellCmd(
        ShellCommand::CloseActiveTab,
    ));
    {
        let view = shell
            .plugin_view::<bough_plugin_x::XIcedView>(X_PLUGIN_ID)
            .expect("XIcedView");
        assert!(
            !view.has_stashed_tab(priv_tid),
            "Private stashed controller must be evicted on AllPrivateClosed"
        );
        assert!(
            view.has_stashed_tab(normal_to_stash),
            "Normal closed-tab stashed controller must survive AllPrivateClosed"
        );
    }

    // ReopenClosedTab -> restores `normal_to_stash` and pops its stashed controller back to live!
    let _ = shell.update(bough_iced::ShellMessage::ShellCmd(
        ShellCommand::ReopenClosedTab,
    ));
    {
        let view = shell
            .plugin_view::<bough_plugin_x::XIcedView>(X_PLUGIN_ID)
            .expect("XIcedView");
        assert!(
            !view.has_stashed_tab(normal_to_stash) && view.has_live_tab(normal_to_stash),
            "Reopening closed normal X tab must pop and restore its stashed controller"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn egui_browser_shell_renders_authenticated_and_guest_conversation_threads_with_full_parity() {
    let (base, _) = spawn_thread_mock_server().await;
    let sandbox = TestSandbox::new("egui_x_conversation_e2e");
    let profile = bough_runtime::ShellProfile::sandboxed("bough", "Bough", false, &sandbox)
        .with_toolkit_id("egui");

    let x_plugin = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base));
    let router = bough_egui::ViewRouter::new().with_plugin(x_plugin);
    let mut shell = bough_egui::BrowserShell::new(profile, router);

    if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=egui_auth_tok; ct0=egui_csrf", false);
        core.cookie_store.save().expect("save cookies");
    }

    let ctx = egui::Context::default();
    shell.install_loaders(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));

    async fn pump_frames(
        shell: &mut bough_egui::BrowserShell,
        ctx: &egui::Context,
        screen: egui::Rect,
    ) {
        for _ in 0..25 {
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

    shell.submit_url("https://vxtwitter.com/focal_rust/status/200");
    pump_frames(&mut shell, &ctx, screen).await;

    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active egui x tab");

    // 1. Focal post auto-focused (index 1) + NoteTweet + 3 media tiles + poll + quote
    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let tstate = tabs.get(tab_id).expect("tab state");
        assert!(tstate.thread.is_some(), "egui thread must finish loading");
        assert_eq!(tstate.stream.focused_idx, 1, "egui focal post must be auto-focused");
    }

    // 2. Press '1' + 'z' + 't' in egui headless input and verify per-tile inline expand, 1:1 zoom, and Flat mode!
    let send_egui_key =
        |shell: &mut bough_egui::BrowserShell, ctx: &egui::Context, key: egui::Key, text: &str| {
            let mut events = vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }];
            if !text.is_empty() {
                events.push(egui::Event::Text(text.to_string()));
            }
            shell.run_headless_frame(
                ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
            );
        };

    send_egui_key(&mut shell, &ctx, egui::Key::Num1, "1");
    pump_frames(&mut shell, &ctx, screen).await;
    send_egui_key(&mut shell, &ctx, egui::Key::Z, "z");
    pump_frames(&mut shell, &ctx, screen).await;
    send_egui_key(&mut shell, &ctx, egui::Key::T, "t");
    pump_frames(&mut shell, &ctx, screen).await;

    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let tstate = tabs.get(tab_id).expect("tab state");
        assert_eq!(
            tstate
                .stream
                .media_expansion_mode(200, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::FullResolution
        );
        assert_eq!(tstate.display_mode, ConversationDisplayMode::FlatChronological);
    }

    // 3. Logged-out session on egui renders Syndication + SSR + AuthRecoveryBanner
    if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.shared().clear_all();
    }
    shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::RefreshTab(tab_id));
    pump_frames(&mut shell, &ctx, screen).await;

    {
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("x tabs");
        let tstate = tabs.get(tab_id).expect("tab state");
        assert_eq!(
            tstate.auth_recovery.as_ref().map(|r| r.kind),
            Some(AuthRecoveryKind::GuestPartialReplies)
        );
    }
    shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::OpenAuthRecoveryBrowser(tab_id));
    let banner_out = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
    );
    let mut banner_texts = Vec::new();
    fn collect_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    collect_shape_texts(s, out);
                }
            }
            _ => {}
        }
    }
    for s in &banner_out.shapes {
        collect_shape_texts(&s.shape, &mut banner_texts);
    }
    let banner_joined = banner_texts.join("\n");
    assert!(banner_joined.contains("Open in Browser"));
    assert!(banner_joined.contains("Import Cookies from Browser"));
    assert!(
        !banner_joined.contains("Paste from Clipboard") && !banner_joined.contains("↻ Retry"),
        "AuthRecoveryBanner must only render explanation + Open in Browser + Import Cookies from Browser, got:\n{banner_joined}"
    );
    assert!(
        shell
            .recorded_external_urls()
            .iter()
            .any(|u| u.starts_with("https://x.com/"))
    );

    // 4. Verify XEguiView stashed stream lifecycle preserves normal closed-tab stashes across AllPrivateClosed
    {
        use bough_egui::PluginView as _;
        let mut ev = bough_plugin_x::XEguiView::new();
        let norm_id: bough_core::TabId = 11;
        let priv_id: bough_core::TabId = 22;
        ev.on_scroll_intent(&bough_egui::ScrollIntent {
            tab_id: norm_id,
            scroller: bough_runtime::StreamScrollerKind::Primary,
            op: bough_runtime::ScrollOp::SnapTop,
        });
        ev.on_scroll_intent(&bough_egui::ScrollIntent {
            tab_id: priv_id,
            scroller: bough_runtime::StreamScrollerKind::Primary,
            op: bough_runtime::ScrollOp::SnapTop,
        });
        ev.on_tab_stashed(norm_id, false);
        ev.on_tab_stashed(priv_id, true);
        assert!(ev.has_stashed_tab(norm_id) && ev.has_stashed_tab(priv_id));
        ev.on_all_private_closed();
        assert!(
            !ev.has_stashed_tab(priv_id) && ev.has_stashed_tab(norm_id),
            "XEguiView::on_all_private_closed must evict only private stashed streams"
        );
    }
}
