#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use bough_core::{ShellCommand, TestSandbox};
use bough_plugin_x::client::XEndpoints;
use bough_plugin_x::{XMessage, XPlugin, X_PLUGIN_ID};
use bough_runtime::{PluginCore as _, RequestPriority};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct PollMockState {
    home_hits: AtomicUsize,
    generation: AtomicUsize,
    remaining_quota: AtomicU32,
}

fn make_poll_tweet_json(
    id: u64,
    author_id: &str,
    handle: &str,
    text: &str,
    in_reply_to_user_id: Option<&str>,
    quoted_author_id: Option<&str>,
) -> serde_json::Value {
    let mut legacy = serde_json::json!({
        "id_str": id.to_string(),
        "full_text": text,
        "created_at": "Sat Nov 28 09:00:00 +0000 2026"
    });
    if let Some(uid) = in_reply_to_user_id {
        legacy["in_reply_to_user_id_str"] = serde_json::Value::String(uid.to_string());
        legacy["in_reply_to_status_id_str"] = serde_json::Value::String("5555".to_string());
        legacy["in_reply_to_screen_name"] = serde_json::Value::String("me_user".to_string());
    }

    let mut obj = serde_json::json!({
        "__typename": "Tweet",
        "rest_id": id.to_string(),
        "core": {
            "user_results": {
                "result": {
                    "rest_id": author_id,
                    "legacy": {
                        "name": format!("Name {handle}"),
                        "screen_name": handle,
                        "description": ""
                    }
                }
            }
        },
        "legacy": legacy
    });

    if let Some(qid) = quoted_author_id {
        obj["quoted_status_result"] = serde_json::json!({
            "result": {
                "__typename": "Tweet",
                "rest_id": "5556",
                "core": {
                    "user_results": {
                        "result": {
                            "rest_id": qid,
                            "legacy": {
                                "name": "Logged In Self",
                                "screen_name": "me_user",
                                "description": ""
                            }
                        }
                    }
                },
                "legacy": {
                    "id_str": "5556",
                    "full_text": "My earlier post",
                    "created_at": "Sat Nov 28 08:00:00 +0000 2026"
                }
            }
        });
    }
    obj
}

async fn spawn_polling_mock_server() -> (String, Arc<PollMockState>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let state = Arc::new(PollMockState {
        home_hits: AtomicUsize::new(0),
        generation: AtomicUsize::new(0),
        remaining_quota: AtomicU32::new(50),
    });
    let state_bg = Arc::clone(&state);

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
            let st = Arc::clone(&state_bg);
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
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");
                let p = path.split('?').next().unwrap_or(path);

                let rem = st.remaining_quota.load(Ordering::SeqCst);
                let future_reset = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() + 600)
                    .unwrap_or(9_999_999_999);

                let (status, ct, extra_hdrs, body): (u16, &str, String, Vec<u8>) = match (method, p)
                {
                    ("GET", "/" | "/i/embed") => {
                        (200, "text/html", String::new(), html.as_bytes().to_vec())
                    }
                    ("GET", "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js") => (
                        200,
                        "application/javascript",
                        String::new(),
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    ("GET", _) if p.ends_with("/HomeLatestTimeline") => {
                        st.home_hits.fetch_add(1, Ordering::SeqCst);
                        let cur_gen = st.generation.load(Ordering::SeqCst);
                        let mut entries = vec![serde_json::json!({
                            "entryId": "tweet-801",
                            "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_poll_tweet_json(801, "u_801", "initial_bob", "Seeded initial post 801", None, None)}}}
                        })];
                        if cur_gen >= 1 {
                            entries.insert(
                                0,
                                serde_json::json!({
                                    "entryId": "tweet-802",
                                    "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_poll_tweet_json(802, "u_802", "plain_alice", "Unseen general update 802", None, None)}}}
                                }),
                            );
                            entries.insert(
                                0,
                                serde_json::json!({
                                    "entryId": "tweet-803",
                                    "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_poll_tweet_json(803, "u_803", "replier_carol", "Direct reply targeting twid 4242", Some("4242"), None)}}}
                                }),
                            );
                            entries.insert(
                                0,
                                serde_json::json!({
                                    "entryId": "tweet-804",
                                    "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_poll_tweet_json(804, "u_804", "quoter_dave", "Quote post targeting twid 4242", None, Some("4242"))}}}
                                }),
                            );
                        }
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                        });
                        let hdr = format!(
                            "x-rate-limit-limit: 150\r\nx-rate-limit-remaining: {rem}\r\nx-rate-limit-reset: {future_reset}\r\n"
                        );
                        (200, "application/json", hdr, j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/Bookmarks") => {
                        let j = serde_json::json!({
                            "data": { "bookmark_timeline_v2": { "timeline": { "instructions": [{ "type": "TimelineAddEntries", "entries": [] }] } } }
                        });
                        (
                            200,
                            "application/json",
                            String::new(),
                            j.to_string().into_bytes(),
                        )
                    }
                    _ => (404, "text/plain", String::new(), b"not found".to_vec()),
                };

                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\n{extra_hdrs}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    (format!("http://{addr}"), state)
}

#[tokio::test]
async fn opt_in_background_auto_refresh_respects_quota_floor_priority_and_rolls_up_tab_badges_in_iced_and_egui() {
    let (origin, mock_state) = spawn_polling_mock_server().await;

    // =========================================================================
    // 0. Verify Background vs Interactive RequestPriority preemption on XClient
    // =========================================================================
    {
        let mut cfg = bough_runtime::EndpointRateLimitConfig::default();
        cfg.bucket_overrides.insert(
            "HomeLatestTimeline".to_string(),
            bough_runtime::EndpointBucketConfig {
                min_interval: Duration::from_millis(25),
                burst: 1,
                background_floor: 5,
            },
        );
        let limiter = bough_runtime::EndpointRateLimiter::new(cfg);
        // Consume initial burst token
        limiter
            .acquire("HomeLatestTimeline", RequestPriority::Interactive)
            .await;

        let order = Arc::new(std::sync::Mutex::new(Vec::<&'static str>::new()));
        let l_bg = limiter.clone();
        let o_bg = Arc::clone(&order);
        let bg_handle = tokio::spawn(async move {
            l_bg.acquire("HomeLatestTimeline", RequestPriority::Background)
                .await;
            o_bg.lock().expect("lock").push("background");
        });
        tokio::task::yield_now().await;

        let l_fg = limiter.clone();
        let o_fg = Arc::clone(&order);
        let fg_handle = tokio::spawn(async move {
            l_fg.acquire("HomeLatestTimeline", RequestPriority::Interactive)
                .await;
            o_fg.lock().expect("lock").push("interactive");
        });
        let _ = tokio::join!(bg_handle, fg_handle);
        assert_eq!(
            *order.lock().expect("lock"),
            vec!["interactive", "background"],
            "Interactive navigation must strictly preempt queued Background auto-refresh slots"
        );
    }

    // =========================================================================
    // 1. Iced BrowserShell: Opt-in polling, quota floor (<= 5), and TabBadge rollups
    // =========================================================================
    let sandbox = TestSandbox::new("iced_x_polling_badges");
    let profile = bough_iced::ShellProfile::sandboxed("bough", "Bough", false, sandbox.path());
    let x_plugin = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let router = bough_iced::ViewRouter::new().with_plugin(x_plugin);
    let (mut shell, _) = bough_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_poll; ct0=csrf_poll; twid=u%3D4242",
            false,
        );
    }

    // Create a parent Container folder, then open HomeTimeline as child 1
    let _ = shell.update(bough_iced::ShellMessage::ShellCmd(ShellCommand::NewContainer));
    let _ = shell.update(bough_iced::ShellMessage::ShellCmd(ShellCommand::CloseOverlay));
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");

    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;

    let home_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("home_tab_id");
    assert_eq!(mock_state.home_hits.load(Ordering::SeqCst), 1);

    // Default: opt-in auto_refresh is OFF -> 0 active background timers!
    {
        let core = shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        assert_eq!(core.settings.auto_refresh_interval_secs, 60);
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        let topo = bough_runtime::PluginTopology::new(shell.workspace(), X_PLUGIN_ID, None, &[]);
        let ms = bough_runtime::MediaStore::new();
        let snap = bough_runtime::PluginSnapshot {
            tabs,
            topology: topo,
            media: &ms,
        };
        assert!(
            core.subscriptions(snap).timers.is_empty(),
            "No timer may run when all X tabs have opt-in auto_refresh disabled"
        );
    }

    // Step configurable interval in Settings (60 -> 45s) and opt-in home_tab_id to auto-refresh
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::StepAutoRefreshIntervalSecs(-15),
    );
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ToggleAutoRefresh(home_tab_id),
    );
    {
        let core = shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        assert_eq!(core.settings.auto_refresh_interval_secs, 45);
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        assert!(tabs.get(home_tab_id).is_some_and(|t| t.auto_refresh));
        let topo = bough_runtime::PluginTopology::new(shell.workspace(), X_PLUGIN_ID, None, &[]);
        let ms = bough_runtime::MediaStore::new();
        let snap = bough_runtime::PluginSnapshot {
            tabs,
            topology: topo,
            media: &ms,
        };
        let subs = core.subscriptions(snap);
        assert_eq!(subs.timers.len(), 1);
        assert_eq!(
            subs.timers[0].every,
            Duration::from_secs(45),
            "Auto-refresh timer must honor configurable auto_refresh_interval_secs"
        );
    }

    // Open a sibling Bookmarks tab and keep focus on Bookmarks so home_tab_id is in the background
    let _ = shell.update(bough_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged("https://x.com/i/bookmarks".to_string()),
    ));
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;
    let bookmarks_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("bookmarks_tab_id");
    assert_ne!(bookmarks_tab_id, home_tab_id);

    // Quota Floor: drop remaining quota to 5 (<= 5) via a manual interactive refresh,
    // then verify AutoRefreshTick strictly SKIPS polling while remaining <= 5!
    mock_state.remaining_quota.store(5, Ordering::SeqCst);
    let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::RefreshTab(home_tab_id));
    shell.settle_plugin_tasks_async().await;
    assert_eq!(mock_state.home_hits.load(Ordering::SeqCst), 2);

    // Advance server generation so new posts WOULD appear if polled, then fire AutoRefreshTick
    mock_state.generation.store(1, Ordering::SeqCst);
    let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::AutoRefreshTick);
    shell.settle_plugin_tasks_async().await;
    assert_eq!(
        mock_state.home_hits.load(Ordering::SeqCst),
        2,
        "Background auto-refresh MUST skip polling whenever EndpointRateLimiter reports remaining <= 5"
    );

    // Replenish quota (remaining = 40 > 5), then fire AutoRefreshTick:
    // Verify background poll fetches generation 1 (#802 plain, #803 reply to twid 4242, #804 quote of twid 4242)
    // and rolls up TabBadge primary_count = 3, highlight_count = 2 onto home_tab AND parent Container!
    mock_state.remaining_quota.store(40, Ordering::SeqCst);
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.rate_limiter
            .record_rate_limit_window("HomeLatestTimeline", Some(150), Some(40), None);
    }

    let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::AutoRefreshTick);
    shell.settle_plugin_tasks_async().await;
    assert_eq!(
        mock_state.home_hits.load(Ordering::SeqCst),
        3,
        "Background auto-refresh must resume once remaining > 5"
    );

    {
        let tree = shell.focused_tree().expect("tree");
        let home_node = tree.nodes.get(&home_tab_id).expect("home_node");
        assert_eq!(
            home_node.badge.primary_count, 3,
            "3 new unseen XPosts (#802, #803, #804) must populate primary_count"
        );
        assert_eq!(
            home_node.badge.highlight_count, 2,
            "2 twid-targeted XPosts (#803 reply + #804 quote) must populate highlight_count"
        );

        let flat = tree.flatten_visible();
        let container_flat = flat
            .iter()
            .find(|f| f.id == container_id)
            .expect("container_flat");
        assert_eq!(
            container_flat.total_primary_count, 3,
            "Parent Container folder must roll up child primary unread counts"
        );
        assert_eq!(
            container_flat.total_highlight_count, 2,
            "Parent Container folder must roll up child twid-highlight counts"
        );
    }

    // Verify FeedItem unread & highlight flags match!
    {
        let core = shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        let topo = bough_runtime::PluginTopology::new(shell.workspace(), X_PLUGIN_ID, None, &[]);
        let ms = bough_runtime::MediaStore::new();
        let snap = bough_runtime::PluginSnapshot {
            tabs,
            topology: topo,
            media: &ms,
        };
        let route = bough_plugin_x::XRoute::HomeTimeline {
            mode: bough_plugin_x::HomeTimelineMode::Following,
        };
        let feed = core.feed_items(home_tab_id, &route, snap);
        let f801 = feed.iter().find(|f| f.id == "x:801").expect("801");
        let f802 = feed.iter().find(|f| f.id == "x:802").expect("802");
        let f803 = feed.iter().find(|f| f.id == "x:803").expect("803");
        let f804 = feed.iter().find(|f| f.id == "x:804").expect("804");
        assert!(!f801.is_unread && !f801.is_highlighted);
        assert!(f802.is_unread && !f802.is_highlighted);
        assert!(f803.is_unread && f803.is_highlighted);
        assert!(f804.is_unread && f804.is_highlighted);
    }

    // Activating home_tab_id clears unread & highlight badges on both the tab and parent Container!
    let _ = shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::TabSelected(home_tab_id),
    ));
    {
        let tree = shell.focused_tree().expect("tree");
        let home_node = tree.nodes.get(&home_tab_id).expect("home_node");
        assert_eq!(home_node.badge.primary_count, 0);
        assert_eq!(home_node.badge.highlight_count, 0);

        let flat = tree.flatten_visible();
        let container_flat = flat
            .iter()
            .find(|f| f.id == container_id)
            .expect("container_flat");
        assert_eq!(container_flat.total_primary_count, 0);
        assert_eq!(container_flat.total_highlight_count, 0);
    }

    // =========================================================================
    // 2. egui BrowserShell: Background poll TabBadge rollups + activation clear
    // =========================================================================
    mock_state.generation.store(0, Ordering::SeqCst);
    mock_state.remaining_quota.store(40, Ordering::SeqCst);

    let egui_sandbox = TestSandbox::new("egui_x_polling_badges");
    let egui_profile =
        bough_egui::ShellProfile::sandboxed("bough", "Bough", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let egui_router = bough_egui::ViewRouter::new().with_plugin(x_egui);
    let mut egui_shell = bough_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_poll; ct0=csrf_poll; twid=u%3D4242",
            false,
        );
    }
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };

    let wid = egui_shell.workspace().focused_id().expect("wid");
    egui_shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    egui_shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);
    let egui_cid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_cid");

    egui_shell.submit_url("https://x.com/home");
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    let egui_home_id = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_home_id");
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ToggleAutoRefresh(egui_home_id),
    );

    egui_shell.execute_shell_command(Some(wid), ShellCommand::NewTab);
    egui_shell.submit_url("https://x.com/i/bookmarks");
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }

    mock_state.generation.store(1, Ordering::SeqCst);
    egui_shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::AutoRefreshTick);
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }

    {
        let tree = egui_shell.focused_tree().expect("egui tree");
        let home_node = tree.nodes.get(&egui_home_id).expect("home_node");
        assert_eq!(home_node.badge.primary_count, 3);
        assert_eq!(home_node.badge.highlight_count, 2);
        let flat = tree.flatten_visible();
        let cflat = flat.iter().find(|f| f.id == egui_cid).expect("cflat");
        assert_eq!(cflat.total_primary_count, 3);
        assert_eq!(cflat.total_highlight_count, 2);
    }
}
