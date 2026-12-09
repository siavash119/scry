#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::Arc;

use base64::Engine as _;
use scry_core::{DomainKeyCode, KeyPressInput, MediaExpansionMode, TestSandbox};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::{
    XFilterAction, XFilterKind, XFilterRule, XMessage, XPlugin, XStreamItem, XSubKey, X_PLUGIN_ID,
};
use scry_runtime::{PluginCore, SettingsEvent, ShellSettingsMessage};
use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(48, 36, image::Rgba([45, 135, 225, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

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

async fn spawn_filter_and_blur_mock_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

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
    let png = Arc::new(make_tiny_png());

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            let png = Arc::clone(&png);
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
                    ("GET", _) if p.starts_with("/media/") => (200, "image/png", (*png).clone()),
                    ("GET", _) if p.ends_with("/HomeLatestTimeline") => {
                        let entries = vec![
                            // 1. Clean post on #cryptography (must NOT match #crypto hashtag filter!)
                            serde_json::json!({
                                "entryId": "tweet-501",
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "501",
                                                "core": {"user_results": {"result": {"rest_id": "u501", "legacy": {"name": "Alice Security", "screen_name": "alice_sec", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "501",
                                                    "full_text": "Deep dive into #cryptography primitives in Rust",
                                                    "created_at": "Sat Nov 28 08:01:00 +0000 2026"
                                                }
                                            }
                                        }
                                    }
                                }
                            }),
                            // 2. Keyword spam post -> Hide
                            serde_json::json!({
                                "entryId": "tweet-502",
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "502",
                                                "core": {"user_results": {"result": {"rest_id": "u502", "legacy": {"name": "Promo Guy", "screen_name": "promo_guy", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "502",
                                                    "full_text": "Claim your FREE AIRDROP token today!",
                                                    "created_at": "Sat Nov 28 08:02:00 +0000 2026"
                                                }
                                            }
                                        }
                                    }
                                }
                            }),
                            // 3. Hashtag #ad post -> CollapseStub
                            serde_json::json!({
                                "entryId": "tweet-503",
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "503",
                                                "core": {"user_results": {"result": {"rest_id": "u503", "legacy": {"name": "Sponsor Co", "screen_name": "sponsor_co", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "503",
                                                    "full_text": "Try our cloud IDE now #Ad for teams",
                                                    "created_at": "Sat Nov 28 08:03:00 +0000 2026"
                                                }
                                            }
                                        }
                                    }
                                }
                            }),
                            // 4. Regex match post -> CollapseStub
                            serde_json::json!({
                                "entryId": "tweet-504",
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "504",
                                                "core": {"user_results": {"result": {"rest_id": "u504", "legacy": {"name": "Spoiler Acct", "screen_name": "movie_fan", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "504",
                                                    "full_text": "Episode 9 SPOILER ALERT ending revealed",
                                                    "created_at": "Sat Nov 28 08:04:00 +0000 2026"
                                                }
                                            }
                                        }
                                    }
                                }
                            }),
                            // 5. Handle match post -> Hide
                            serde_json::json!({
                                "entryId": "tweet-505",
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "505",
                                                "core": {"user_results": {"result": {"rest_id": "u505", "legacy": {"name": "Noisy Bot", "screen_name": "noisy_bot", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "505",
                                                    "full_text": "Automated hourly status ping",
                                                    "created_at": "Sat Nov 28 08:05:00 +0000 2026"
                                                }
                                            }
                                        }
                                    }
                                }
                            }),
                            // 6. Repost item (filtered when Hide Reposts is toggled)
                            serde_json::json!({
                                "entryId": "tweet-506",
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "9506",
                                                "core": {"user_results": {"result": {"rest_id": "u_rt", "legacy": {"name": "Bob Reposter", "screen_name": "bob_rt", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "9506",
                                                    "full_text": "RT @carol: Pure text reposted insight",
                                                    "created_at": "Sat Nov 28 08:06:00 +0000 2026",
                                                    "retweeted_status_result": {
                                                        "result": {
                                                            "__typename": "Tweet",
                                                            "rest_id": "506",
                                                            "core": {"user_results": {"result": {"rest_id": "u506", "legacy": {"name": "Carol Dev", "screen_name": "carol", "description": ""}}}},
                                                            "legacy": {
                                                                "id_str": "506",
                                                                "full_text": "Pure text reposted insight",
                                                                "created_at": "Sat Nov 28 07:30:00 +0000 2026"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }),
                            // 7. Sensitive media post (`possibly_sensitive: true`)
                            serde_json::json!({
                                "entryId": "tweet-507",
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "507",
                                                "core": {"user_results": {"result": {"rest_id": "u507", "legacy": {"name": "Art Account", "screen_name": "art_post", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "507",
                                                    "full_text": "Sensitive photo attachment post",
                                                    "created_at": "Sat Nov 28 08:07:00 +0000 2026",
                                                    "possibly_sensitive": true,
                                                    "extended_entities": {
                                                        "media": [{
                                                            "id_str": "m507",
                                                            "type": "photo",
                                                            "media_url_https": "https://pbs.twimg.com/media/m507.png",
                                                            "original_info": {"width": 800, "height": 600}
                                                        }]
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }),
                        ];
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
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

    format!("http://{addr}")
}

#[tokio::test]
async fn x_filter_rules_hide_and_collapse_stub_view_toggles_and_sensitive_blur_work_across_iced_and_egui() {
    let origin = spawn_filter_and_blur_mock_server().await;

    // --- Part A: Iced BrowserShell Seam ---
    let iced_sandbox = TestSandbox::new("iced_x_filters_and_blur");
    let iced_profile =
        scry_iced::ShellProfile::sandboxed("scry", "scry", false, iced_sandbox.path());
    let plugin_iced = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    plugin_iced.cookie_store.import_from_raw_str(
        "auth_token=tok_flt; ct0=csrf_flt; twid=u%3D4242",
        false,
    );
    assert!(
        plugin_iced
            .settings_sections()
            .iter()
            .any(|s| s.id == "filters" && s.label == "Filters"),
        "XPlugin must contribute a declarative 'Filters' settings section"
    );

    let iced_router = scry_iced::ViewRouter::new().with_plugin(plugin_iced);
    let (mut iced_shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
    iced_shell.enable_headless_task_capture();
    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_flt; ct0=csrf_flt; twid=u%3D4242",
            false,
        );
    }

    // Configure 4 XFilterRules (Keyword Hide, Hashtag CollapseStub, Regex CollapseStub, Handle Hide + Hashtag boundary check)
    // plus verify invalid regex draft does not panic!
    for msg in [
        XMessage::SetFilterDraftKind(XFilterKind::Regex),
        XMessage::SetFilterDraftPattern("[unclosed(".to_string()),
        XMessage::AddDraftFilterRule,
        XMessage::AddFilterRule(XFilterRule::keyword("free airdrop", XFilterAction::Hide)),
        XMessage::AddFilterRule(XFilterRule::hashtag("#crypto", XFilterAction::Hide)),
        XMessage::AddFilterRule(XFilterRule::hashtag("#ad", XFilterAction::CollapseStub)),
        XMessage::AddFilterRule(XFilterRule::regex(
            r"/episode\s+\d+\s+spoiler/i",
            XFilterAction::CollapseStub,
        )),
        XMessage::AddFilterRule(XFilterRule::handle("@noisy_bot", XFilterAction::Hide)),
    ] {
        let _ = iced_shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, msg);
    }
    assert_eq!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .expect("x")
            .settings
            .filter_rules
            .len(),
        5,
        "Invalid regex draft must be rejected while valid Keyword, Hashtag, Regex, and Handle rules are saved"
    );

    // Render declarative x:filters section in Iced SettingsWindow without panic
    let _ = iced_shell.open_settings(Some("x:filters"));
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
    )
    .await
    .expect("headless renderer");
    {
        let mut settings_el = iced_shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut settings_el);
        settings_el.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(900.0, 660.0)),
        );
        assert!(tree.size.width > 0.0);
    }
    let _ = iced_shell.close_settings_window();

    // Open HomeTimeline
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    iced_shell.settle_plugin_tasks_async().await;
    iced_shell.settle_plugin_tasks_async().await;

    let tab_id = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tab_id");

    // Verify projected items:
    // - 501 (#cryptography) KEPT as Post (not falsely matched by #crypto!)
    // - 502 ("FREE AIRDROP") HIDDEN
    // - 503 ("#Ad") COLLAPSED STUB
    // - 504 ("Episode 9 SPOILER") COLLAPSED STUB
    // - 505 (@noisy_bot) HIDDEN
    // - 506 (Repost) KEPT initially
    // - 507 (Sensitive media) KEPT
    {
        let core = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        let tab = iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab");
        let visible = core.projected_items_for_tab(tab);
        assert_eq!(visible.len(), 5);
        assert!(matches!(&visible[0], XStreamItem::Post { post, .. } if post.status_id == 501));
        assert!(
            matches!(&visible[1], XStreamItem::CollapsedFilterStub { post, .. } if post.status_id == 503)
        );
        assert!(
            matches!(&visible[2], XStreamItem::CollapsedFilterStub { post, .. } if post.status_id == 504)
        );
        assert!(matches!(&visible[3], XStreamItem::Post { post, .. } if post.status_id == 506));
        assert!(matches!(&visible[4], XStreamItem::Post { post, .. } if post.status_id == 507));
    }

    // Step focus with 'j' onto CollapsedFilterStub #503 (index 1) and press Enter to expand inline!
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(scry_core::DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: false,
    });
    {
        let core = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        let tab = iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab");
        let compiles_before = scry_runtime::CompiledTextMatcher::regex_compile_count();
        for _ in 0..20 {
            let _ = core.projected_items_for_tab(tab);
        }
        assert_eq!(
            scry_runtime::CompiledTextMatcher::regex_compile_count(),
            compiles_before,
            "Projecting X stream items must use pre-compiled CompiledTextMatcher with zero per-post regex recompilations"
        );
        let visible = core.projected_items_for_tab(tab);
        assert!(
            tab.stream.is_filter_stub_expanded(503),
            "Expanding a collapsed filter stub in XPlugin must track state on VirtualStream::expanded_filter_stubs"
        );
        assert!(
            matches!(&visible[1], XStreamItem::Post { post, .. } if post.status_id == 503),
            "Pressing Enter on a CollapsedFilterStub must expand it inline into a full XPost card"
        );
    }

    // Per-tab Hide Reposts removes #506; Media Only leaves only #507!
    let _ = iced_shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::ToggleHideReposts(tab_id));
    {
        let core = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        let tab = iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab");
        let visible = core.projected_items_for_tab(tab);
        assert_eq!(visible.len(), 4);
        assert!(visible.iter().all(|it| it.stream_key() != 506));
    }
    let _ = iced_shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::ToggleMediaOnly(tab_id));
    {
        let core = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        let tab = iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab");
        let visible = core.projected_items_for_tab(tab);
        assert_eq!(visible.len(), 1);
        assert!(matches!(&visible[0], XStreamItem::Post { post, .. } if post.status_id == 507));
    }

    // Sensitive media blur end-to-end on #507 (index 0):
    // 1st press of '1e' reveals blur WITHOUT expanding; 2nd press of '1e' expands inline to Fit!
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("1", DomainKeyCode::Digit1),
        is_input_focused: false,
    });
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("e", DomainKeyCode::KeyE),
        is_input_focused: false,
    });
    {
        let tab = iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab");
        assert!(
            tab.stream
                .is_sensitive_revealed(507, Some(&XSubKey::MediaTile(0)))
        );
        assert_eq!(
            tab.stream.media_expansion_mode(507, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Thumbnail,
            "First activation of blurred sensitive tile must unblur without expanding"
        );
    }
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("1", DomainKeyCode::Digit1),
        is_input_focused: false,
    });
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("e", DomainKeyCode::KeyE),
        is_input_focused: false,
    });
    iced_shell.settle_plugin_tasks_async().await;
    {
        let tab = iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .expect("tab");
        assert_eq!(
            tab.stream.media_expansion_mode(507, Some(&XSubKey::MediaTile(0))),
            MediaExpansionMode::Fit,
            "Second activation after unblurring must expand inline"
        );
    }

    // Layout headless Iced view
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

    // --- Part B: egui BrowserShell Seam (including Settings toggle disabling blur!) ---
    let egui_sandbox = TestSandbox::new("egui_x_filters_and_blur");
    let egui_profile =
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let plugin_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let egui_router = scry_egui::ViewRouter::new().with_plugin(plugin_egui);
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_flt; ct0=csrf_flt; twid=u%3D4242",
            false,
        );
    }
    for rule in [
        XFilterRule::keyword("free airdrop", XFilterAction::Hide),
        XFilterRule::hashtag("#ad", XFilterAction::CollapseStub),
    ] {
        egui_shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::AddFilterRule(rule));
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };

    // Render x:filters settings in egui
    egui_shell.open_settings_tab(Some("x:filters"));
    egui_shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection("x:filters".to_string()),
        false,
    ));
    let settings_out = egui_shell.run_headless_frame(&ctx, raw_frame());
    assert!(!settings_out.shapes.is_empty());

    egui_shell.submit_url("https://x.com/home");
    for _ in 0..25 {
        tokio::time::sleep(std::time::Duration::from_millis(12)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
        let loaded = egui_shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .and_then(|tid| egui_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID)?.get(tid))
            .is_some_and(|s| s.has_loaded_content());
        if loaded {
            break;
        }
    }

    let egui_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_tid");

    let out = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut texts = Vec::new();
    for c in &out.shapes {
        collect_egui_texts(&c.shape, &mut texts);
    }
    let joined = texts.join("\n");
    assert!(
        !joined.contains("FREE AIRDROP"),
        "Keyword Hide filter must suppress hidden post text in egui"
    );
    assert!(
        joined.contains("Filtered") && joined.contains("@sponsor_co"),
        "CollapseStub filter must render 1-line stub in egui, got:\n{joined}"
    );

    // Disable blur_sensitive_media in Settings -> pressing '1e' on #507 immediately expands inline (skipping unblur click)!
    egui_shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::ToggleBlurSensitive(false));
    egui_shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::ToggleMediaOnly(egui_tid));
    egui_shell.run_headless_frame(&ctx, raw_frame());
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::Key {
                    key: egui::Key::Num1,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Key {
                    key: egui::Key::E,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    let egui_tab = egui_shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(egui_tid))
        .expect("egui_tab");
    assert_eq!(
        egui_tab
            .stream
            .media_expansion_mode(507, Some(&XSubKey::MediaTile(0))),
        MediaExpansionMode::Fit,
        "When blur_sensitive_media is disabled in Settings, first activation must expand immediately"
    );
}

#[test]
fn x_filters_hybrid_editor_two_way_syncs_quick_add_compact_rows_and_bulk_text_area() {
    use scry_core::PluginTabStore;
    use scry_runtime::{
        MediaStore, PluginCore, PluginStateRef, PluginTopology, PluginUpdateContext,
        SettingsControlSpec, SettingsTone, ShellWorkspace,
    };

    let sandbox = TestSandbox::new("x_filters_hybrid_editor");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let pctx = profile.plugin_context(X_PLUGIN_ID);

    let mut core = XPlugin::new();
    let mut tabs = PluginTabStore::new();
    let _ = core.init(&pctx, Default::default(), &mut tabs);

    let spec0 = core.settings_section_spec("filters");
    assert_eq!(spec0.cards.len(), 2);
    assert_eq!(spec0.cards[0].title, "Add Filter Rule");
    assert_eq!(spec0.cards[1].title, "Filter Rules (0)");
    assert!(spec0.cards[1].reset_action.is_none());
    assert!(spec0.find_text_area("x_filter_rules_text").is_some());

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let mut send = |core: &mut XPlugin, msg: XMessage| {
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            msg,
        );
    };

    // 1. Quick-Add via Card 1 -> syncs into Card 2 compact row + x_filter_rules_text
    send(&mut core, XMessage::SetFilterDraftKind(XFilterKind::Hashtag));
    send(
        &mut core,
        XMessage::SetFilterDraftAction(XFilterAction::CollapseStub),
    );
    send(&mut core, XMessage::SetFilterDraftPattern("#ad".to_string()));
    send(&mut core, XMessage::AddDraftFilterRule);

    let spec1 = core.settings_section_spec("filters");
    assert_eq!(spec1.cards[1].title, "Filter Rules (1)");
    assert_eq!(
        spec1.cards[1].reset_action.as_ref().map(|(l, _)| l.as_str()),
        Some("Clear Rules")
    );
    assert!(
        !spec1.cards[1]
            .controls
            .iter()
            .any(|c| matches!(c, SettingsControlSpec::ButtonRow { .. })),
        "Compact rule rows must not emit separate ButtonRow controls underneath each rule"
    );
    assert!(spec1.cards[1].controls.iter().any(|c| {
        matches!(c, SettingsControlSpec::SectionHeader { title } if title == "Rule Syntax (Bulk Edit / Copy-Paste)")
    }));
    match spec1.find_text_area("x_filter_rules_text") {
        Some(SettingsControlSpec::TextArea { value, .. }) => {
            assert_eq!(value, "#ad; stub");
        }
        other => panic!("expected x_filter_rules_text TextArea, got {other:?}"),
    }

    // 2. Toggle rule disabled -> updates TextArea live to `# disabled: #ad; stub`
    send(
        &mut core,
        XMessage::ToggleFilterRuleEnabled {
            index: 0,
            enabled: false,
        },
    );
    let spec2 = core.settings_section_spec("filters");
    match spec2.find_text_area("x_filter_rules_text") {
        Some(SettingsControlSpec::TextArea { value, .. }) => {
            assert_eq!(value, "# disabled: #ad; stub");
        }
        other => panic!("expected x_filter_rules_text TextArea, got {other:?}"),
    }

    // 3. Edit TextArea directly -> updates settings.filter_rules live!
    send(
        &mut core,
        XMessage::SetFilterRulesText(
            "# Bulk copy-paste syntax\n/spoiler\\s+\\d+/i; stub\n#crypto; hide\n@spam_bot; stub\n# disabled: giveaway; hide"
                .to_string(),
        ),
    );
    assert_eq!(core.settings().filter_rules.len(), 4);
    assert_eq!(core.settings().filter_rules[0].kind, XFilterKind::Regex);
    assert_eq!(
        core.settings().filter_rules[0].action,
        XFilterAction::CollapseStub
    );
    assert_eq!(core.settings().filter_rules[1].kind, XFilterKind::Hashtag);
    assert_eq!(core.settings().filter_rules[2].kind, XFilterKind::Handle);
    assert!(!core.settings().filter_rules[3].enabled);

    // 4. Invalid regex in TextArea preserves last valid rules and emits Danger callout without panic
    send(
        &mut core,
        XMessage::SetFilterRulesText("/[unclosed(/i; hide".to_string()),
    );
    assert_eq!(
        core.settings().filter_rules.len(),
        4,
        "Invalid bulk regex edit must preserve last valid filter_rules"
    );
    let spec_err = core.settings_section_spec("filters");
    assert!(spec_err.cards[1].controls.iter().any(|c| {
        matches!(c, SettingsControlSpec::InfoCallout { tone: SettingsTone::Danger, .. })
    }));

    // 5. ClearFilterRules empties both list and TextArea
    send(&mut core, XMessage::ClearFilterRules);
    assert!(core.settings().filter_rules.is_empty());
    let spec_clear = core.settings_section_spec("filters");
    match spec_clear.find_text_area("x_filter_rules_text") {
        Some(SettingsControlSpec::TextArea { value, .. }) => assert!(value.is_empty()),
        other => panic!("expected empty x_filter_rules_text, got {other:?}"),
    }
}

