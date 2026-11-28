#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::Arc;

use base64::Engine as _;
use bough_core::{
    ContainerViewMode, DomainKeyCode, FeedItem, KeyPressInput, NavAction, TestSandbox,
};
use bough_plugin_x::client::XEndpoints;
use bough_plugin_x::{XPlugin, XStreamItem, X_PLUGIN_ID};
use bough_runtime::{
    ActiveSurface, PluginCore, PluginOutcome, PluginRouteMeta, PluginSnapshot, PluginStateRef,
    PluginTask, PluginUpdateContext,
};
use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DummyNoteRoute(String);

#[derive(Default)]
struct DummyNotePlugin;

impl PluginCore for DummyNotePlugin {
    type Route = DummyNoteRoute;
    type Settings = ();
    type Message = ();
    type TabState = ();

    fn id(&self) -> &'static str {
        "notes"
    }

    fn name(&self) -> &'static str {
        "Notes"
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(format!("note:{}", route.0)),
            default_title: format!("Note: {}", route.0),
            icon: "📝".to_string(),
            display_type: "Note".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let slug = input.trim().strip_prefix("note:")?;
        Some((
            NavAction::FocusOrOpen {
                title: format!("Note: {slug}"),
                route: DummyNoteRoute(slug.to_string()),
                focus: true,
            },
            PluginTask::none(),
        ))
    }

    fn update(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn feed_items(
        &self,
        tab_id: bough_core::TabId,
        route: &Self::Route,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        vec![FeedItem {
            id: format!("note:{}", route.0),
            plugin_id: "notes".to_string(),
            plugin_badge: "📝".to_string(),
            source_tab_id: tab_id,
            source_label: format!("note:{}", route.0),
            author: Some("Local User".to_string()),
            title: Some(format!("Research {}", route.0)),
            body_summary: "Interleaved cross-plugin note entry".to_string(),
            // Sat Nov 28 08:02:30 +0000 2026 -> strictly between 08:02:00 (#702) and 08:03:00 (#703)!
            timestamp_unix: 1_795_852_950,
            timestamp_display: "2026-11-28 08:02 UTC".to_string(),
            thumbnail_path: None,
            is_unread: false,
            is_highlighted: false,
            target_url: format!("note:{}", route.0),
        }]
    }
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

fn make_tweet_json(id: u64, handle: &str, text: &str, created_at: &str) -> serde_json::Value {
    serde_json::json!({
        "__typename": "Tweet",
        "rest_id": id.to_string(),
        "core": {
            "user_results": {
                "result": {
                    "rest_id": format!("u_{id}"),
                    "legacy": {
                        "name": format!("User {handle}"),
                        "screen_name": handle,
                        "description": ""
                    }
                }
            }
        },
        "legacy": {
            "id_str": id.to_string(),
            "full_text": text,
            "created_at": created_at
        }
    })
}

async fn spawn_container_mock_server() -> String {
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
                    ("GET", _) if p.ends_with("/HomeLatestTimeline") => {
                        let entries = vec![
                            serde_json::json!({
                                "entryId": "tweet-703",
                                "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_tweet_json(703, "home_alice", "Merged Home Post 703", "Sat Nov 28 08:03:00 +0000 2026")}}}
                            }),
                            serde_json::json!({
                                "entryId": "tweet-702",
                                "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_tweet_json(702, "shared_focal", "Duplicate Shared Post 702", "Sat Nov 28 08:02:00 +0000 2026")}}}
                            }),
                        ];
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/TweetDetail") => {
                        let entries = vec![
                            serde_json::json!({
                                "entryId": "tweet-701",
                                "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_tweet_json(701, "anc_bob", "Merged Ancestor Post 701", "Sat Nov 28 08:01:00 +0000 2026")}}}
                            }),
                            serde_json::json!({
                                "entryId": "tweet-702",
                                "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_tweet_json(702, "shared_focal", "Duplicate Shared Post 702", "Sat Nov 28 08:02:00 +0000 2026")}}}
                            }),
                            serde_json::json!({
                                "entryId": "tweet-704",
                                "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_tweet_json(704, "reply_carol", "Newest Merged Reply 704", "Sat Nov 28 08:04:00 +0000 2026")}}}
                            }),
                        ];
                        let j = serde_json::json!({
                            "data": { "threaded_conversation_with_injections_v2": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } }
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
async fn homogeneous_x_container_renders_deduplicated_chronological_merged_stream_and_mixed_container_interleaves_unified_feed_across_iced_and_egui() {
    let origin = spawn_container_mock_server().await;

    // =========================================================================
    // 1. Iced BrowserShell: Homogeneous X Container -> PluginMerged, then Mixed -> UnifiedFeed
    // =========================================================================
    let iced_sandbox = TestSandbox::new("iced_x_containers");
    let iced_profile =
        bough_iced::ShellProfile::sandboxed("bough", "Bough", false, iced_sandbox.path());
    let x_iced = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let iced_router = bough_iced::ViewRouter::new()
        .with_plugin(x_iced)
        .with_plugin(bough_iced::RegisteredPluginBundle::from_core_only(DummyNotePlugin));
    let (mut iced_shell, _) = bough_iced::BrowserShell::new(iced_profile, iced_router);
    iced_shell.enable_headless_task_capture();
    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_cnt; ct0=csrf_cnt; twid=u%3D4242",
            false,
        );
    }

    // Create a Container folder tab
    let _ = iced_shell.update(bough_iced::ShellMessage::ShellCmd(
        bough_core::ShellCommand::NewContainer,
    ));
    let _ = iced_shell.update(bough_iced::ShellMessage::ShellCmd(
        bough_core::ShellCommand::CloseOverlay,
    ));
    let container_id = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");

    // Child 1: HomeTimeline (703, 702)
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    iced_shell.settle_plugin_tasks_async().await;

    // Return to container_id and add Child 2: ConversationThread (701, 702 duplicate, 704)
    let _ = iced_shell.update(bough_iced::ShellMessage::ShellCmd(
        bough_core::ShellCommand::SwitchParentTab,
    ));
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/shared_focal/status/702".to_string(),
        ),
    ));
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    iced_shell.settle_plugin_tasks_async().await;

    // Switch back to Container -> homogeneous X descendants must auto-resolve to PluginMerged!
    let _ = iced_shell.update(bough_iced::ShellMessage::ShellCmd(
        bough_core::ShellCommand::SwitchParentTab,
    ));
    iced_shell.settle_plugin_tasks_async().await;
    assert_eq!(
        iced_shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );

    {
        let frame = iced_shell.shell_core().frame();
        let win = frame.windows.first().expect("window");
        match &win.active_surface {
            ActiveSurface::Container {
                resolved_mode,
                custom_plugin_id,
                ..
            } => {
                assert_eq!(*resolved_mode, ContainerViewMode::PluginMerged);
                assert_eq!(*custom_plugin_id, Some(X_PLUGIN_ID));
            }
            other => panic!("Expected ActiveSurface::Container, got {other:?}"),
        }
    }

    // Verify deduplicated chronological XStream on container_id: [704, 703, 702, 701] (702 appears ONCE!)
    {
        let core = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID).expect("x");
        let ctab = iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(container_id))
            .expect("container XTabState");
        let items = core.projected_items_for_tab(ctab);
        let ids: Vec<u64> = items
            .iter()
            .filter_map(|it| match it {
                XStreamItem::Post { post, .. } => Some(post.status_id),
                _ => None,
            })
            .collect();
        assert_eq!(
            ids,
            vec![704, 703, 702, 701],
            "PluginMerged container must deduplicate #702 and order posts chronologically"
        );
    }

    // Verify Vim 'j' navigation works inside PluginMerged container!
    let _ = iced_shell.update(bough_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(container_id))
            .map(|s| s.stream.focused_idx),
        Some(1)
    );

    // Headless render of PluginMerged container in Iced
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

    // Now add a child tab from DummyNotePlugin ("note:research") under container_id -> Mixed container auto-resolves to UnifiedFeed!
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlInputChanged("note:research".to_string()),
    ));
    let _ = iced_shell.update(bough_iced::ShellMessage::Sidebar(
        bough_iced::SidebarMessage::UrlSubmitted,
    ));
    let _ = iced_shell.update(bough_iced::ShellMessage::ShellCmd(
        bough_core::ShellCommand::SwitchParentTab,
    ));

    {
        let frame = iced_shell.shell_core().frame();
        let win = frame.windows.first().expect("window");
        match &win.active_surface {
            ActiveSurface::Container {
                resolved_mode,
                feed_items,
                ..
            } => {
                assert_eq!(*resolved_mode, ContainerViewMode::UnifiedFeed);
                // Chronological newest-first interleaving:
                // 704 (08:04), 703 (08:03), note:research (08:02:30), 702 (08:02), 702 (from 2nd tab or deduped per source_tab), 701 (08:01)
                let pos_703 = feed_items.iter().position(|f| f.id == "x:703").expect("703");
                let pos_note = feed_items
                    .iter()
                    .position(|f| f.id == "note:research")
                    .expect("note");
                let pos_702 = feed_items.iter().position(|f| f.id == "x:702").expect("702");
                assert!(
                    pos_703 < pos_note && pos_note < pos_702,
                    "UnifiedFeed must interleave X FeedItems chronologically alongside other plugins: {feed_items:#?}"
                );
            }
            other => panic!("Expected UnifiedFeed Container, got {other:?}"),
        }
    }
    {
        let mut elem = iced_shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 840.0)),
        );
        assert!(tree.size.width > 0.0);
    }

    // =========================================================================
    // 2. egui BrowserShell: Homogeneous X Container -> PluginMerged & Mixed -> UnifiedFeed
    // =========================================================================
    let egui_sandbox = TestSandbox::new("egui_x_containers");
    let egui_profile =
        bough_egui::ShellProfile::sandboxed("bough", "Bough", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let egui_router = bough_egui::ViewRouter::new()
        .with_plugin(x_egui)
        .with_plugin(bough_egui::RegisteredPluginBundle::from_core_only(DummyNotePlugin));
    let mut egui_shell = bough_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_cnt; ct0=csrf_cnt; twid=u%3D4242",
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
    egui_shell.execute_shell_command(Some(wid), bough_core::ShellCommand::NewContainer);
    egui_shell.execute_shell_command(Some(wid), bough_core::ShellCommand::CloseOverlay);
    let egui_cid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_cid");

    egui_shell.submit_url("https://x.com/home");
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    egui_shell.execute_shell_command(Some(wid), bough_core::ShellCommand::SwitchParentTab);
    egui_shell.submit_url("https://x.com/shared_focal/status/702");
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    egui_shell.execute_shell_command(Some(wid), bough_core::ShellCommand::SwitchParentTab);
    assert_eq!(
        egui_shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(egui_cid)
    );

    let merged_out = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut texts = Vec::new();
    for c in &merged_out.shapes {
        collect_egui_texts(&c.shape, &mut texts);
    }
    let joined = texts.join("\n");
    assert!(
        joined.contains("Newest Merged Reply 704")
            && joined.contains("Merged Home Post 703")
            && joined.contains("Duplicate Shared Post 702")
            && joined.contains("Merged Ancestor Post 701"),
        "egui PluginMerged container must render all merged XCards, got:\n{joined}"
    );
    let dup_count = texts
        .iter()
        .filter(|t| t.trim() == "Duplicate Shared Post 702")
        .count();
    assert_eq!(
        dup_count, 1,
        "egui PluginMerged container must deduplicate overlapping XPost #702 across child tabs"
    );

    // Add DummyNotePlugin child -> egui UnifiedFeed
    egui_shell.submit_url("note:research");
    egui_shell.execute_shell_command(Some(wid), bough_core::ShellCommand::SwitchParentTab);
    let uf_out = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut uf_texts = Vec::new();
    for c in &uf_out.shapes {
        collect_egui_texts(&c.shape, &mut uf_texts);
    }
    let uf_joined = uf_texts.join("\n");
    assert!(
        uf_joined.contains("Interleaved cross-plugin note entry")
            && uf_joined.contains("Newest Merged Reply 704"),
        "egui UnifiedFeed must interleave XPlugin and NotesPlugin FeedItems, got:\n{uf_joined}"
    );
}
