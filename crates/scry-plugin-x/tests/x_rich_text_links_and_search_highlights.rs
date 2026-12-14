#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::Outcome;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Layout, Widget, layout, renderer};
use scry_core::{ShellTabKind, TabId, TestSandbox};
use scry_egui::{RenderedRichTextInspection, find_span_screen_rect};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::{
    SearchTab, UserProfileTab, XEguiView, XIcedView, XPlugin, XRichLink, XRoute, X_PLUGIN_ID,
    egui_x_post_body_id, egui_x_quoted_body_id, x_card_body_id, x_card_id, x_quoted_card_id,
};
use scry_runtime::ShellAction;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_rich_text_mock_server() -> String {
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

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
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
                let full_path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = full_path.split('?').next().unwrap_or(full_path);

                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.as_bytes().to_vec()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.ends_with("/HomeLatestTimeline")
                        || path_only.ends_with("/HomeTimeline") =>
                    {
                        let mut entries = Vec::new();
                        entries.push(serde_json::json!({
                            "entryId": "tweet-701",
                            "sortIndex": "9701",
                            "content": {
                                "entryType": "TimelineTimelineItem",
                                "itemContent": {
                                    "itemType": "TimelineTweet",
                                    "tweet_results": {
                                        "result": {
                                            "__typename": "Tweet",
                                            "rest_id": "701",
                                            "core": {"user_results": {"result": {"rest_id": "u701", "legacy": {"name": "Systems Daily", "screen_name": "sys_daily"}}}},
                                            "legacy": {
                                                "id_str": "701",
                                                "full_text": "Follow @rustlang and #asyncrust via https://www.rust-lang.org/learn",
                                                "created_at": "Sat Nov 28 08:00:00 +0000 2026",
                                                "is_quote_status": true,
                                                "quoted_status_id_str": "700"
                                            },
                                            "quoted_status_result": {
                                                "result": {
                                                    "__typename": "Tweet",
                                                    "rest_id": "700",
                                                    "core": {"user_results": {"result": {"rest_id": "u700", "legacy": {"name": "Tokio Team", "screen_name": "tokio_rs"}}}},
                                                    "legacy": {
                                                        "id_str": "700",
                                                        "full_text": "Quoted update from @iced_rs about #webgpu https://wgpu.rs/docs",
                                                        "created_at": "Sat Nov 28 07:30:00 +0000 2026"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }));
                        for i in 2..=24u64 {
                            let id = 700 + i;
                            entries.push(serde_json::json!({
                                "entryId": format!("tweet-{id}"),
                                "sortIndex": format!("{}", 9900 - i),
                                "content": {
                                    "entryType": "TimelineTimelineItem",
                                    "itemContent": {
                                        "itemType": "TimelineTweet",
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": id.to_string(),
                                                "core": {"user_results": {"result": {"rest_id": format!("u{id}"), "legacy": {"name": format!("Author {i}"), "screen_name": format!("author_{i}")}}}},
                                                "legacy": {
                                                    "id_str": id.to_string(),
                                                    "full_text": format!("Stream post #{id} discussing #perf and @rustlang https://example.org/p/{id}"),
                                                    "created_at": "Sat Nov 28 08:05:00 +0000 2026"
                                                }
                                            }
                                        }
                                    }
                                }
                            }));
                        }
                        let j = serde_json::json!({
                            "data": {
                                "home": {
                                    "home_timeline_urt": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": entries
                                        }]
                                    }
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if path_only.ends_with("/SearchTimeline") => {
                        let j = serde_json::json!({
                            "data": {
                                "search_by_raw_query": {
                                    "search_timeline": {
                                        "timeline": {
                                            "instructions": [{
                                                "type": "TimelineAddEntries",
                                                "entries": []
                                            }]
                                        }
                                    }
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if path_only.ends_with("/UserByScreenName") => {
                        let j = serde_json::json!({
                            "data": {
                                "user": {
                                    "result": {
                                        "__typename": "User",
                                        "rest_id": "u_rust",
                                        "legacy": {
                                            "name": "Rust Language",
                                            "screen_name": "rustlang",
                                            "description": "Empowering everyone with #rustlang https://www.rust-lang.org",
                                            "followers_count": 250000,
                                            "friends_count": 50,
                                            "statuses_count": 3200
                                        }
                                    }
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if path_only.ends_with("/UserTweets") => {
                        let j = serde_json::json!({
                            "data": {
                                "user": {
                                    "result": {
                                        "timeline_v2": {
                                            "timeline": {
                                                "instructions": [{"type": "TimelineAddEntries", "entries": []}]
                                            }
                                        }
                                    }
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if path_only.ends_with("/TweetDetail") => {
                        let j = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [{
                                            "entryId": "tweet-700",
                                            "content": {
                                                "entryType": "TimelineTimelineItem",
                                                "itemContent": {
                                                    "itemType": "TimelineTweet",
                                                    "tweet_results": {
                                                        "result": {
                                                            "__typename": "Tweet",
                                                            "rest_id": "700",
                                                            "core": {"user_results": {"result": {"rest_id": "u700", "legacy": {"name": "Tokio Team", "screen_name": "tokio_rs"}}}},
                                                            "legacy": {
                                                                "id_str": "700",
                                                                "full_text": "Quoted update from @iced_rs about #webgpu https://wgpu.rs/docs",
                                                                "created_at": "Sat Nov 28 07:30:00 +0000 2026"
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
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };

                let header = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    format!("http://{addr}")
}

fn shapes_contain_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
    for clipped in shapes {
        if shape_contains_text(&clipped.shape, needle) {
            return true;
        }
    }
    false
}

fn shape_contains_text(shape: &egui::epaint::Shape, needle: &str) -> bool {
    match shape {
        egui::epaint::Shape::Text(t) => t.galley.job.text.contains(needle),
        egui::epaint::Shape::Vec(v) => v.iter().any(|s| shape_contains_text(s, needle)),
        _ => false,
    }
}

fn egui_tab_x_route(shell: &scry_egui::BrowserShell, tid: TabId) -> Option<XRoute> {
    match &shell.workspace().get_tab(tid)?.kind {
        ShellTabKind::View(r) => r.decode_payload::<XRoute>(),
        _ => None,
    }
}

fn iced_tab_x_route(shell: &scry_iced::BrowserShell, tid: TabId) -> Option<XRoute> {
    match &shell.workspace().get_tab(tid)?.kind {
        ShellTabKind::View(r) => r.decode_payload::<XRoute>(),
        _ => None,
    }
}

async fn settle_egui_shell(
    shell: &mut scry_egui::BrowserShell,
    ctx: &egui::Context,
    screen: egui::Rect,
    sim_time: &mut f64,
) -> egui::FullOutput {
    let mut last = None;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(8)).await;
        *sim_time += 0.03;
        last = Some(shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(*sim_time),
                ..Default::default()
            },
        ));
        if shell.pending_plugin_task_count() == 0 {
            break;
        }
    }
    last.expect("frame output")
}

#[tokio::test]
async fn x_inline_rich_text_links_quoted_links_galley_cache_and_search_highlights_work_across_iced_and_egui()
{
    let origin = spawn_rich_text_mock_server().await;

    // =========================================================================
    // 1. Headless egui BrowserShell: inline #hashtag / @handle / URL clicks in
    //    post bodies & quoted posts, zero `🔗 ` chips, cached Galley reuse across
    //    scroll frames, and inline search-match span highlighting
    // =========================================================================
    {
        let egui_sandbox = TestSandbox::new("x_egui_rich_text_links_and_hl");
        let egui_profile =
            scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
                .with_toolkit_id("egui");
        let egui_router = scry_egui::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)));
        let mut shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
        if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("auth_token=tok_rich; ct0=csrf_rich; twid=u%3D701", false);
        }
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
        let mut sim_time = 1.0_f64;

        shell.submit_url("https://x.com/home");
        let _ = settle_egui_shell(&mut shell, &ctx, screen, &mut sim_time).await;
        let out0 = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time + 0.02),
                ..Default::default()
            },
        );
        sim_time += 0.02;

        let home_tid: TabId = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("home tab");

        assert!(
            !shapes_contain_text(&out0.shapes, "🔗 "),
            "XEguiView must NOT render redundant `🔗 url` button chips underneath post bodies"
        );

        // Verify RichTextCache reuse across multiple frames without re-building LayoutJobs!
        let (builds_after_warmup, hits_after_warmup) = {
            let rtr = shell.router();
            let view = rtr.plugin_view::<XEguiView>(X_PLUGIN_ID).expect("XEguiView");
            let cache = view.rich_text_cache(home_tid).expect("rich_text_cache");
            (cache.job_builds(), cache.cache_hits())
        };
        assert!(
            builds_after_warmup >= 2,
            "initial frame must build cached LayoutJobs for visible post & quoted post bodies"
        );

        for step in 0..4 {
            sim_time += 0.02;
            let _ = shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(sim_time),
                    events: if step == 1 {
                        vec![egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, -32.0),
                            modifiers: egui::Modifiers::NONE,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Unknown,
                        }]
                    } else {
                        Vec::new()
                    },
                    ..Default::default()
                },
            );
        }
        let (builds_after_scroll, hits_after_scroll) = {
            let rtr = shell.router();
            let view = rtr.plugin_view::<XEguiView>(X_PLUGIN_ID).expect("XEguiView");
            let cache = view.rich_text_cache(home_tid).expect("rich_text_cache");
            (cache.job_builds(), cache.cache_hits())
        };
        assert!(
            hits_after_scroll > hits_after_warmup + 6,
            "scrolling/redrawing frames must hit RichTextCache (hits {hits_after_warmup} -> {hits_after_scroll})"
        );
        sim_time += 0.02;
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
        let builds_steady = shell
            .router()
            .plugin_view::<XEguiView>(X_PLUGIN_ID)
            .and_then(|v| v.rich_text_cache(home_tid))
            .map_or(0, |c| c.job_builds());
        assert_eq!(
            builds_steady, builds_after_scroll,
            "steady frame must reuse 100% of cached LayoutJobs + Galleys with zero rebuilds"
        );

        // Scroll back to top (`g` `g`) so Post 701 + Quoted Post 700 are fully in view
        for _ in 0..2 {
            sim_time += 0.02;
            let _ = shell.run_headless_frame(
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
        }
        sim_time += 0.02;
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );

        let body_701: RenderedRichTextInspection<XRichLink> = ctx
            .data(|d| d.get_temp(egui_x_post_body_id(home_tid, 701)))
            .expect("Post 701 rich body inspection");
        let hashtag_rect = find_span_screen_rect(
            &body_701.galley,
            body_701.rect,
            &body_701.spans,
            |lnk| *lnk == XRichLink::Hashtag("asyncrust".to_string()),
        )
        .expect("#asyncrust span rect");

        // Hover over `#asyncrust` -> PointingHand cursor!
        sim_time += 0.02;
        let hover_out = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                events: vec![egui::Event::PointerMoved(hashtag_rect.center())],
                ..Default::default()
            },
        );
        assert_eq!(
            hover_out.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand,
            "hovering inline #asyncrust span must set CursorIcon::PointingHand"
        );

        let click_egui = |sh: &mut scry_egui::BrowserShell, st: &mut f64, pos: egui::Pos2| {
            *st += 0.02;
            let _ = sh.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(*st),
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
            *st += 0.02;
            let _ = sh.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(*st),
                    events: vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
            );
        };

        // 1A. Click `#asyncrust` in Post 701 -> opens X Search for `#asyncrust`!
        click_egui(&mut shell, &mut sim_time, hashtag_rect.center());
        let _ = settle_egui_shell(&mut shell, &ctx, screen, &mut sim_time).await;
        let search_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("search tab");
        assert_ne!(search_tid, home_tid);
        assert_eq!(
            egui_tab_x_route(&shell, search_tid),
            Some(XRoute::Search {
                query: "#asyncrust".to_string(),
                tab: SearchTab::Top,
            }),
            "clicking inline #asyncrust in XEguiView must open X Search for #asyncrust"
        );

        // 1B. Return to `home_tid` and click `#webgpu` INSIDE Quoted Post 700 -> opens X Search
        //     for `#webgpu` (NOT Conversation 700)!
        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: None,
            tab_id: home_tid,
        });
        for _ in 0..2 {
            sim_time += 0.02;
            let _ = shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(sim_time),
                    ..Default::default()
                },
            );
        }
        let quoted_700: RenderedRichTextInspection<XRichLink> = ctx
            .data(|d| d.get_temp(egui_x_quoted_body_id(home_tid, 701, 700)))
            .expect("Quoted Post 700 rich body inspection");
        let quoted_tag_rect = find_span_screen_rect(
            &quoted_700.galley,
            quoted_700.rect,
            &quoted_700.spans,
            |lnk| *lnk == XRichLink::Hashtag("webgpu".to_string()),
        )
        .expect("quoted #webgpu span rect");
        click_egui(&mut shell, &mut sim_time, quoted_tag_rect.center());
        let _ = settle_egui_shell(&mut shell, &ctx, screen, &mut sim_time).await;
        let quoted_search_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("quoted search tab");
        assert_eq!(
            egui_tab_x_route(&shell, quoted_search_tid),
            Some(XRoute::Search {
                query: "#webgpu".to_string(),
                tab: SearchTab::Top,
            }),
            "clicking inline #webgpu inside a quoted post in XEguiView must open X Search for #webgpu rather than outer Conversation"
        );

        // Clicking Quoted Post 700's non-link header row above its body opens ConversationThread 700!
        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: None,
            tab_id: home_tid,
        });
        sim_time += 0.02;
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
        let q_header_pos = egui::pos2(quoted_700.rect.min.x + 12.0, quoted_700.rect.min.y - 10.0);
        click_egui(&mut shell, &mut sim_time, q_header_pos);
        let _ = settle_egui_shell(&mut shell, &ctx, screen, &mut sim_time).await;
        let q_conv_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("egui quoted conv tab");
        assert!(
            matches!(
                egui_tab_x_route(&shell, q_conv_tid),
                Some(XRoute::ConversationThread { status_id: 700, .. })
            ),
            "clicking non-link header of quoted post in XEguiView must open ConversationThread 700"
        );

        // 1C. Return to `home_tid` and click `@rustlang` -> opens UserProfile `rustlang`!
        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: None,
            tab_id: home_tid,
        });
        sim_time += 0.02;
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
        let body_701_again: RenderedRichTextInspection<XRichLink> = ctx
            .data(|d| d.get_temp(egui_x_post_body_id(home_tid, 701)))
            .expect("Post 701 body");
        let mention_rect = find_span_screen_rect(
            &body_701_again.galley,
            body_701_again.rect,
            &body_701_again.spans,
            |lnk| *lnk == XRichLink::Mention("rustlang".to_string()),
        )
        .expect("@rustlang span rect");
        click_egui(&mut shell, &mut sim_time, mention_rect.center());
        let _ = settle_egui_shell(&mut shell, &ctx, screen, &mut sim_time).await;
        let prof_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("profile tab");
        assert_eq!(
            egui_tab_x_route(&shell, prof_tid),
            Some(XRoute::UserProfile {
                handle: "rustlang".to_string(),
                tab: UserProfileTab::Posts,
            })
        );

        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: None,
            tab_id: home_tid,
        });
        sim_time += 0.02;
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
        let url_rect = find_span_screen_rect(
            &body_701_again.galley,
            body_701_again.rect,
            &body_701_again.spans,
            |lnk| *lnk == XRichLink::Url("https://www.rust-lang.org/learn".to_string()),
        )
        .expect("https://www.rust-lang.org/learn span rect");
        click_egui(&mut shell, &mut sim_time, url_rect.center());
        assert!(
            shell
                .recorded_external_urls()
                .contains(&"https://www.rust-lang.org/learn".to_string()),
            "clicking inline https:// URL in XEguiView must launch outbound URL: {:?}",
            shell.recorded_external_urls()
        );

        // 1D. Enable in-page search highlight for `"asyncrust"` and verify inline highlight!
        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: None,
            tab_id: home_tid,
        });
        let wid = shell
            .workspace()
            .focused_id()
            .expect("focused window");
        let _ = shell.dispatch_shell(ShellAction::SearchQueryChanged {
            window_id: wid,
            query: "asyncrust".to_string(),
        });
        let _ = shell.dispatch_shell(ShellAction::SearchToggleHighlight { window_id: wid });
        sim_time += 0.02;
        let _ = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                ..Default::default()
            },
        );
        let hl_body_701: RenderedRichTextInspection<XRichLink> = ctx
            .data(|d| d.get_temp(egui_x_post_body_id(home_tid, 701)))
            .expect("highlighted Post 701 body");
        let palette = scry_egui::theme::DARK_PALETTE;
        let has_hl_sec = hl_body_701.galley.job.sections.iter().any(|sec| {
            hl_body_701
                .galley
                .job
                .text
                .get(sec.byte_range.start.0..sec.byte_range.end.0)
                .is_some_and(|s| s.contains("asyncrust"))
                && sec.format.background == palette.match_highlight
                && sec.format.color == scry_egui::contrast_text_on_highlight(&palette)
        });
        assert!(
            has_hl_sec,
            "XEguiView must apply inline palette.match_highlight background on search-matched spans"
        );
    }

    // =========================================================================
    // 2. Headless Iced BrowserShell: inline #hashtag / @handle / URL clicks in
    //    post bodies & quoted posts (with `link_yielding_click_area`), zero `🔗 `
    //    button chips, and inline search-match pixel highlights
    // =========================================================================
    {
        let iced_sandbox = TestSandbox::new("x_iced_rich_text_links_and_hl");
        let iced_profile =
            scry_iced::ShellProfile::sandboxed("scry", "scry", false, iced_sandbox.path())
                .with_toolkit_id("iced");
        let iced_router = scry_iced::ViewRouter::new().with_plugin(scry_iced::ViewPlugin::new(
            XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin)),
            XIcedView::new(),
        ));
        let (mut shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
        shell.enable_headless_task_capture();
        if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("auth_token=tok_rich; ct0=csrf_rich; twid=u%3D701", false);
        }
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;
        let home_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("iced home tid");

        let mut renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia");
        let win_size = iced::Size::new(1280.0, 900.0);
        let limits = layout::Limits::new(iced::Size::ZERO, win_size);
        let viewport = iced::Rectangle::with_size(win_size);
        let headless_win = iced::window::Headless;

        let find_rect = |sh: &scry_iced::BrowserShell,
                         ren: &iced::Renderer,
                         id: iced::widget::Id|
         -> iced::Rectangle {
            let mut tree = Tree::empty();
            let mut elem = sh.view();
            tree.diff(&mut elem);
            elem.layout(&mut tree, ren, &limits);
            let sz = tree.size;
            let mut op = scry_iced::find_bounds(id);
            elem.operate(
                &mut tree,
                Layout::new(sz),
                &viewport,
                ren,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                Outcome::Some(Some(pl)) => pl.card_screen_bounds,
                _ => panic!("expected widget bounds"),
            }
        };

        let probe_click_messages = |sh: &scry_iced::BrowserShell,
                                    ren: &iced::Renderer,
                                    pt: iced::Point|
         -> Vec<scry_iced::ShellMessage> {
            let mut tree = Tree::empty();
            let mut elem = sh.view();
            tree.diff(&mut elem);
            elem.layout(&mut tree, ren, &limits);
            let sz = tree.size;
            let mut bus = iced::advanced::shell::Bus::new();
            {
                let mut ui_sh = iced::advanced::Shell::new(
                    &headless_win,
                    iced::advanced::shell::Waker::noop(),
                    &mut bus,
                );
                for ev in [
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: pt }),
                    iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                        iced::mouse::Button::Left,
                    )),
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Left,
                    )),
                ] {
                    elem.update(
                        &mut tree,
                        &ev,
                        Layout::new(sz),
                        iced::mouse::Cursor::Available(pt),
                        ren,
                        &mut ui_sh,
                        &viewport,
                    );
                }
            }
            bus.into_iter().collect()
        };

        let body_rect_701 = find_rect(&shell, &renderer, x_card_body_id(home_tid, 701));
        let quoted_rect_700 = find_rect(&shell, &renderer, x_quoted_card_id(home_tid, 701, 700));
        let card_rect_701 = find_rect(&shell, &renderer, x_card_id(home_tid, 701));

        // Verify ZERO `🔗 ` URL button chips exist underneath body_rect_701 (between body_rect_701.bottom and quoted_rect_700.y):
        assert!(
            (quoted_rect_700.y - (body_rect_701.y + body_rect_701.height)) < 24.0,
            "XIcedView must NOT insert redundant `🔗 url` button chip rows between post body and quoted post (gap={})",
            quoted_rect_700.y - (body_rect_701.y + body_rect_701.height)
        );

        // Scan across Post 701's body lines to locate inline `@rustlang`, `#asyncrust`, and `https://...` link spans!
        let mut found_mention_pt = None;
        let mut found_hashtag_pt = None;
        let mut found_url_pt = None;
        let mut y = body_rect_701.y + 26.0;
        while y < body_rect_701.y + body_rect_701.height - 4.0 {
            let mut x = body_rect_701.x + 12.0;
            while x < body_rect_701.x + body_rect_701.width - 8.0 {
                let pt = iced::Point::new(x, y);
                let msgs = probe_click_messages(&shell, &renderer, pt);
                let dbg = format!("{msgs:?}");
                if found_mention_pt.is_none() && dbg.contains("ActivateMention") {
                    found_mention_pt = Some(pt);
                }
                if found_hashtag_pt.is_none() && dbg.contains("ActivateHashtag") {
                    found_hashtag_pt = Some(pt);
                }
                if found_url_pt.is_none() && dbg.contains("OpenOutboundUrl") {
                    found_url_pt = Some(pt);
                }
                if found_mention_pt.is_some()
                    && found_hashtag_pt.is_some()
                    && found_url_pt.is_some()
                {
                    break;
                }
                x += 14.0;
            }
            if found_mention_pt.is_some() && found_hashtag_pt.is_some() && found_url_pt.is_some() {
                break;
            }
            y += 10.0;
        }

        let hashtag_pt = found_hashtag_pt.expect("inline #asyncrust link point in XIcedView body");
        let mention_pt = found_mention_pt.expect("inline @rustlang link point in XIcedView body");
        let url_pt = found_url_pt.expect("inline https:// URL link point in XIcedView body");

        // 2A. Dispatch click on inline `#asyncrust` -> opens X Search for `#asyncrust`!
        for msg in probe_click_messages(&shell, &renderer, hashtag_pt) {
            let _ = shell.update(msg);
        }
        shell.settle_plugin_tasks_async().await;
        let iced_search_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("iced search tab");
        assert_eq!(
            iced_tab_x_route(&shell, iced_search_tid),
            Some(XRoute::Search {
                query: "#asyncrust".to_string(),
                tab: SearchTab::Top,
            }),
            "clicking inline #asyncrust in XIcedView must open X Search for #asyncrust"
        );

        // 2B. Return to `home_tid`, scan Quoted Post 700's body for inline `#webgpu` AND verify
        //     `link_yielding_click_area` emits ONLY `ActivateHashtag` (NOT `OpenQuotedConversation`),
        //     while clicking Quoted Post 700's author header row emits `OpenQuotedConversation`!
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::TabSelected(home_tid),
        ));
        let mut found_quoted_tag_pt = None;
        let mut qy = quoted_rect_700.y + 20.0;
        while qy < quoted_rect_700.y + quoted_rect_700.height - 4.0 && found_quoted_tag_pt.is_none()
        {
            let mut qx = quoted_rect_700.x + 8.0;
            while qx < quoted_rect_700.x + quoted_rect_700.width - 8.0 {
                let pt = iced::Point::new(qx, qy);
                let msgs = probe_click_messages(&shell, &renderer, pt);
                let dbg = format!("{msgs:?}");
                if dbg.contains("ActivateHashtag") {
                    assert!(
                        !dbg.contains("OpenQuotedConversation"),
                        "clicking inline #webgpu inside Quoted Post 700 must NOT also trigger outer OpenQuotedConversation: {dbg}"
                    );
                    found_quoted_tag_pt = Some(pt);
                    break;
                }
                qx += 12.0;
            }
            qy += 8.0;
        }
        let q_tag_pt =
            found_quoted_tag_pt.expect("inline #webgpu link point inside XIcedView quoted post");
        for msg in probe_click_messages(&shell, &renderer, q_tag_pt) {
            let _ = shell.update(msg);
        }
        shell.settle_plugin_tasks_async().await;
        let iced_q_search_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("iced quoted search tab");
        assert_eq!(
            iced_tab_x_route(&shell, iced_q_search_tid),
            Some(XRoute::Search {
                query: "#webgpu".to_string(),
                tab: SearchTab::Top,
            })
        );

        // Clicking Quoted Post 700's non-link header area opens Conversation 700!
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::TabSelected(home_tid),
        ));
        let q_header_pt = iced::Point::new(quoted_rect_700.x + 18.0, quoted_rect_700.y + 12.0);
        for msg in probe_click_messages(&shell, &renderer, q_header_pt) {
            let _ = shell.update(msg);
        }
        shell.settle_plugin_tasks_async().await;
        let conv_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("quoted conversation tab");
        assert!(
            matches!(
                iced_tab_x_route(&shell, conv_tid),
                Some(XRoute::ConversationThread { status_id: 700, .. })
            ),
            "clicking non-link header of quoted post must still open quoted ConversationThread 700"
        );

        // 2C. Click inline `@rustlang` and inline `https://www.rust-lang.org/learn`
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::TabSelected(home_tid),
        ));
        for msg in probe_click_messages(&shell, &renderer, mention_pt) {
            let _ = shell.update(msg);
        }
        shell.settle_plugin_tasks_async().await;
        let prof_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("iced profile tab");
        assert_eq!(
            iced_tab_x_route(&shell, prof_tid),
            Some(XRoute::UserProfile {
                handle: "rustlang".to_string(),
                tab: UserProfileTab::Posts,
            })
        );

        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::TabSelected(home_tid),
        ));
        for msg in probe_click_messages(&shell, &renderer, url_pt) {
            let _ = shell.update(msg);
        }
        assert!(
            shell
                .shell_core()
                .recorded_external_urls()
                .contains(&"https://www.rust-lang.org/learn".to_string()),
            "clicking inline https:// URL in XIcedView must launch outbound URL: {:?}",
            shell.shell_core().recorded_external_urls()
        );

        // 2D. Enable in-page search highlight for `"asyncrust"` and verify `palette.match_highlight`
        //     pixels appear inside Post 701's body rect!
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::TabSelected(home_tid),
        ));
        let palette = scry_iced::theme::DARK_PALETTE;
        let hl_rgb = [
            (palette.match_highlight.r * 255.0).round() as i32,
            (palette.match_highlight.g * 255.0).round() as i32,
            (palette.match_highlight.b * 255.0).round() as i32,
        ];
        let count_hl_pixels_in_body =
            |sh: &scry_iced::BrowserShell, ren: &mut iced::Renderer, r: iced::Rectangle| -> usize {
                let mut tree = Tree::empty();
                let mut elem = sh.view();
                tree.diff(&mut elem);
                elem.layout(&mut tree, ren, &limits);
                let sz = tree.size;
                <iced::Renderer as iced::advanced::Renderer>::reset(ren, viewport);
                elem.draw(
                    &tree,
                    ren,
                    &iced::Theme::Dark,
                    &iced::advanced::renderer::Style {
                        text_color: palette.text_primary,
                    },
                    Layout::new(sz),
                    iced::advanced::mouse::Cursor::Unavailable,
                    &viewport,
                );
                let rgba = <iced::Renderer as Headless>::screenshot(
                    ren,
                    iced::Size::new(1280, 900),
                    1.0,
                    palette.bg_base,
                );
                let x0 = (r.x.max(0.0) as usize).min(1279);
                let x1 = ((r.x + r.width).ceil().max(0.0) as usize).min(1280);
                let y0 = (r.y.max(0.0) as usize).min(899);
                let y1 = ((r.y + r.height).ceil().max(0.0) as usize).min(900);
                let mut matches = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let idx = (y * 1280 + x) * 4;
                        if let Some(px) = rgba.get(idx..idx + 4) {
                            let dr = (i32::from(px[0]) - hl_rgb[0]).abs();
                            let dg = (i32::from(px[1]) - hl_rgb[1]).abs();
                            let db = (i32::from(px[2]) - hl_rgb[2]).abs();
                            if dr <= 22 && dg <= 22 && db <= 22 {
                                matches += 1;
                            }
                        }
                    }
                }
                matches
            };

        let hl_px_before = count_hl_pixels_in_body(&shell, &mut renderer, body_rect_701);
        let _ = shell.update(scry_iced::ShellMessage::SearchBar(
            scry_iced::SearchBarMessage::QueryChanged("asyncrust".to_string()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::SearchBar(
            scry_iced::SearchBarMessage::ToggleHighlight,
        ));
        let body_rect_after = find_rect(&shell, &renderer, x_card_body_id(home_tid, 701));
        let hl_px_after = count_hl_pixels_in_body(&shell, &mut renderer, body_rect_after);
        let _ = card_rect_701;
        assert!(
            hl_px_after > hl_px_before + 80,
            "XIcedView must render inline palette.match_highlight span background inside Post 701 body (before={hl_px_before}, after={hl_px_after})"
        );
    }
}
