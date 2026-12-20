#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::Arc;

use base64::Engine as _;
use scry_core::{
    ContainerViewMode, DomainKeyCode, FeedItem, KeyPressInput, NavAction, TestSandbox,
};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::{XPlugin, XStreamItem, X_PLUGIN_ID};
use scry_runtime::{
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
        tab_id: scry_core::TabId,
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
            ..Default::default()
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
        scry_iced::ShellProfile::sandboxed("scry", "scry", false, iced_sandbox.path());
    let x_iced = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let iced_router = scry_iced::ViewRouter::new()
        .with_plugin(x_iced)
        .with_plugin(scry_iced::RegisteredPluginBundle::from_core_only(DummyNotePlugin));
    let (mut iced_shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
    iced_shell.enable_headless_task_capture();
    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store.import_from_raw_str(
            "auth_token=tok_cnt; ct0=csrf_cnt; twid=u%3D4242",
            false,
        );
    }

    // Create a Container folder tab
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::NewContainer,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::CloseOverlay,
    ));
    let container_id = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");

    // Child 1: HomeTimeline (703, 702)
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    iced_shell.settle_plugin_tasks_async().await;

    // Return to container_id and add Child 2: ConversationThread (701, 702 duplicate, 704)
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::SwitchParentTab,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/shared_focal/status/702".to_string(),
        ),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    iced_shell.settle_plugin_tasks_async().await;

    // Switch back to Container -> homogeneous X descendants must auto-resolve to PluginMerged!
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::SwitchParentTab,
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
            .expect("container XTabSession");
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
    let _ = iced_shell.update(scry_iced::ShellMessage::KeyPressed {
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
        Some("vello-cpu"),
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
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("note:research".to_string()),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::SwitchParentTab,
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
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    let egui_router = scry_egui::ViewRouter::new()
        .with_plugin(x_egui)
        .with_plugin(scry_egui::RegisteredPluginBundle::from_core_only(DummyNotePlugin));
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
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
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::NewContainer);
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::CloseOverlay);
    let egui_cid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_cid");

    egui_shell.submit_url("https://x.com/home");
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::SwitchParentTab);
    egui_shell.submit_url("https://x.com/shared_focal/status/702");
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::SwitchParentTab);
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
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::SwitchParentTab);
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

fn encode_test_jpeg_fixture(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([((x * 5) & 0xFF) as u8, ((y * 7) & 0xFF) as u8, 140])
    });
    let mut buf = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Jpeg)
        .expect("encode jpeg");
    buf
}

fn count_iced_tree_nodes(tree: &Tree) -> usize {
    1 + tree.children.iter().map(count_iced_tree_nodes).sum::<usize>()
}

fn collect_egui_textured_rects(shape: &egui::epaint::Shape, out: &mut Vec<egui::Rect>) {
    match shape {
        egui::epaint::Shape::Rect(rs) => {
            if rs.fill_texture_id() != egui::TextureId::default() {
                out.push(rs.rect);
            }
        }
        egui::epaint::Shape::Mesh(mesh) => {
            if mesh.texture_id != egui::TextureId::default() {
                out.push(mesh.calc_bounds());
            }
        }
        egui::epaint::Shape::Vec(v) => {
            for s in v {
                collect_egui_textured_rects(s, out);
            }
        }
        _ => {}
    }
}

async fn spawn_scaled_container_server(posts_per_child: usize, jpeg_bytes: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let origin_str = format!("http://{addr}");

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
    let jpeg = Arc::new(jpeg_bytes);

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            let jpeg = Arc::clone(&jpeg);
            let origin = origin_str.clone();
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

                let make_media_tweet = |id: u64, handle: &str, text: &str, sec_offset: i64, media_count: usize| {
                    let secs = sec_offset.rem_euclid(60);
                    let mins = (sec_offset / 60).rem_euclid(60);
                    let hours = (sec_offset / 3600).rem_euclid(24);
                    let created_at = format!("Sat Nov 28 {hours:02}:{mins:02}:{secs:02} +0000 2026");
                    let mut t = make_tweet_json(id, handle, text, &created_at);
                    if media_count > 0 {
                        let media_arr: Vec<serde_json::Value> = (0..media_count)
                            .map(|mi| {
                                serde_json::json!({
                                    "id_str": format!("m_{id}_{mi}"),
                                    "media_key": format!("3_{id}_{mi}"),
                                    "type": "photo",
                                    "media_url_https": format!("{origin}/media/m_{id}_{mi}.jpg"),
                                    "original_info": { "width": 1200, "height": 675 },
                                    "sizes": {
                                        "small": { "w": 680, "h": 383, "resize": "fit" },
                                        "large": { "w": 1200, "h": 675, "resize": "fit" }
                                    }
                                })
                            })
                            .collect();
                        t["legacy"]["entities"] = serde_json::json!({ "media": media_arr });
                        t["legacy"]["extended_entities"] = serde_json::json!({ "media": media_arr });
                    }
                    t
                };

                let (status, ct, body): (u16, &str, Vec<u8>) = match (method, p) {
                    ("GET", "/" | "/i/embed") => (200, "text/html", html.as_bytes().to_vec()),
                    ("GET", "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js") => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    ("GET", _) if p.starts_with("/media/") => (200, "image/jpeg", (*jpeg).clone()),
                    ("GET", _) if p.ends_with("/HomeLatestTimeline") || p.ends_with("/HomeTimeline") => {
                        let entries: Vec<serde_json::Value> = (0..posts_per_child)
                            .map(|i| {
                                let id = 10_000 + i as u64;
                                let m_cnt = if i == 0 { 2 } else if i % 5 == 0 { 1 } else { 0 };
                                serde_json::json!({
                                    "entryId": format!("tweet-{id}"),
                                    "content": {
                                        "entryType": "TimelineTimelineItem",
                                        "itemContent": {
                                            "itemType": "TimelineTweet",
                                            "tweet_results": {
                                                "result": make_media_tweet(
                                                    id,
                                                    "home_user",
                                                    &format!("MergedPerfMarker #{id} post content"),
                                                    i as i64,
                                                    m_cnt,
                                                )
                                            }
                                        }
                                    }
                                })
                            })
                            .collect();
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/TweetDetail") => {
                        let entries: Vec<serde_json::Value> = (0..posts_per_child)
                            .map(|i| {
                                let id = 20_000 + i as u64;
                                serde_json::json!({
                                    "entryId": format!("tweet-{id}"),
                                    "content": {
                                        "entryType": "TimelineTimelineItem",
                                        "itemContent": {
                                            "itemType": "TimelineTweet",
                                            "tweet_results": {
                                                "result": make_media_tweet(
                                                    id,
                                                    "thread_user",
                                                    &format!("MergedPerfMarker #{id} thread reply"),
                                                    1000 + i as i64,
                                                    usize::from(i == 0),
                                                )
                                            }
                                        }
                                    }
                                })
                            })
                            .collect();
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
async fn x_merged_stream_virtualizes_and_scrolls_without_quadratic_stall_across_iced_and_egui() {
    let jpeg = encode_test_jpeg_fixture(320, 180);
    let origin = spawn_scaled_container_server(250, jpeg).await;

    // 1. Iced: 500-post X PluginMerged container wheel-scroll must stay virtualized & O(1) per notch
    let iced_sandbox = TestSandbox::new("iced_x_merged_500_perf");
    let iced_profile =
        scry_iced::ShellProfile::sandboxed("scry", "scry", false, iced_sandbox.path());
    let mut x_iced = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    x_iced.settings.enforce_rate_limits = false;
    let iced_router = scry_iced::ViewRouter::new().with_plugin(x_iced);
    let (mut iced_shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
    iced_shell.enable_headless_task_capture();
    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_p; ct0=csrf_p; twid=u%3D77", false);
    }

    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::NewContainer,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::CloseOverlay,
    ));
    let cid = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("cid");

    for url in ["https://x.com/home", "https://x.com/u/status/20000"] {
        while iced_shell.focused_tree().and_then(|t| t.active_tab_id) != Some(cid) {
            let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
                scry_core::ShellCommand::SwitchParentTab,
            ));
        }
        let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged(url.to_string()),
        ));
        let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        iced_shell.settle_plugin_tasks_async().await;
    }
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::TabSelected(cid),
    ));
    iced_shell.settle_plugin_tasks_async().await;

    let renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
        .await
        .expect("headless renderer");
    let win_size = iced::Size::new(1280.0, 860.0);
    let limits = layout::Limits::new(iced::Size::ZERO, win_size);
    let viewport = iced::Rectangle::with_size(win_size);
    let headless_win = iced::window::Headless;
    let cursor_pt = iced::Point::new(640.0, 430.0);

    let mut tree = Tree::empty();
    {
        let mut elem = iced_shell.view();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
    }

    let t0 = std::time::Instant::now();
    for _ in 0..8 {
        let mut elem = iced_shell.view();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;
        let mut bus = iced::advanced::shell::Bus::new();
        {
            let mut sh = iced::advanced::Shell::new(
                &headless_win,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            let wheel_ev = iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Pixels {
                    x: 0.0,
                    y: -600.0,
                },
            });
            elem.update(
                &mut tree,
                &wheel_ev,
                iced::advanced::Layout::new(sz),
                iced::mouse::Cursor::Available(cursor_pt),
                &renderer,
                &mut sh,
                &viewport,
            );
        }
        let msgs: Vec<scry_iced::ShellMessage> = bus.into_iter().collect();
        drop(elem);
        for m in msgs {
            let _ = iced_shell.update(m);
        }
    }
    let avg_frame_ms = (t0.elapsed().as_secs_f64() * 1000.0) / 8.0;
    let tree_nodes = count_iced_tree_nodes(&tree);
    assert!(
        tree_nodes < 4_500,
        "Iced 500-post X PluginMerged stream must remain virtualized (got {tree_nodes} widget nodes)"
    );
    let frame_budget_ms = if std::env::var_os("CI").is_some() {
        240.0
    } else {
        60.0
    };
    assert!(
        avg_frame_ms < frame_budget_ms,
        "Iced 500-post X PluginMerged wheel-scroll frame must stay fast (<{frame_budget_ms:.0}ms, got {avg_frame_ms:.2}ms)"
    );

    // 2. egui: 500-post X PluginMerged container middle-click auto-scroll stays virtualized & fast
    let egui_sandbox = TestSandbox::new("egui_x_merged_500_perf");
    let egui_profile =
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let mut x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    x_egui.settings.enforce_rate_limits = false;
    let egui_router = scry_egui::ViewRouter::new().with_plugin(x_egui);
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_p; ct0=csrf_p; twid=u%3D77", false);
    }
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let wid = egui_shell.workspace().focused_id().expect("wid");
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::NewContainer);
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::CloseOverlay);
    let egui_cid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui_cid");

    for url in ["https://x.com/home", "https://x.com/u/status/20000"] {
        while egui_shell.focused_tree().and_then(|t| t.active_tab_id) != Some(egui_cid) {
            egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::SwitchParentTab);
        }
        egui_shell.submit_url(url);
        for _ in 0..15 {
            tokio::time::sleep(std::time::Duration::from_millis(8)).await;
            egui_shell.run_headless_frame(&ctx, raw_frame());
        }
    }
    while egui_shell.focused_tree().and_then(|t| t.active_tab_id) != Some(egui_cid) {
        egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::SwitchParentTab);
    }
    for _ in 0..4 {
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }

    let origin_pt = egui::pos2(500.0, 180.0);
    let cursor_pt_egui = egui::pos2(500.0, 850.0);
    let mut sim_time = 1.0_f64;
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(sim_time),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(origin_pt),
                egui::Event::PointerButton {
                    pos: origin_pt,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: origin_pt,
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    sim_time += 0.016;
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(sim_time),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerMoved(cursor_pt_egui)],
            ..Default::default()
        },
    );

    let mut max_mounted = 0usize;
    let t0_egui = std::time::Instant::now();
    for _ in 0..20 {
        sim_time += 0.038;
        let out = egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                predicted_dt: 0.038,
                ..Default::default()
            },
        );
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_egui_texts(&c.shape, &mut texts);
        }
        let mounted = texts
            .iter()
            .filter(|t| t.contains("MergedPerfMarker #"))
            .count();
        max_mounted = max_mounted.max(mounted);
    }
    let egui_avg_ms = (t0_egui.elapsed().as_secs_f64() * 1000.0) / 20.0;
    assert!(
        max_mounted > 0 && max_mounted <= 45,
        "egui 500-post X PluginMerged stream must stay virtualized (mounted={max_mounted})"
    );
    assert!(
        egui_avg_ms < frame_budget_ms,
        "egui 500-post X PluginMerged auto-scroll frame must stay fast (<{frame_budget_ms:.0}ms, got {egui_avg_ms:.2}ms)"
    );
}

struct ThumbNotePlugin {
    thumb_path: std::path::PathBuf,
}

impl PluginCore for ThumbNotePlugin {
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
        tab_id: scry_core::TabId,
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
            title: Some(format!("Brief {}", route.0)),
            body_summary: "Short note.".to_string(),
            timestamp_unix: 1_795_900_000,
            timestamp_display: "2026-11-28 21:00 UTC".to_string(),
            thumbnail_path: Some(scry_core::MediaKey::Disk(self.thumb_path.clone())),
            is_unread: false,
            is_highlighted: false,
            target_url: format!("note:{}", route.0),
            ..Default::default()
        }]
    }
}

#[tokio::test]
async fn unified_feed_honors_card_width_modes_and_merged_stream_thumbnail_sizing_across_iced_and_egui() {
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::operation::Outcome;
    use scry_core::CardWidthMode;

    let jpeg = encode_test_jpeg_fixture(320, 180);
    let origin = spawn_scaled_container_server(2, jpeg.clone()).await;

    let sandbox = TestSandbox::new("uf_width_modes_and_thumbs");
    let note_thumb = sandbox.path().join("note_thumb.jpg");
    std::fs::write(&note_thumb, &jpeg).expect("write note thumb");

    // 1. Iced UnifiedFeed: verify Tight < Fixed < Expand card widths AND >= 125px thumbnail box
    let iced_profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut x_iced = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    x_iced.settings.enforce_rate_limits = false;
    x_iced.settings.card_width_mode = CardWidthMode::Tight;
    let iced_router = scry_iced::ViewRouter::new()
        .with_plugin(x_iced)
        .with_plugin(scry_iced::RegisteredPluginBundle::from_core_only(
            ThumbNotePlugin {
                thumb_path: note_thumb.clone(),
            },
        ));
    let (mut iced_shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
    iced_shell.enable_headless_task_capture();
    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_u; ct0=csrf_u; twid=u%3D66", false);
    }

    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::NewContainer,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::CloseOverlay,
    ));
    let cid = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("cid");

    for url in ["https://x.com/home", "note:brief"] {
        while iced_shell.focused_tree().and_then(|t| t.active_tab_id) != Some(cid) {
            let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
                scry_core::ShellCommand::SwitchParentTab,
            ));
        }
        let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged(url.to_string()),
        ));
        let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        iced_shell.settle_plugin_tasks_async().await;
    }
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::TabSelected(cid),
    ));
    iced_shell.settle_plugin_tasks_async().await;

    let renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
        .await
        .expect("headless renderer");
    let win_size = iced::Size::new(1440.0, 900.0);
    let limits = layout::Limits::new(iced::Size::ZERO, win_size);
    let viewport = iced::Rectangle::with_size(win_size);

    let measure_iced_uf_card0 = |shell: &scry_iced::BrowserShell| -> (f32, Option<iced::Rectangle>) {
        let mut elem = shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;

        let mut op_card = scry_iced::find_bounds(scry_iced::unified_feed_card_id(cid, 0));
        elem.operate(
            &mut tree,
            iced::advanced::Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_card),
        );
        let card_w = match op_card.finish() {
            Outcome::Some(Some(pl)) => pl.card_screen_bounds.width,
            _ => panic!("expected UnifiedFeed card 0 bounds"),
        };

        let feed_key = match &shell.shell_core().frame().windows[0].active_surface {
            ActiveSurface::Container { feed_items, .. } => feed_items[0].stable_u64_key(),
            _ => unreachable!(),
        };
        let mut op_media = scry_iced::find_bounds(scry_iced::stream_media_id(feed_key));
        elem.operate(
            &mut tree,
            iced::advanced::Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_media),
        );
        let media_b = match op_media.finish() {
            Outcome::Some(Some(pl)) => Some(pl.card_screen_bounds),
            _ => None,
        };
        (card_w, media_b)
    };

    let (tight_w, media_b) = measure_iced_uf_card0(&iced_shell);
    let media_rect = media_b.expect("UnifiedFeed card 0 media bounds");
    assert!(
        media_rect.width >= 125.0,
        "Iced UnifiedFeed thumbnail must match merged-stream sizing (>= 125px), got {:?}",
        media_rect
    );

    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.settings.card_width_mode = CardWidthMode::Fixed;
        core.settings.max_card_width = 760;
    }
    let (fixed_w, _) = measure_iced_uf_card0(&iced_shell);

    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.settings.card_width_mode = CardWidthMode::Expand;
    }
    let (expand_w, _) = measure_iced_uf_card0(&iced_shell);

    assert!(
        tight_w < fixed_w - 40.0 && fixed_w < expand_w - 150.0,
        "Iced UnifiedFeed must follow Tight ({tight_w:.1}px) < Fixed ({fixed_w:.1}px) < Expand ({expand_w:.1}px)"
    );

    // Explicit ShellSettings override (`unified_feed_card_width_mode = Some(Tight)`) overrides plugin Expand
    iced_shell
        .shell_core_mut()
        .settings_mut()
        .set_unified_feed_card_width_mode(Some(CardWidthMode::Tight));
    let (override_tight_w, _) = measure_iced_uf_card0(&iced_shell);
    assert!(
        (override_tight_w - tight_w).abs() < 4.0,
        "Explicit ShellSettings Tight override ({override_tight_w:.1}px) must match Tight width ({tight_w:.1}px)"
    );

    // Media-Only (`i` / toolbar toggle) filter excludes media-free items while keeping media cards
    let total_before = match &iced_shell.shell_core().frame().windows[0].active_surface {
        ActiveSurface::Container { feed_items, .. } => feed_items.len(),
        _ => unreachable!(),
    };
    let _ = iced_shell.update(scry_iced::ShellMessage::DefaultView(
        scry_iced::DefaultViewMessage::ToggleFeedMediaOnly,
    ));
    let total_media_only = match &iced_shell.shell_core().frame().windows[0].active_surface {
        ActiveSurface::Container { feed_items, .. } => {
            assert!(feed_items.iter().all(scry_core::FeedItem::has_media));
            feed_items.len()
        }
        _ => unreachable!(),
    };
    assert!(
        total_media_only > 0 && total_media_only < total_before,
        "Media-Only filter must retain media items ({total_media_only}) and exclude text-only items (from {total_before})"
    );

    // 2. egui UnifiedFeed: verify Tight < Fixed < Expand card widths AND >= 125px thumbnail box
    let egui_sandbox = TestSandbox::new("egui_uf_width_modes_and_thumbs");
    let egui_profile =
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let mut x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    x_egui.settings.enforce_rate_limits = false;
    x_egui.settings.card_width_mode = CardWidthMode::Tight;
    let egui_router = scry_egui::ViewRouter::new()
        .with_plugin(x_egui)
        .with_plugin(scry_egui::RegisteredPluginBundle::from_core_only(
            ThumbNotePlugin {
                thumb_path: note_thumb,
            },
        ));
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_u; ct0=csrf_u; twid=u%3D66", false);
    }
    let ctx = egui::Context::default();
    scry_egui::install_scry_image_loaders(&ctx, Default::default());
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let wid = egui_shell.workspace().focused_id().unwrap();
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::NewContainer);
    egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::CloseOverlay);
    let egui_cid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .unwrap();

    for url in ["https://x.com/home", "note:brief"] {
        while egui_shell.focused_tree().and_then(|t| t.active_tab_id) != Some(egui_cid) {
            egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::SwitchParentTab);
        }
        egui_shell.submit_url(url);
        for _ in 0..15 {
            tokio::time::sleep(std::time::Duration::from_millis(8)).await;
            egui_shell.run_headless_frame(&ctx, raw_frame());
        }
    }
    while egui_shell.focused_tree().and_then(|t| t.active_tab_id) != Some(egui_cid) {
        egui_shell.execute_shell_command(Some(wid), scry_core::ShellCommand::SwitchParentTab);
    }

    let mut uf_out = egui_shell.run_headless_frame(&ctx, raw_frame());
    for _ in 0..6 {
        tokio::time::sleep(std::time::Duration::from_millis(8)).await;
        uf_out = egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    let egui_tight_w = scry_egui::card_rect_by_id(
        &ctx,
        scry_egui::default_views::unified_feed_card_id(egui_cid, 0),
    )
    .expect("egui card 0 rect")
    .width();

    let mut textured_rects = Vec::new();
    for c in &uf_out.shapes {
        collect_egui_textured_rects(&c.shape, &mut textured_rects);
    }
    assert!(
        textured_rects.iter().any(|r| r.width() >= 125.0),
        "egui UnifiedFeed thumbnail & media grid must match merged-stream sizing (>= 125px), got {:?}",
        textured_rects
    );

    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.settings.card_width_mode = CardWidthMode::Fixed;
        core.settings.max_card_width = 760;
    }
    for _ in 0..2 {
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    let egui_fixed_w = scry_egui::card_rect_by_id(
        &ctx,
        scry_egui::default_views::unified_feed_card_id(egui_cid, 0),
    )
    .expect("egui fixed card 0 rect")
    .width();

    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.settings.card_width_mode = CardWidthMode::Expand;
    }
    for _ in 0..2 {
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    let egui_expand_w = scry_egui::card_rect_by_id(
        &ctx,
        scry_egui::default_views::unified_feed_card_id(egui_cid, 0),
    )
    .expect("egui expand card 0 rect")
    .width();

    assert!(
        egui_tight_w < egui_fixed_w - 40.0 && egui_fixed_w < egui_expand_w - 150.0,
        "egui UnifiedFeed must follow Tight ({egui_tight_w:.1}px) < Fixed ({egui_fixed_w:.1}px) < Expand ({egui_expand_w:.1}px)"
    );
}

#[tokio::test]
async fn plugin_merged_container_automatically_syncs_child_timeline_media_sensitive_reveal_and_route_mutations_across_iced_and_egui() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let origin = format!("http://{addr}");

    let mut png_bytes = Vec::new();
    {
        let img = image::RgbaImage::from_pixel(24, 24, image::Rgba([40, 180, 220, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .expect("encode png");
    }
    let png_arc = Arc::new(png_bytes);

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
    let origin_for_srv = origin.clone();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            let png = Arc::clone(&png_arc);
            let srv_origin = origin_for_srv.clone();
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
                    ("GET", "/media/sens_9101" | "/media/sens_9101.png") => {
                        (200, "image/png", (*png).clone())
                    }
                    ("GET", _) if p.ends_with("/HomeLatestTimeline") => {
                        let mut tweet = make_tweet_json(
                            9101,
                            "sens_author",
                            "Sensitive media child post 9101",
                            "Sat Nov 28 08:05:00 +0000 2026",
                        );
                        tweet["legacy"]["possibly_sensitive"] = serde_json::json!(true);
                        tweet["legacy"]["extended_entities"] = serde_json::json!({
                            "media": [{
                                "id_str": "m_9101",
                                "type": "photo",
                                "media_url_https": format!("{srv_origin}/media/sens_9101.png"),
                                "original_info": { "width": 240, "height": 240 }
                            }]
                        });
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": [{
                                "entryId": "tweet-9101",
                                "content": { "entryType": "TimelineTimelineItem", "itemContent": { "itemType": "TimelineTweet", "tweet_results": { "result": tweet } } }
                            }] }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/HomeTimeline") => {
                        let entries = vec![serde_json::json!({
                            "entryId": "tweet-9102",
                            "content": {"entryType": "TimelineTimelineItem", "itemContent": {"itemType": "TimelineTweet", "tweet_results": {"result": make_tweet_json(9102, "route_mut", "Route mutated post 9102", "Sat Nov 28 08:06:00 +0000 2026")}}}
                        })];
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ => (200, "application/json", br#"{"data":{}}"#.to_vec()),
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

    // 1. Iced BrowserShell
    let iced_sandbox = TestSandbox::new("iced_auto_merged_sync");
    let iced_profile =
        scry_iced::ShellProfile::sandboxed("scry", "scry", false, iced_sandbox.path());
    let mut x_iced = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    x_iced.settings.enforce_rate_limits = false;
    let iced_router = scry_iced::ViewRouter::new().with_plugin(x_iced);
    let (mut iced_shell, _) = scry_iced::BrowserShell::new(iced_profile, iced_router);
    iced_shell.enable_headless_task_capture();
    if let Some(core) = iced_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_s; ct0=csrf_s; twid=u%3D91", false);
    }

    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::NewContainer,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::CloseOverlay,
    ));
    let cid = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");

    // Open child 1 (/home) and child 2 (/explore) WITHOUT settling first, then switch immediately to `cid`!
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let child_home = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("child_home");

    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::SwitchParentTab,
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/explore".to_string()),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let child_second = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("child_second");

    // Activate container BEFORE async loads complete!
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(
        scry_core::ShellCommand::SwitchParentTab,
    ));
    assert_eq!(
        iced_shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(cid)
    );
    iced_shell.settle_plugin_tasks_async().await;

    // Container must automatically sync child_home's loaded post 9101 AND its downloaded thumbnail!
    {
        let tabs = iced_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        let ctab = tabs.get(cid).expect("container tab");
        assert!(
            ctab.find_post(9101).is_some(),
            "PluginMerged container must automatically sync child timeline load"
        );
        assert!(
            ctab.media_thumbs.contains_key("m_9101"),
            "PluginMerged container must automatically sync child media thumbnail completion"
        );
        assert!(
            !ctab
                .stream
                .is_sensitive_revealed(9101, Some(&scry_plugin_x::XSubKey::MediaTile(0))),
            "Sensitive media starts blurred in PluginMerged container"
        );
    }

    // Reveal sensitive blur on child_home -> container must automatically reflect the reveal!
    let _ = iced_shell.update(scry_iced::ShellMessage::Plugin(
        scry_runtime::RouterMessage::new(
            X_PLUGIN_ID,
            scry_plugin_x::XMessage::RevealSensitiveTile {
                tab_id: child_home,
                status_id: 9101,
                tile_idx: 0,
            },
        ),
    ));
    {
        let tabs = iced_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        let ctab = tabs.get(cid).expect("container tab");
        assert!(
            ctab.stream
                .is_sensitive_revealed(9101, Some(&scry_plugin_x::XSubKey::MediaTile(0))),
            "PluginMerged container must automatically sync child sensitive-blur reveal"
        );
    }

    // Switch to child_home (keeping cid in background) and mutate its route in-place -> background container must sync!
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::TabSelected(child_second),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Plugin(
        scry_runtime::RouterMessage::new(
            X_PLUGIN_ID,
            scry_plugin_x::XMessage::SwitchHomeMode {
                tab_id: child_home,
                mode: scry_plugin_x::HomeTimelineMode::ForYou,
            },
        ),
    ));
    iced_shell.settle_plugin_tasks_async().await;
    {
        let tabs = iced_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        let ctab = tabs.get(cid).expect("container tab");
        assert!(
            ctab.find_post(9102).is_some(),
            "Background PluginMerged container must automatically sync child route mutation and loaded posts"
        );
    }

    // 2. egui BrowserShell: verify identical automatic child media + sensitive reveal sync
    let egui_sandbox = TestSandbox::new("egui_auto_merged_sync");
    let egui_profile =
        scry_egui::ShellProfile::sandboxed("scry", "scry", false, egui_sandbox.path())
            .with_toolkit_id("egui");
    let mut x_egui = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&origin));
    x_egui.settings.enforce_rate_limits = false;
    let egui_router = scry_egui::ViewRouter::new().with_plugin(x_egui);
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);
    if let Some(core) = egui_shell.plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("auth_token=tok_e; ct0=csrf_e; twid=u%3D92", false);
    }
    let ctx = egui::Context::default();
    scry_egui::install_scry_image_loaders(&ctx, Default::default());
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let ewid = egui_shell.workspace().focused_id().expect("ewid");
    egui_shell.execute_shell_command(Some(ewid), scry_core::ShellCommand::NewContainer);
    egui_shell.execute_shell_command(Some(ewid), scry_core::ShellCommand::CloseOverlay);
    let ecid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("ecid");
    egui_shell.submit_url("https://x.com/home");
    let echild = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("echild");
    egui_shell.execute_shell_command(Some(ewid), scry_core::ShellCommand::SwitchParentTab);
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        egui_shell.run_headless_frame(&ctx, raw_frame());
    }
    {
        let tabs = egui_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        let ctab = tabs.get(ecid).expect("ecid tab");
        assert!(ctab.media_thumbs.contains_key("m_9101"));
        assert!(
            !ctab
                .stream
                .is_sensitive_revealed(9101, Some(&scry_plugin_x::XSubKey::MediaTile(0)))
        );
    }
    let _ = egui_shell.dispatch_shell(scry_runtime::ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            X_PLUGIN_ID,
            scry_plugin_x::XMessage::RevealSensitiveTile {
                tab_id: echild,
                status_id: 9101,
                tile_idx: 0,
            },
        ),
    ));
    {
        let tabs = egui_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
        let ctab = tabs.get(ecid).expect("ecid tab");
        assert!(
            ctab.stream
                .is_sensitive_revealed(9101, Some(&scry_plugin_x::XSubKey::MediaTile(0))),
            "egui BrowserShell PluginMerged container must automatically sync child sensitive reveal"
        );
    }
}
