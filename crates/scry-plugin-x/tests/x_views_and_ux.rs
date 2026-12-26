#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]


#[cfg(all(feature = "iced", feature = "egui"))]
mod polling_and_badges {
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use scry_core::{ShellCommand, TestSandbox};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::{XMessage, XPlugin, X_PLUGIN_ID};
use scry_runtime::{PluginCore as _, RequestPriority};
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
        let mut cfg = scry_runtime::EndpointRateLimitConfig::default();
        cfg.bucket_overrides.insert(
            "HomeLatestTimeline".to_string(),
            scry_runtime::EndpointBucketConfig {
                min_interval: Duration::from_millis(25),
                burst: 1,
                background_floor: 5,
            },
        );
        let limiter = scry_runtime::EndpointRateLimiter::new(cfg);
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
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let x_plugin = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let router = scry_iced::ViewRouter::new().with_plugin(x_plugin);
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();
    if let Some(core) = shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_poll; ct0=csrf_poll; twid=u%3D4242",
            false,
        );
    }

    // Create a parent Container folder, then open HomeTimeline as child 1
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewContainer));
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::CloseOverlay));
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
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
        let topo = scry_runtime::PluginTopology::new(shell.workspace(), X_PLUGIN_ID, None, &[]);
        let ms = scry_runtime::MediaStore::new();
        let snap = scry_runtime::PluginSnapshot {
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
        let topo = scry_runtime::PluginTopology::new(shell.workspace(), X_PLUGIN_ID, None, &[]);
        let ms = scry_runtime::MediaStore::new();
        let snap = scry_runtime::PluginSnapshot {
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
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/i/bookmarks".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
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
        let topo = scry_runtime::PluginTopology::new(shell.workspace(), X_PLUGIN_ID, None, &[]);
        let ms = scry_runtime::MediaStore::new();
        let snap = scry_runtime::PluginSnapshot {
            tabs,
            topology: topo,
            media: &ms,
        };
        let route = scry_plugin_x::XRoute::HomeTimeline {
            mode: scry_plugin_x::HomeTimelineMode::Following,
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
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::TabSelected(home_tab_id),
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
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let egui_router = scry_egui::ViewRouter::new().with_plugin(x_egui);
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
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

}


#[cfg(all(feature = "iced", feature = "egui"))]
mod filters_and_sensitive_blur {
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
        Some("vello-cpu"),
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


}


#[cfg(all(feature = "iced", feature = "egui"))]
mod rich_text_links_and_search_highlights {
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
                if found_mention_pt.is_none()
                    && dbg.contains("ActivateMention")
                    && dbg.contains("rustlang")
                {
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

}
