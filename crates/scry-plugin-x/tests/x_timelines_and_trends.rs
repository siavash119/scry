#![recursion_limit = "512"]

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use scry_core::{
    AuthRecoveryKind, PluginTabStore, STREAM_ACTION_ACTIVATE, STREAM_ACTION_NEXT, ShellTabKind,
    TabId, TabModifyOp, TabTree, TestSandbox, WindowGeometry,
};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XMessage, XPlugin, XRoute,
    XStreamItem, XTabSession, X_PLUGIN_ID,
};
use scry_runtime::{
    MediaStore, PluginCore, PluginEvent, PluginOutcome, PluginRoute, PluginStateRef, PluginTask,
    PluginTopology, PluginUpdateContext, RuntimeRouter, RuntimeWindowId, ShellProfile,
    ShellWorkspace, resolve_and_dispatch_cli,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub type CapturedRequest = (String, String, Vec<(String, String)>);

async fn spawn_mock_server<F>(handler: F) -> (String, Arc<Mutex<Vec<CapturedRequest>>>)
where
    F: Fn(&str, &str, &[(String, String)]) -> (u16, Vec<(String, String)>, Vec<u8>)
        + Send
        + Sync
        + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let log: Arc<Mutex<Vec<CapturedRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let log_clone = Arc::clone(&log);
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let h = Arc::clone(&handler);
            let lg = Arc::clone(&log_clone);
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
                let mut lines = raw.split("\r\n");
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("GET").to_string();
                let path = parts.next().unwrap_or("/").to_string();
                let mut headers = Vec::new();
                for line in lines {
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                    }
                }
                lg.lock()
                    .expect("lock")
                    .push((method.clone(), path.clone(), headers.clone()));
                let (status, extra_headers, body) = h(&method, &path, &headers);
                let reason = match status {
                    200 => "OK",
                    401 => "Unauthorized",
                    403 => "Forbidden",
                    404 => "Not Found",
                    429 => "Too Many Requests",
                    _ => "OK",
                };
                let mut head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (hk, hv) in extra_headers {
                    head.push_str(&format!("{hk}: {hv}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    (format!("http://{addr}"), log)
}

fn signing_html() -> String {
    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    )
}

fn make_tweet_entry(id: u64, handle: &str, text: &str) -> serde_json::Value {
    serde_json::json!({
        "entryId": format!("tweet-{id}"),
        "content": {
            "entryType": "TimelineTimelineItem",
            "itemContent": {
                "itemType": "TimelineTweet",
                "tweet_results": {
                    "result": {
                        "__typename": "Tweet",
                        "rest_id": id.to_string(),
                        "core": {
                            "user_results": {
                                "result": {
                                    "rest_id": format!("u_{id}"),
                                    "legacy": {
                                        "name": format!("Name {handle}"),
                                        "screen_name": handle,
                                        "description": ""
                                    }
                                }
                            }
                        },
                        "legacy": {
                            "id_str": id.to_string(),
                            "full_text": text,
                            "created_at": "Sat Nov 28 06:00:00 +0000 2026",
                            "favorite_count": 5,
                            "retweet_count": 1,
                            "reply_count": 0,
                            "bookmark_count": 0
                        }
                    }
                }
            }
        }
    })
}

fn make_bottom_cursor_entry(cursor_val: &str) -> serde_json::Value {
    serde_json::json!({
        "entryId": "cursor-bottom-0",
        "content": {
            "entryType": "TimelineTimelineItem",
            "itemContent": {
                "itemType": "TimelineTimelineCursor",
                "cursorType": "Bottom",
                "value": cursor_val
            }
        }
    })
}

struct CoreHarness {
    pub plugin: XPlugin,
    pub ws: ShellWorkspace,
    pub wid: RuntimeWindowId,
    pub tabs: PluginTabStore<XTabSession>,
    pub media: MediaStore,
    pub last_nav_actions: Vec<(Option<TabId>, scry_core::NavAction<XRoute>)>,
}

impl CoreHarness {
    fn new(profile: &ShellProfile, base_url: &str) -> Self {
        let mut plugin = XPlugin::new();
        let mut tabs = PluginTabStore::new();
        let pctx = profile.plugin_context(X_PLUGIN_ID);
        let _ = plugin.init(&pctx, Default::default(), &mut tabs);
        plugin = plugin.with_endpoints(XEndpoints::with_loopback_base(base_url));

        let wid = RuntimeWindowId::unique();
        let mut ws = ShellWorkspace::new();
        let _ = ws.open_window(wid, TabTree::new(), WindowGeometry::default(), true);
        Self {
            plugin,
            ws,
            wid,
            tabs,
            media: MediaStore::new(),
            last_nav_actions: Vec::new(),
        }
    }

    fn to_plugin_route(&self, route: &XRoute) -> PluginRoute {
        let meta = self.plugin.route_meta(route);
        PluginRoute::from_typed(X_PLUGIN_ID, meta, route).expect("plugin route")
    }

    async fn open_tab(&mut self, route: XRoute, is_private: bool) -> TabId {
        let pr = self.to_plugin_route(&route);
        let fx = self.ws.modify_tab(
            self.wid,
            TabModifyOp::AddTab {
                parent_id: None,
                title: route.default_title(),
                kind: ShellTabKind::View(pr),
                force_private: is_private,
                select: true,
            },
        );
        let tid = fx.affected_tab.expect("opened tab id");
        let topo = PluginTopology::new(&self.ws, X_PLUGIN_ID, Some(tid), &[]);
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology: topo,
            media: &mut self.media,
        };
        let ctx = PluginUpdateContext {
            active_tab: Some(tid),
            is_private,
            current_window: Some(self.wid),
            ..Default::default()
        };
        let out = self.plugin.on_event(
            ctx,
            state,
            PluginEvent::TabActivated {
                tab_id: tid,
                route,
                is_private,
            },
        );
        self.settle(tid, out).await;
        tid
    }

    async fn send_msg(&mut self, active_tab: TabId, msg: XMessage) {
        let is_priv = self.ws.is_tab_private(active_tab);
        let topo = PluginTopology::new(&self.ws, X_PLUGIN_ID, Some(active_tab), &[]);
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology: topo,
            media: &mut self.media,
        };
        let ctx = PluginUpdateContext {
            active_tab: Some(active_tab),
            is_private: is_priv,
            current_window: Some(self.wid),
            ..Default::default()
        };
        let out = self.plugin.update(ctx, state, msg);
        self.settle(active_tab, out).await;
    }

    async fn send_keybind(&mut self, active_tab: TabId, action_id: &str) {
        let is_priv = self.ws.is_tab_private(active_tab);
        let topo = PluginTopology::new(&self.ws, X_PLUGIN_ID, Some(active_tab), &[]);
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology: topo,
            media: &mut self.media,
        };
        let ctx = PluginUpdateContext {
            active_tab: Some(active_tab),
            is_private: is_priv,
            current_window: Some(self.wid),
            ..Default::default()
        };
        let out = self
            .plugin
            .on_event(ctx, state, PluginEvent::KeybindAction(action_id.to_string()));
        self.settle(active_tab, out).await;
    }

    fn route_of(&self, tab_id: TabId) -> Option<XRoute> {
        let topo = PluginTopology::<XRoute>::new(&self.ws, X_PLUGIN_ID, Some(tab_id), &[]);
        topo.route(tab_id).cloned()
    }

    async fn settle(&mut self, active_tab: TabId, mut outcome: PluginOutcome<XRoute, XMessage>) {
        self.last_nav_actions.clear();
        for _ in 0..8 {
            self.last_nav_actions.append(&mut outcome.nav_actions);
            for upd in outcome.route_updates.drain(..) {
                let pr = self.to_plugin_route(&upd.route);
                let _ = self.ws.modify_tab_by_id(
                    upd.tab_id,
                    TabModifyOp::UpdateRouteInPlace {
                        tab_id: upd.tab_id,
                        title: upd.new_title,
                        kind: ShellTabKind::View(pr),
                        record_history: upd.record_history,
                    },
                );
            }
            let msgs = outcome.tasks.collect_all().await;
            if msgs.is_empty() {
                break;
            }
            let mut next_tasks = Vec::new();
            for msg in msgs {
                let is_priv = self.ws.is_tab_private(active_tab);
                let topo = PluginTopology::new(&self.ws, X_PLUGIN_ID, Some(active_tab), &[]);
                let state = PluginStateRef {
                    tabs: &mut self.tabs,
                    topology: topo,
                    media: &mut self.media,
                };
                let ctx = PluginUpdateContext {
                    active_tab: Some(active_tab),
                    is_private: is_priv,
                    current_window: Some(self.wid),
                    ..Default::default()
                };
                let mut sub_out = self.plugin.update(ctx, state, msg);
                self.last_nav_actions.append(&mut sub_out.nav_actions);
                for upd in sub_out.route_updates.drain(..) {
                    let pr = self.to_plugin_route(&upd.route);
                    let _ = self.ws.modify_tab_by_id(
                        upd.tab_id,
                        TabModifyOp::UpdateRouteInPlace {
                            tab_id: upd.tab_id,
                            title: upd.new_title,
                            kind: ShellTabKind::View(pr),
                            record_history: upd.record_history,
                        },
                    );
                }
                next_tasks.push(sub_out.tasks);
            }
            outcome = PluginOutcome::from_task(PluginTask::batch(next_tasks));
        }
    }
}

#[tokio::test]
async fn home_search_bookmarks_and_list_paginate_urt_preserve_scroll_and_focus_and_gate_unauthenticated() {
    let sandbox = TestSandbox::new("x_timelines_slice1");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    let (base_url, req_log) = spawn_mock_server(|_m, path, _headers| {
        let p = path.split('?').next().unwrap_or(path);
        match p {
            "/" | "/i/embed" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                signing_html().into_bytes(),
            ),
            "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            _ if p.ends_with("/HomeLatestTimeline") => {
                let entries = if path.contains("home_cursor_p2") {
                    vec![
                        make_tweet_entry(1002, "bob_follow", "Following page 1 duplicate 1002"),
                        make_tweet_entry(1003, "carol_follow", "Following page 2 post 1003"),
                    ]
                } else {
                    vec![
                        make_tweet_entry(1001, "alice_follow", "Following page 1 post 1001"),
                        make_tweet_entry(1002, "bob_follow", "Following page 1 post 1002"),
                        make_bottom_cursor_entry("home_cursor_p2"),
                    ]
                };
                let body = serde_json::json!({
                    "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            _ if p.ends_with("/HomeTimeline") => {
                let body = serde_json::json!({
                    "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": [
                        make_tweet_entry(2001, "algo_rank", "For You ranked post 2001")
                    ] }] } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            _ if p.ends_with("/SearchTimeline") => {
                let text = if path.contains("Latest") {
                    "Search Latest result"
                } else if path.contains("Media") {
                    "Search Media result"
                } else {
                    "Search Top result"
                };
                let entries = if path.contains("search_cursor_p2") {
                    vec![make_tweet_entry(3002, "search_p2", "Search page 2 post 3002")]
                } else {
                    vec![
                        make_tweet_entry(3001, "search_p1", text),
                        make_bottom_cursor_entry("search_cursor_p2"),
                    ]
                };
                let body = serde_json::json!({
                    "data": { "search_by_raw_query": { "search_timeline": { "timeline": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            _ if p.ends_with("/Bookmarks") => {
                let entries = if path.contains("bm_cursor_p2") {
                    vec![make_tweet_entry(4002, "saved_p2", "Bookmark page 2 post 4002")]
                } else {
                    vec![
                        make_tweet_entry(4001, "saved_p1", "Bookmark page 1 post 4001"),
                        make_bottom_cursor_entry("bm_cursor_p2"),
                    ]
                };
                let body = serde_json::json!({
                    "data": { "bookmark_timeline_v2": { "timeline": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            _ if p.ends_with("/ListLatestTweetsTimeline") => {
                let entries = if path.contains("list_cursor_p2") {
                    vec![make_tweet_entry(5002, "list_p2", "List page 2 post 5002")]
                } else {
                    vec![
                        make_tweet_entry(5001, "list_p1", "List page 1 post 5001"),
                        make_bottom_cursor_entry("list_cursor_p2"),
                    ]
                };
                let body = serde_json::json!({
                    "data": { "list": { "tweets_timeline": { "timeline": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            _ => (404, vec![], b"not found".to_vec()),
        }
    })
    .await;

    let mut h = CoreHarness::new(&profile, &base_url);

    // 1. Unauthenticated access to HomeTimeline, Search, Bookmarks, List must immediately show MissingSession with ZERO network calls!
    for route in [
        XRoute::HomeTimeline { mode: HomeTimelineMode::Following },
        XRoute::Search { query: "rust".into(), tab: SearchTab::Top },
        XRoute::Bookmarks,
        XRoute::List { list_id: 777 },
    ] {
        let tid = h.open_tab(route, false).await;
        let tstate = h.tabs.get(tid).expect("tab state");
        assert_eq!(
            tstate.auth_recovery.as_ref().map(|r| r.kind),
            Some(AuthRecoveryKind::MissingSession),
            "expected MissingSession when logged out on tab {tid}"
        );
    }
    assert!(
        req_log.lock().expect("lock").is_empty(),
        "session-only routes must fire zero HTTP requests when unauthenticated"
    );

    // 2. Import session cookies; verify PrivateTab STILL shows MissingSession without sending cookies!
    h.plugin.cookie_store.import_from_raw_str(
        "Cookie: auth_token=valid_session_abc; ct0=csrf_tok_123",
        false,
    );
    let priv_tid = h
        .open_tab(
            XRoute::HomeTimeline { mode: HomeTimelineMode::Following },
            true,
        )
        .await;
    assert_eq!(
        h.tabs
            .get(priv_tid)
            .and_then(|t| t.auth_recovery.as_ref().map(|r| r.kind)),
        Some(AuthRecoveryKind::MissingSession)
    );

    // 3. Normal logged-in HomeTimeline (Following -> paginates home_cursor_p2 preserving scroll_y & focus -> switches to For You)
    let home_tid = h
        .open_tab(
            XRoute::HomeTimeline { mode: HomeTimelineMode::Following },
            false,
        )
        .await;

    let items_p1 = h.tabs.get(home_tid).expect("home tab").projected_items();
    assert_eq!(items_p1.len(), 3, "expected 2 posts + 1 LoadMoreTimeline cursor item");
    assert!(matches!(&items_p1[2], XStreamItem::LoadMoreTimeline { cursor } if cursor == "home_cursor_p2"));

    // Move focus to index 1 (post 1002) and record scroll_y = 240.0, then paginate next page!
    h.send_keybind(home_tid, STREAM_ACTION_NEXT).await;
    h.send_msg(
        home_tid,
        XMessage::StreamFocusSynced {
            tab_id: home_tid,
            focused_idx: 1,
            sub_focus: None,
            scroll_y: 240.0,
        },
    )
    .await;
    h.send_msg(home_tid, XMessage::LoadNextTimelinePage(home_tid))
        .await;

    let home_tab = h.tabs.get(home_tid).expect("home tab after p2");
    let items_p2 = home_tab.projected_items();
    assert_eq!(items_p2.len(), 3, "duplicate 1002 must be deduplicated, yielding 1001, 1002, 1003");
    assert_eq!(home_tab.stream.focused_idx, 1, "focused_idx must be preserved across pagination");
    assert_eq!(home_tab.stream.scroll_y, 240.0, "scroll_y must be preserved across pagination");

    // Switch HomeTimeline mode to For You
    h.send_msg(
        home_tid,
        XMessage::SwitchHomeMode {
            tab_id: home_tid,
            mode: HomeTimelineMode::ForYou,
        },
    )
    .await;
    assert_eq!(
        h.route_of(home_tid),
        Some(XRoute::HomeTimeline { mode: HomeTimelineMode::ForYou })
    );
    let for_you_items = h.tabs.get(home_tid).expect("for_you").projected_items();
    assert!(matches!(&for_you_items[0], XStreamItem::Post { post, .. } if post.status_id == 2001));

    // 4. Search Top -> Latest -> Media + cursor pagination via STREAM_ACTION_ACTIVATE on LoadMoreTimeline
    let search_tid = h
        .open_tab(
            XRoute::Search {
                query: "rust async".into(),
                tab: SearchTab::Top,
            },
            false,
        )
        .await;
    h.send_keybind(search_tid, STREAM_ACTION_NEXT).await;
    h.send_keybind(search_tid, STREAM_ACTION_ACTIVATE).await;
    assert_eq!(h.tabs.get(search_tid).expect("search").projected_items().len(), 2);

    for target_tab in [SearchTab::Latest, SearchTab::Media] {
        h.send_msg(
            search_tid,
            XMessage::SwitchSearchTab {
                tab_id: search_tid,
                tab: target_tab,
            },
        )
        .await;
        assert_eq!(
            h.route_of(search_tid),
            Some(XRoute::Search {
                query: "rust async".into(),
                tab: target_tab,
            })
        );
    }

    // 5. Bookmarks & List load and paginate
    for (route, expected_p2_id) in [
        (XRoute::Bookmarks, 4002_u64),
        (XRoute::List { list_id: 987654 }, 5002_u64),
    ] {
        let tid = h.open_tab(route, false).await;
        h.send_msg(tid, XMessage::LoadNextTimelinePage(tid)).await;
        let loaded = h.tabs.get(tid).expect("loaded").projected_items();
        assert_eq!(loaded.len(), 2);
        assert!(matches!(&loaded[1], XStreamItem::Post { post, .. } if post.status_id == expected_p2_id));
    }
}

#[tokio::test]
async fn user_profile_renders_header_switches_posts_replies_media_and_serves_paged_guest_usertweets() {
    let sandbox = TestSandbox::new("x_user_profile_slice2");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    let (base_url, req_log) = spawn_mock_server(|method, path, headers| {
        let p = path.split('?').next().unwrap_or(path);
        let has_cookie = headers.iter().any(|(k, _)| k == "cookie");
        let guest_tok = headers
            .iter()
            .find(|(k, _)| k == "x-guest-token")
            .map(|(_, v)| v.as_str());

        match (method, p) {
            ("GET", "/" | "/i/embed") => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                signing_html().into_bytes(),
            ),
            ("GET", "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js") => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            ("POST", "/1.1/guest/activate.json") => {
                assert!(!has_cookie, "guest/activate.json must not send session cookies");
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    br#"{"guest_token":"987654321098765"}"#.to_vec(),
                )
            }
            ("GET", _) if p.starts_with("/profile_images/") => (
                200,
                vec![("Content-Type".into(), "image/png".into())],
                vec![0x89, b'P', b'N', b'G'],
            ),
            ("GET", _) if p.ends_with("/UserByScreenName") => {
                assert!(
                    has_cookie || guest_tok == Some("987654321098765"),
                    "UserByScreenName requires either session cookie or x-guest-token"
                );
                let body = serde_json::json!({
                    "data": {
                        "user": {
                            "result": {
                                "__typename": "User",
                                "rest_id": "4242",
                                "is_blue_verified": true,
                                "legacy": {
                                    "name": "Rust Language",
                                    "screen_name": "rustlang",
                                    "description": "Empowering everyone https://t.co/rusthome &amp; https://t.co/rustbook",
                                    "followers_count": 325000,
                                    "friends_count": 142,
                                    "statuses_count": 5100,
                                    "profile_image_url_https": "https://pbs.twimg.com/profile_images/4242/avatar_normal.png",
                                    "entities": {
                                        "description": {
                                            "urls": [
                                                {
                                                    "url": "https://t.co/rusthome",
                                                    "expanded_url": "https://www.rust-lang.org",
                                                    "display_url": "rust-lang.org"
                                                },
                                                {
                                                    "url": "https://t.co/rustbook",
                                                    "expanded_url": "https://doc.rust-lang.org/book/",
                                                    "display_url": "doc.rust-lang.org/book/"
                                                }
                                            ]
                                        },
                                        "url": {
                                            "urls": [{
                                                "url": "https://t.co/site",
                                                "expanded_url": "https://foundation.rust-lang.org",
                                                "display_url": "foundation.rust-lang.org"
                                            }]
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            ("GET", _) if p.ends_with("/UserTweets") => {
                assert!(
                    has_cookie || guest_tok == Some("987654321098765"),
                    "UserTweets requires either session cookie or x-guest-token"
                );
                let entries = if path.contains("guest_ut_p2") {
                    vec![make_tweet_entry(6002, "rustlang", "Rust 2026 guest page 2 post")]
                } else {
                    vec![
                        make_tweet_entry(6001, "rustlang", "Rust 2026 release post"),
                        make_bottom_cursor_entry("guest_ut_p2"),
                    ]
                };
                let body = serde_json::json!({
                    "data": { "user": { "result": { "timeline_v2": { "timeline": {
                        "instructions": [{ "type": "TimelineAddEntries", "entries": entries }]
                    } } } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            ("GET", _) if p.ends_with("/UserTweetsAndReplies") => {
                assert!(has_cookie, "UserTweetsAndReplies is authenticated-only");
                let body = serde_json::json!({
                    "data": { "user": { "result": { "timeline_v2": { "timeline": {
                        "instructions": [{ "type": "TimelineAddEntries", "entries": [
                            make_tweet_entry(6101, "rustlang", "Reply from @rustlang")
                        ] }]
                    } } } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            ("GET", _) if p.ends_with("/UserMedia") => {
                assert!(has_cookie, "UserMedia is authenticated-only");
                let body = serde_json::json!({
                    "data": { "user": { "result": { "timeline_v2": { "timeline": {
                        "instructions": [{
                            "type": "TimelineAddEntries",
                            "entries": [{
                                "entryId": "profile-grid-0",
                                "content": {
                                    "entryType": "TimelineTimelineModule",
                                    "items": [{
                                        "entryId": "profile-grid-0-tweet-6201",
                                        "item": {
                                            "itemContent": {
                                                "itemType": "TimelineTweet",
                                                "tweet_results": {
                                                    "result": {
                                                        "__typename": "Tweet",
                                                        "rest_id": "6201",
                                                        "core": { "user_results": { "result": { "rest_id": "4242", "legacy": { "name": "Rust Language", "screen_name": "rustlang", "description": "" } } } },
                                                        "legacy": {
                                                            "id_str": "6201",
                                                            "full_text": "Media grid post",
                                                            "created_at": "Sat Nov 28 06:10:00 +0000 2026"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }]
                                }
                            }]
                        }]
                    } } } } }
                });
                (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
            }
            _ => (404, vec![], b"not found".to_vec()),
        }
    })
    .await;

    let mut h = CoreHarness::new(&profile, &base_url);

    // 1. Unauthenticated UserProfile `Posts` tab activates guest token, loads profile header (with unwrapped bio URLs!) & paginates UserTweets!
    let guest_tid = h
        .open_tab(
            XRoute::UserProfile {
                handle: "rustlang".into(),
                tab: UserProfileTab::Posts,
            },
            false,
        )
        .await;

    let guest_tab = h.tabs.get(guest_tid).expect("guest profile tab");
    let prof = guest_tab
        .user_profile
        .as_ref()
        .expect("user_profile header must be populated in guest mode");
    assert_eq!(prof.name, "Rust Language");
    assert_eq!(prof.handle, "rustlang");
    assert_eq!(
        prof.bio,
        "Empowering everyone https://www.rust-lang.org & https://doc.rust-lang.org/book/"
    );
    assert_eq!(
        prof.website_url.as_deref(),
        Some("https://foundation.rust-lang.org")
    );
    assert_eq!(prof.followers_count, 325_000);
    assert_eq!(prof.following_count, 142);
    assert!(prof.verified);

    // Paginate guest UserTweets page 2!
    h.send_msg(guest_tid, XMessage::LoadNextTimelinePage(guest_tid))
        .await;
    let guest_items = h.tabs.get(guest_tid).expect("guest tab p2").projected_items();
    assert_eq!(guest_items.len(), 2, "expected guest posts 6001 + 6002");

    // Unauthenticated switch to Replies must immediately show MissingSession!
    h.send_msg(
        guest_tid,
        XMessage::SwitchUserProfileTab {
            tab_id: guest_tid,
            tab: UserProfileTab::Replies,
        },
    )
    .await;
    assert_eq!(
        h.tabs
            .get(guest_tid)
            .and_then(|t| t.auth_recovery.as_ref().map(|r| r.kind)),
        Some(AuthRecoveryKind::MissingSession)
    );

    // 2. Import session cookies: verify PrivateTab UserProfile `Posts` STILL uses guest token (zero Cookie headers sent!),
    //    while normal tab switches cleanly across Posts -> Replies -> Media!
    h.plugin.cookie_store.import_from_raw_str(
        "Cookie: auth_token=session_tok_xyz; ct0=csrf_tok_999",
        false,
    );
    req_log.lock().expect("lock").clear();

    let priv_prof_tid = h
        .open_tab(
            XRoute::UserProfile {
                handle: "rustlang".into(),
                tab: UserProfileTab::Posts,
            },
            true,
        )
        .await;
    assert_eq!(
        h.tabs
            .get(priv_prof_tid)
            .expect("priv prof")
            .projected_items()
            .len(),
        2
    );
    for (_, path, hdrs) in req_log.lock().expect("lock").iter() {
        assert!(
            !hdrs.iter().any(|(k, _)| k == "cookie"),
            "PrivateTab UserProfile request {path} must NEVER send session cookies!"
        );
    }

    // Normal authenticated tab switches Posts -> Replies -> Media
    let auth_prof_tid = h
        .open_tab(
            XRoute::UserProfile {
                handle: "rustlang".into(),
                tab: UserProfileTab::Posts,
            },
            false,
        )
        .await;
    h.send_msg(
        auth_prof_tid,
        XMessage::SwitchUserProfileTab {
            tab_id: auth_prof_tid,
            tab: UserProfileTab::Replies,
        },
    )
    .await;
    assert_eq!(
        h.route_of(auth_prof_tid),
        Some(XRoute::UserProfile {
            handle: "rustlang".into(),
            tab: UserProfileTab::Replies,
        })
    );
    let reply_items = h.tabs.get(auth_prof_tid).expect("replies").projected_items();
    assert!(matches!(&reply_items[0], XStreamItem::Post { post, .. } if post.status_id == 6101));

    h.send_msg(
        auth_prof_tid,
        XMessage::SwitchUserProfileTab {
            tab_id: auth_prof_tid,
            tab: UserProfileTab::Media,
        },
    )
    .await;
    assert_eq!(
        h.route_of(auth_prof_tid),
        Some(XRoute::UserProfile {
            handle: "rustlang".into(),
            tab: UserProfileTab::Media,
        })
    );
    let media_items = h.tabs.get(auth_prof_tid).expect("media").projected_items();
    assert!(matches!(&media_items[0], XStreamItem::Post { post, .. } if post.status_id == 6201));
}

fn build_467_woeid_json() -> String {
    let mut places = Vec::with_capacity(467);
    places.push(serde_json::json!({
        "name": "Worldwide",
        "placeType": { "code": 19, "name": "Supername" },
        "url": "http://where.yahooapis.com/v1/place/1",
        "parentid": 0,
        "country": "",
        "woeid": 1,
        "countryCode": null
    }));
    places.push(serde_json::json!({
        "name": "United States",
        "placeType": { "code": 12, "name": "Country" },
        "url": "http://where.yahooapis.com/v1/place/23424977",
        "parentid": 1,
        "country": "United States",
        "woeid": 23424977,
        "countryCode": "US"
    }));
    places.push(serde_json::json!({
        "name": "Tokyo",
        "placeType": { "code": 7, "name": "Town" },
        "url": "http://where.yahooapis.com/v1/place/1118370",
        "parentid": 23424856,
        "country": "Japan",
        "woeid": 1118370,
        "countryCode": "JP"
    }));
    places.push(serde_json::json!({
        "name": "London",
        "placeType": { "code": 7, "name": "Town" },
        "url": "http://where.yahooapis.com/v1/place/44418",
        "parentid": 23424975,
        "country": "United Kingdom",
        "woeid": 44418,
        "countryCode": "GB"
    }));
    for idx in 4..467 {
        let woeid = 10_000_000 + (idx as u32);
        places.push(serde_json::json!({
            "name": format!("RegionCity{idx}"),
            "placeType": { "code": 7, "name": "Town" },
            "url": format!("http://where.yahooapis.com/v1/place/{woeid}"),
            "parentid": 1,
            "country": "TestCountry",
            "woeid": woeid,
            "countryCode": "TC"
        }));
    }
    assert_eq!(places.len(), 467);
    serde_json::Value::Array(places).to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trends_467_locations_bearer_only_per_tab_and_default_woeid_cli_and_logged_in_explore_categories() {
    let sandbox = TestSandbox::new("x_trends_and_explore_slice3");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let available_467_body = build_467_woeid_json();

    let (base_url, req_log) = spawn_mock_server(move |method, path, headers| {
        let p = path.split('?').next().unwrap_or(path);
        let has_guest_tok = headers.iter().any(|(k, _)| k == "x-guest-token");
        let auth_hdr = headers
            .iter()
            .find(|(k, _)| k == "authorization")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");

        match (method, p) {
            ("GET", "/" | "/i/embed") => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                signing_html().into_bytes(),
            ),
            ("GET", "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js") => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            ("POST", "/1.1/guest/activate.json") => (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"guest_token":"guest_tok_must_not_leak_to_trends"}"#.to_vec(),
            ),
            ("GET", "/1.1/trends/available.json") => {
                assert!(
                    auth_hdr.starts_with("Bearer AAAAAAAAAAAAAAAAAAAAANRILg"),
                    "trends/available.json must carry public web Bearer token"
                );
                assert!(
                    !has_guest_tok,
                    "trends/available.json must NEVER send x-guest-token"
                );
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    available_467_body.clone().into_bytes(),
                )
            }
            ("GET", "/1.1/trends/place.json") => {
                assert!(
                    auth_hdr.starts_with("Bearer AAAAAAAAAAAAAAAAAAAAANRILg"),
                    "trends/place.json must carry public web Bearer token"
                );
                assert!(
                    !has_guest_tok,
                    "trends/place.json must NEVER send x-guest-token so 180/15m budget is preserved!"
                );
                let (loc_name, woeid, top_trend, top_query) = if path.contains("id=1118370") {
                    ("Tokyo", 1118370, "#RustTokyo", "%23RustTokyo")
                } else if path.contains("id=44418") {
                    ("London", 44418, "Rust London", "%22Rust+London%22")
                } else {
                    ("Worldwide", 1, "#scryBrowser", "%23scryBrowser")
                };
                let body = serde_json::json!([{
                    "trends": [
                        {
                            "name": top_trend,
                            "url": format!("http://twitter.com/search?q={top_query}"),
                            "promoted_content": null,
                            "query": top_query,
                            "tweet_volume": 48200
                        },
                        {
                            "name": "WebGPU",
                            "url": "http://twitter.com/search?q=WebGPU",
                            "promoted_content": null,
                            "query": "WebGPU",
                            "tweet_volume": 12900
                        }
                    ],
                    "as_of": "2026-11-28T07:00:00Z",
                    "created_at": "2026-11-28T06:55:00Z",
                    "locations": [{ "name": loc_name, "woeid": woeid }]
                }]);
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    body.to_string().into_bytes(),
                )
            }
            ("GET", _) if p.ends_with("/ExplorePage") => {
                // Intentionally return UN-PADDED base64 timeline IDs (`len % 4 != 0`) to verify `=` padding!
                // "VGltZWxpbmU6MTAA" without padding -> "VGltZWxpbmU6MTA" (len 15 -> must become "VGltZWxpbmU6MTA=")
                // "VGltZWxpbmU6bmV3cw==" without padding -> "VGltZWxpbmU6bmV3cw" (len 18 -> must become "VGltZWxpbmU6bmV3cw==")
                let body = serde_json::json!({
                    "data": {
                        "explore_page": {
                            "body": {
                                "timelines": [
                                    { "id": "for-you", "label": "For You", "timeline": { "id": "VGltZWxpbmU6MTA" } },
                                    { "id": "trending", "label": "Trending", "timeline": { "id": "VGltZWxpbmU6MjA" } },
                                    { "id": "news_unified", "label": "News", "timeline": { "id": "VGltZWxpbmU6bmV3cw" } },
                                    { "id": "sports_unified", "label": "Sports", "timeline": { "id": "VGltZWxpbmU6c3BvcnRz" } },
                                    { "id": "entertainment_unified", "label": "Entertainment", "timeline": { "id": "VGltZWxpbmU6ZW50" } }
                                ]
                            }
                        }
                    }
                });
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    body.to_string().into_bytes(),
                )
            }
            ("GET", _) if p.ends_with("/GenericTimelineById") => {
                let decoded_path = scry_plugin_x::client::timelines::percent_decode_component(path);
                // Extract timelineId from variables JSON in query string and verify `=` base64 padding!
                let vars_part = decoded_path
                    .split("variables=")
                    .nth(1)
                    .and_then(|s| s.split('&').next())
                    .unwrap_or("{}");
                let vars: serde_json::Value = serde_json::from_str(vars_part).unwrap_or_default();
                let tl_id = vars
                    .get("timelineId")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                assert!(
                    !tl_id.is_empty() && tl_id.len().is_multiple_of(4),
                    "GenericTimelineById timelineId MUST be `=`-padded to a multiple of 4 chars, got '{tl_id}'"
                );
                let label = match tl_id {
                    "VGltZWxpbmU6MTA=" => "Explore For You post",
                    "VGltZWxpbmU6MjA=" => "Explore Trending post",
                    "VGltZWxpbmU6bmV3cw==" => "Explore News post",
                    "VGltZWxpbmU6c3BvcnRz" => "Explore Sports post",
                    "VGltZWxpbmU6ZW50" => "Explore Entertainment post",
                    _ => "Explore Generic post",
                };
                let body = serde_json::json!({
                    "data": {
                        "timeline": {
                            "timeline": {
                                "instructions": [{
                                    "type": "TimelineAddEntries",
                                    "entries": [
                                        {
                                            "entryId": "trend-explore-1",
                                            "content": {
                                                "entryType": "TimelineTimelineItem",
                                                "itemContent": {
                                                    "itemType": "TimelineTrend",
                                                    "name": "#ExploreTopic",
                                                    "trend_url": { "url": "twitter://trending?query=%23ExploreTopic" },
                                                    "trend_metadata": {
                                                        "domain_context": "Technology · Trending",
                                                        "meta_description": "25.4K posts"
                                                    }
                                                }
                                            }
                                        },
                                        make_tweet_entry(7001, "explore_editor", label)
                                    ]
                                }]
                            }
                        }
                    }
                });
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    body.to_string().into_bytes(),
                )
            }
            _ => (404, vec![], b"not found".to_vec()),
        }
    })
    .await;

    // 1. Test `scry x trends` and `scry-x trends Tokyo` headless CLI on a separate OS thread (since resolve_and_dispatch_cli blocks on its own runtime or reqwest)
    {
        let cli_sandbox = TestSandbox::new("x_trends_cli_sandbox");
        let cli_profile = ShellProfile::sandboxed("scry", "scry", false, &cli_sandbox);
        let standalone_cli_profile =
            ShellProfile::sandboxed("scry-x", "scry-x", true, cli_sandbox.join("standalone"));
        let base_for_cli = base_url.clone();
        let cli_handle = std::thread::spawn(move || {
            let mut router = RuntimeRouter::new();
            router.register_plugin(
                XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base_for_cli)),
            );
            let res_worldwide = resolve_and_dispatch_cli(
                &router,
                cli_profile,
                &["x".to_string(), "trends".to_string()],
            );
            assert!(res_worldwide.is_ok(), "scry x trends failed: {res_worldwide:?}");

            let res_tokyo = resolve_and_dispatch_cli(
                &router,
                standalone_cli_profile,
                &["trends".to_string(), "Tokyo".to_string()],
            );
            assert!(res_tokyo.is_ok(), "scry-x trends Tokyo failed: {res_tokyo:?}");
        });
        cli_handle.join().expect("cli thread");
    }

    let mut h = CoreHarness::new(&profile, &base_url);

    // Pre-seed a cached guest token on `client` to prove `trends/available.json` & `trends/place.json` STILL omit `x-guest-token`!
    let _ = h.plugin.client.ensure_guest_token().await.expect("guest tok");

    // 2. PrivateTab Trends: zero disk writes, loads all 467 WOEID locations in RAM, bearer-only (no x-guest-token)!
    let priv_trends_tid = h
        .open_tab(
            XRoute::Trends {
                woeid: 1,
                explore_tab: None,
            },
            true,
        )
        .await;
    let priv_tab = h.tabs.get(priv_trends_tid).expect("priv trends");
    assert_eq!(
        priv_tab.trend_locations.len(),
        467,
        "Trends tab must load all 467 WOEID TrendLocations"
    );
    assert!(
        !profile
            .plugin_context(X_PLUGIN_ID)
            .plugin_data_dir
            .join("trend_locations_cache.json")
            .exists(),
        "PrivateTab Trends must NEVER write trend_locations_cache.json to disk!"
    );

    // 3. Normal Trends tabs: two independent tabs select Tokyo (1118370) and London (44418) independently with zero server-side mutation!
    let tab_a = h
        .open_tab(
            XRoute::Trends {
                woeid: 1,
                explore_tab: None,
            },
            false,
        )
        .await;
    let tab_b = h
        .open_tab(
            XRoute::Trends {
                woeid: 1,
                explore_tab: None,
            },
            false,
        )
        .await;

    h.send_msg(
        tab_a,
        XMessage::SelectTrendLocation {
            tab_id: tab_a,
            woeid: 1118370,
        },
    )
    .await;
    h.send_msg(
        tab_b,
        XMessage::SelectTrendLocation {
            tab_id: tab_b,
            woeid: 44418,
        },
    )
    .await;

    assert_eq!(
        h.route_of(tab_a),
        Some(XRoute::Trends {
            woeid: 1118370,
            explore_tab: None,
        })
    );
    assert_eq!(
        h.route_of(tab_b),
        Some(XRoute::Trends {
            woeid: 44418,
            explore_tab: None,
        })
    );
    let items_a = h.tabs.get(tab_a).expect("tab_a").projected_items();
    let items_b = h.tabs.get(tab_b).expect("tab_b").projected_items();
    assert!(matches!(&items_a[0], XStreamItem::Trend { trend } if trend.name == "#RustTokyo" && trend.query == "#RustTokyo"));
    assert!(matches!(&items_b[0], XStreamItem::Trend { trend } if trend.name == "Rust London" && trend.query == "\"Rust London\""));

    // Clicking / activating trend on tab_a opens Search route with decoded `#RustTokyo` query!
    h.send_keybind(tab_a, STREAM_ACTION_ACTIVATE).await;
    assert_eq!(h.last_nav_actions.len(), 1);
    assert_eq!(
        h.last_nav_actions[0].1.route(),
        &XRoute::Search {
            query: "#RustTokyo".into(),
            tab: SearchTab::Top,
        }
    );

    // Setting default TrendLocation in Settings makes bare `x://trends` open at that default WOEID!
    h.send_msg(
        tab_a,
        XMessage::SetDefaultTrendLocationInput("Tokyo".to_string()),
    )
    .await;
    assert_eq!(h.plugin.settings.default_trend_woeid, 1118370);
    let (nav_default, _) = h
        .plugin
        .parse_url("x://trends", None, false)
        .expect("parse bare x://trends");
    assert_eq!(
        nav_default.route(),
        &XRoute::Trends {
            woeid: 1118370,
            explore_tab: None,
        }
    );

    // Verify ZERO server-side account Explore mutation calls (`set_explore_settings.json`) were ever sent!
    assert!(
        !req_log
            .lock()
            .expect("lock")
            .iter()
            .any(|(_, path, _)| path.contains("set_explore_settings")),
        "Trends must NEVER mutate server-side account Explore settings!"
    );

    // 4. Logged-in Explore categories (`For You`, `Trending`, `News`, `Sports`, `Entertainment`) via `ExplorePage` + `=`-padded `GenericTimelineById`!
    // First confirm logged-out Explore shows MissingSession:
    let explore_unauth = h
        .open_tab(
            XRoute::Trends {
                woeid: 1,
                explore_tab: Some(ExploreCategory::News),
            },
            false,
        )
        .await;
    assert_eq!(
        h.tabs
            .get(explore_unauth)
            .and_then(|t| t.auth_recovery.as_ref().map(|r| r.kind)),
        Some(AuthRecoveryKind::MissingSession)
    );

    // Now import cookies and switch across all 5 Explore categories!
    h.plugin.cookie_store.import_from_raw_str(
        "Cookie: auth_token=explore_session_tok; ct0=explore_csrf_tok",
        false,
    );
    let explore_tid = h
        .open_tab(
            XRoute::Trends {
                woeid: 1,
                explore_tab: Some(ExploreCategory::ForYou),
            },
            false,
        )
        .await;

    for (cat, expected_post_text) in [
        (ExploreCategory::ForYou, "Explore For You post"),
        (ExploreCategory::Trending, "Explore Trending post"),
        (ExploreCategory::News, "Explore News post"),
        (ExploreCategory::Sports, "Explore Sports post"),
        (ExploreCategory::Entertainment, "Explore Entertainment post"),
    ] {
        h.send_msg(
            explore_tid,
            XMessage::SwitchExploreCategory {
                tab_id: explore_tid,
                category: Some(cat),
            },
        )
        .await;
        assert_eq!(
            h.route_of(explore_tid),
            Some(XRoute::Trends {
                woeid: 1,
                explore_tab: Some(cat),
            })
        );
        let cat_items = h.tabs.get(explore_tid).expect("explore tab").projected_items();
        assert_eq!(cat_items.len(), 2, "expected 1 curated trend + 1 curated post on {cat:?}");
        assert!(matches!(&cat_items[0], XStreamItem::Trend { trend } if trend.name == "#ExploreTopic"));
        assert!(matches!(&cat_items[1], XStreamItem::Post { post, .. } if post.text == expected_post_text));
    }
}

#[tokio::test]
async fn logged_out_and_private_protected_user_profile_surfaces_missing_session_banner_without_usertweets() {
    let sandbox = TestSandbox::new("x_protected_profile_missing_session");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    let (base_url, req_log) = spawn_mock_server(|method, path, _headers| {
        let p = path.split('?').next().unwrap_or(path);
        match (method, p) {
            ("POST", "/1.1/guest/activate.json") => (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"guest_token":"guest_prot_123"}"#.to_vec(),
            ),
            ("GET", _) if p.ends_with("/UserByScreenName") => {
                if path.contains("locked_alice") {
                    let body = serde_json::json!({
                        "data": {
                            "user": {
                                "result": {
                                    "__typename": "User",
                                    "rest_id": "8801",
                                    "privacy": { "protected": true },
                                    "legacy": {
                                        "name": "Locked Alice",
                                        "screen_name": "locked_alice",
                                        "description": "Protected bio",
                                        "protected": true,
                                        "followers_count": 42,
                                        "friends_count": 19,
                                        "statuses_count": 500
                                    }
                                }
                            }
                        }
                    });
                    (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
                } else if path.contains("unavailable_prot") {
                    let body = serde_json::json!({
                        "data": {
                            "user": {
                                "result": {
                                    "__typename": "UserUnavailable",
                                    "reason": "Protected"
                                }
                            }
                        }
                    });
                    (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
                } else {
                    let body = serde_json::json!({ "data": {} });
                    (200, vec![("Content-Type".into(), "application/json".into())], body.to_string().into_bytes())
                }
            }
            ("GET", _) if p.ends_with("/UserTweets") => (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"data":{"user":{"result":{"timeline_v2":{"timeline":{"instructions":[]}}}}}}"#.to_vec(),
            ),
            _ => (404, vec![], b"not found".to_vec()),
        }
    })
    .await;

    let mut h = CoreHarness::new(&profile, &base_url);

    // 1. Logged-out protected user `locked_alice` -> populates profile header AND surfaces AuthRecoveryBanner::MissingSession without calling UserTweets!
    let tid_locked = h
        .open_tab(
            XRoute::UserProfile {
                handle: "locked_alice".into(),
                tab: UserProfileTab::Posts,
            },
            false,
        )
        .await;
    let tab_locked = h.tabs.get(tid_locked).expect("locked_alice tab");
    assert_eq!(
        tab_locked.user_profile.as_ref().map(|p| (p.handle.as_str(), p.protected)),
        Some(("locked_alice", true))
    );
    assert_eq!(
        tab_locked.auth_recovery.as_ref().map(|r| r.kind),
        Some(AuthRecoveryKind::MissingSession),
        "Protected UserProfile in guest mode must surface AuthRecoveryBanner::MissingSession"
    );
    assert!(
        !req_log
            .lock()
            .expect("lock")
            .iter()
            .any(|(_, p, _)| p.contains("/UserTweets")),
        "Guest protected UserProfile must NOT fire doomed /UserTweets request"
    );

    // 2. UserUnavailable with reason Protected (or Nsfw*) in guest mode -> MissingSession (NOT NotFound!)
    let tid_unavail = h
        .open_tab(
            XRoute::UserProfile {
                handle: "unavailable_prot".into(),
                tab: UserProfileTab::Posts,
            },
            false,
        )
        .await;
    assert_eq!(
        h.tabs
            .get(tid_unavail)
            .and_then(|t| t.auth_recovery.as_ref().map(|r| r.kind)),
        Some(AuthRecoveryKind::MissingSession),
        "Guest UserUnavailable Protected must surface MissingSession"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_x_timeline_media_prioritizes_visible_posts_and_uses_high_cdn_concurrency() {
    use std::time::{Duration, Instant};

    let sandbox = TestSandbox::new("repro_x_timeline_media_hydration_latency");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    // Seed authenticated .x.com cookies so HomeTimeline fetches normally.
    let x_data_dir = profile.plugin_context(X_PLUGIN_ID).plugin_data_dir;
    std::fs::create_dir_all(&x_data_dir).expect("mkdir");
    let cstore = scry_plugin_x::XCookieStore::load_from_path(x_data_dir.join("cookies.json"));
    cstore.import_from_raw_str("Cookie: auth_token=tok; ct0=csrf; twid=u%3D1", false);
    cstore.save().expect("save cookies");

    // Tiny valid 1x1 PNG (67 bytes)
    let tiny_png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let start = Instant::now();
    let media_arrivals: Arc<Mutex<Vec<(u128, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let arrivals_cl = Arc::clone(&media_arrivals);
    let html = signing_html();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let base = format!("http://{addr}");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = html.clone();
            let tiny_png = tiny_png.clone();
            let arrivals_cl = Arc::clone(&arrivals_cl);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let raw = String::from_utf8_lossy(&buf[..n]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let path_only = path.split('?').next().unwrap_or(&path);
                let (status, ct, body): (u16, &str, Vec<u8>) = if path_only == "/"
                    || path_only == "/i/embed"
                {
                    (200, "text/html", html.into_bytes())
                } else if path_only == "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js"
                {
                    (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    )
                } else if path_only.contains("HomeLatestTimeline")
                    || path_only.contains("HomeTimeline")
                {
                    let mut entries = Vec::new();
                    for i in 1..=40u64 {
                        let id = 900_000 + i;
                        entries.push(serde_json::json!({
                            "entryId": format!("tweet-{id}"),
                            "content": {
                                "entryType": "TimelineTimelineItem",
                                "itemContent": {
                                    "itemType": "TimelineTweet",
                                    "tweet_results": {
                                        "result": {
                                            "__typename": "Tweet",
                                            "rest_id": id.to_string(),
                                            "core": {
                                                "user_results": {
                                                    "result": {
                                                        "rest_id": format!("u_{i}"),
                                                        "legacy": {
                                                            "name": format!("User {i}"),
                                                            "screen_name": format!("user_{i}"),
                                                            "profile_image_url_https": format!("https://pbs.twimg.com/profile_images/av_{i}_normal.png"),
                                                            "description": ""
                                                        }
                                                    }
                                                }
                                            },
                                            "legacy": {
                                                "id_str": id.to_string(),
                                                "full_text": format!("Post {i} with images"),
                                                "created_at": "Sat Dec 12 10:00:00 +0000 2026",
                                                "extended_entities": {
                                                    "media": [
                                                        {
                                                            "id_str": format!("m_{i}_a"),
                                                            "type": "photo",
                                                            "media_url_https": format!("https://pbs.twimg.com/media/photo_{i}_a.png"),
                                                            "original_info": { "width": 1600, "height": 1200 }
                                                        },
                                                        {
                                                            "id_str": format!("m_{i}_b"),
                                                            "type": "photo",
                                                            "media_url_https": format!("https://pbs.twimg.com/media/photo_{i}_b.png"),
                                                            "original_info": { "width": 1600, "height": 1200 }
                                                        }
                                                    ]
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }));
                    }
                    let payload = serde_json::json!({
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
                    (200, "application/json", serde_json::to_vec(&payload).expect("json"))
                } else if path_only.starts_with("/profile_images/")
                    || path_only.starts_with("/media/")
                {
                    arrivals_cl
                        .lock()
                        .expect("lock")
                        .push((start.elapsed().as_millis(), path.clone()));
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    (200, "image/png", tiny_png)
                } else {
                    (404, "text/plain", b"not found".to_vec())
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

    let mut h = CoreHarness::new(&profile, &base);
    let route = XRoute::HomeTimeline {
        mode: HomeTimelineMode::Following,
    };
    let pr = h.to_plugin_route(&route);
    let fx = h.ws.modify_tab(
        h.wid,
        TabModifyOp::AddTab {
            parent_id: None,
            title: route.default_title(),
            kind: ShellTabKind::View(pr),
            force_private: false,
            select: true,
        },
    );
    let tid = fx.affected_tab.expect("tab id");

    let t0 = Instant::now();
    let pending_tasks = {
        let topo = PluginTopology::new(&h.ws, X_PLUGIN_ID, Some(tid), &[]);
        let state = PluginStateRef {
            tabs: &mut h.tabs,
            topology: topo,
            media: &mut h.media,
        };
        let ctx = PluginUpdateContext {
            active_tab: Some(tid),
            is_private: false,
            current_window: Some(h.wid),
            ..Default::default()
        };
        h.plugin
            .on_event(
                ctx,
                state,
                PluginEvent::TabActivated {
                    tab_id: tid,
                    route,
                    is_private: false,
                },
            )
            .tasks
    };

    // Drive all PluginTasks CONCURRENTLY (matching BrowserShell's tokio::spawn execution).
    let mut media_fetched_count = 0usize;
    let mut top5_hydrated_ms: Option<u128> = None;
    let top5_ids: std::collections::HashSet<String> = (1..=5)
        .flat_map(|i| [format!("m_{i}_a"), format!("m_{i}_b")])
        .collect();
    let (mut pending_ready, mut pending_futs) = pending_tasks.into_parts();
    for _round in 0..16 {
        let ready = std::mem::take(&mut pending_ready);
        let futs = std::mem::take(&mut pending_futs);
        if ready.is_empty() && futs.is_empty() {
            break;
        }
        let mut join_set = tokio::task::JoinSet::new();
        for fut in futs {
            join_set.spawn(fut);
        }
        for msg in ready {
            let topo = PluginTopology::new(&h.ws, X_PLUGIN_ID, Some(tid), &[]);
            let state = PluginStateRef {
                tabs: &mut h.tabs,
                topology: topo,
                media: &mut h.media,
            };
            let ctx = PluginUpdateContext {
                active_tab: Some(tid),
                is_private: false,
                current_window: Some(h.wid),
                ..Default::default()
            };
            let out = h.plugin.update(ctx, state, msg);
            let (r, f) = out.tasks.into_parts();
            pending_ready.extend(r);
            pending_futs.extend(f);
        }
        while let Some(res) = join_set.join_next().await {
            if let Ok(msg) = res {
                if matches!(msg, XMessage::MediaFetched { .. }) {
                    media_fetched_count += 1;
                }
                let topo = PluginTopology::new(&h.ws, X_PLUGIN_ID, Some(tid), &[]);
                let state = PluginStateRef {
                    tabs: &mut h.tabs,
                    topology: topo,
                    media: &mut h.media,
                };
                let ctx = PluginUpdateContext {
                    active_tab: Some(tid),
                    is_private: false,
                    current_window: Some(h.wid),
                    ..Default::default()
                };
                let out = h.plugin.update(ctx, state, msg);
                let (r, f) = out.tasks.into_parts();
                pending_ready.extend(r);
                pending_futs.extend(f);
                if top5_hydrated_ms.is_none()
                    && let Some(tab) = h.tabs.get(tid)
                    && top5_ids.iter().all(|id| tab.media_thumbs.contains_key(id))
                {
                    top5_hydrated_ms = Some(t0.elapsed().as_millis());
                }
            }
        }
    }

    let elapsed = t0.elapsed();
    let top5_ms = top5_hydrated_ms.unwrap_or(elapsed.as_millis());
    assert!(
        media_fetched_count >= 80,
        "expected >=80 media items hydrated, got {media_fetched_count}"
    );
    assert!(
        top5_ms < 450,
        "Top 5 visible X posts' 10 thumbnails took {top5_ms} ms (expected < 450 ms at 120ms RTT)!"
    );
    assert!(
        elapsed < Duration::from_millis(1200),
        "80 X thumbnails at 120ms RTT took {} ms (expected < 1200 ms)!",
        elapsed.as_millis()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cached_for_you_hydration_downloads_missing_post_and_quoted_thumbnails_without_tab_switch() {
    let sandbox = TestSandbox::new("x_for_you_cached_hydration_missing_thumbs");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    let x_data_dir = profile.plugin_context(X_PLUGIN_ID).plugin_data_dir;
    std::fs::create_dir_all(&x_data_dir).expect("mkdir");
    let cstore = scry_plugin_x::XCookieStore::load_from_path(x_data_dir.join("cookies.json"));
    cstore.import_from_raw_str("Cookie: auth_token=tok; ct0=csrf; twid=u%3D1", false);
    cstore.save().expect("save cookies");

    let tiny_png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let base = format!("http://{addr}");
    let png_srv = tiny_png.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let png = png_srv.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let raw = String::from_utf8_lossy(&buf[..n]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                if path.contains("/media/") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        png.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.write_all(&png).await;
                } else {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            });
        }
    });

    // Seed a fresh (non-stale) ForYou feed in SQLite where post 1's thumb is on disk
    // and post 2's thumb (plus a quoted post's thumb) are missing from disk.
    let rolling_dir = profile.plugin_rolling_cache_dir(&scry_core::ShellSettings::default(), X_PLUGIN_ID);
    let store = scry_plugin_x::XStore::from_settings_with_rolling_dir(
        &x_data_dir,
        &rolling_dir,
        &scry_plugin_x::XSettings::default(),
    );
    let now = chrono::Utc::now().timestamp();
    let mk_img = |mid: &str| scry_plugin_x::XMediaAttachment {
        media_id: mid.to_string(),
        kind: scry_plugin_x::XMediaKind::Image,
        thumb_url: format!("{base}/media/{mid}.png"),
        full_urls: vec![format!("{base}/media/{mid}.png")],
        video_mp4_url: None,
        width: Some(100),
        height: Some(100),
        alt_text: None,
        thumb_key: None,
        full_key: None,
    };
    let mk_post = |sid: u64, text: &str| scry_plugin_x::XPost {
        status_id: sid,
        text: text.to_string(),
        ..Default::default()
    };
    let mut quoted = mk_post(700_003, "Quoted with img");
    quoted.media = vec![mk_img("m_quoted_missing")];
    let mut p1 = mk_post(700_001, "Cached thumb");
    p1.media = vec![mk_img("m_cached")];
    let mut p2 = mk_post(700_002, "Missing thumb");
    p2.media = vec![mk_img("m_missing")];
    p2.quoted_post = Some(Box::new(quoted));

    let page = scry_plugin_x::TimelinePage {
        posts: vec![p1, p2],
        trends: Vec::new(),
        top_cursor: None,
        bottom_cursor: None,
        resolved_location_name: None,
    };
    let route = XRoute::HomeTimeline {
        mode: HomeTimelineMode::ForYou,
    };
    let _ = store
        .ingest_feed_view(
            &route.canonical_url(),
            None,
            &page,
            false,
            scry_core::RetentionPolicy::RollingWithArchived,
            now,
        )
        .expect("ingest feed");
    // Only write m_cached to disk; m_missing & m_quoted_missing are missing!
    let _ = store
        .write_thumb_bytes(700_001, "m_cached", "png", &tiny_png, false, now)
        .expect("write cached thumb");
    drop(store);

    let mut h = CoreHarness::new(&profile, &base);
    let tid = h.open_tab(route.clone(), false).await;

    let tab = h.tabs.get(tid).expect("tab");
    assert!(
        tab.media_thumbs.contains_key("m_cached"),
        "m_cached should be hydrated from disk"
    );
    assert!(
        tab.media_thumbs.contains_key("m_missing"),
        "m_missing MUST download on initial For You tab activation without switching tabs!"
    );
    assert!(
        tab.media_thumbs.contains_key("m_quoted_missing"),
        "m_quoted_missing MUST download on initial For You tab activation without switching tabs!"
    );
}
