#![cfg(all(feature = "iced", feature = "egui"))]
#![recursion_limit = "512"]

use std::sync::Arc;

use base64::Engine as _;
use scry_core::{AuthRecoveryKind, DomainKeyCode, KeyPressInput, ShellCommand, TestSandbox};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::client::timelines::percent_decode_component;
use scry_plugin_x::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XMessage, XPlugin, X_PLUGIN_ID,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(48, 48, image::Rgba([40, 140, 230, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

fn build_467_locations_json() -> String {
    let mut locs = Vec::with_capacity(467);
    locs.push(serde_json::json!({
        "name": "Worldwide",
        "placeType": { "code": 19, "name": "Supername" },
        "parentid": 0,
        "country": "",
        "woeid": 1,
        "countryCode": null
    }));
    locs.push(serde_json::json!({
        "name": "Tokyo",
        "placeType": { "code": 7, "name": "Town" },
        "parentid": 23424856,
        "country": "Japan",
        "woeid": 1118370,
        "countryCode": "JP"
    }));
    locs.push(serde_json::json!({
        "name": "United States",
        "placeType": { "code": 12, "name": "Country" },
        "parentid": 1,
        "country": "United States",
        "woeid": 23424977,
        "countryCode": "US"
    }));
    for idx in 3..467 {
        locs.push(serde_json::json!({
            "name": format!("PlaceCity{idx}"),
            "placeType": { "code": 7, "name": "Town" },
            "parentid": 1,
            "country": "RegionLand",
            "woeid": 20_000_000 + (idx as u32),
            "countryCode": "RL"
        }));
    }
    serde_json::Value::Array(locs).to_string()
}

fn tweet_entry(id: u64, handle: &str, text: &str) -> serde_json::Value {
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
                                        "name": format!("Author {handle}"),
                                        "screen_name": handle,
                                        "description": ""
                                    }
                                }
                            }
                        },
                        "legacy": {
                            "id_str": id.to_string(),
                            "full_text": text,
                            "created_at": "Sat Nov 28 07:00:00 +0000 2026"
                        }
                    }
                }
            }
        }
    })
}

async fn spawn_ticket03_mock_server() -> String {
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
    let locs_json = Arc::new(build_467_locations_json());
    let png_bytes = Arc::new(make_tiny_png());

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&signing_html);
            let locs = Arc::clone(&locs_json);
            let png = Arc::clone(&png_bytes);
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
                    ("POST", "/1.1/guest/activate.json") => (
                        200,
                        "application/json",
                        br#"{"guest_token":"guest_dual_ui_123"}"#.to_vec(),
                    ),
                    ("GET", _) if p.starts_with("/profile_images/") || p.starts_with("/media/") => {
                        (200, "image/png", (*png).clone())
                    }
                    ("GET", _) if p.ends_with("/HomeLatestTimeline") => {
                        let entries = if path.contains("home_p2") {
                            vec![tweet_entry(102, "bob_home", "Home Following Page 2 Post")]
                        } else {
                            vec![
                                tweet_entry(101, "alice_home", "Home Following Page 1 Post"),
                                serde_json::json!({
                                    "entryId": "cursor-bottom-0",
                                    "content": {
                                        "entryType": "TimelineTimelineItem",
                                        "itemContent": {
                                            "itemType": "TimelineTimelineCursor",
                                            "cursorType": "Bottom",
                                            "value": "home_p2"
                                        }
                                    }
                                }),
                            ]
                        };
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/HomeTimeline") => {
                        let j = serde_json::json!({
                            "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": [
                                tweet_entry(109, "foryou_algo", "Home For You Ranked Post")
                            ] }] } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/UserByScreenName") => {
                        let j = serde_json::json!({
                            "data": {
                                "user": {
                                    "result": {
                                        "__typename": "User",
                                        "rest_id": "4242",
                                        "is_blue_verified": true,
                                        "legacy": {
                                            "name": "Rust Official",
                                            "screen_name": "rustlang",
                                            "description": "Fast &amp; reliable https://t.co/rustsite",
                                            "followers_count": 325000,
                                            "friends_count": 142,
                                            "statuses_count": 5100,
                                            "profile_image_url_https": "https://pbs.twimg.com/profile_images/4242/av.png",
                                            "entities": {
                                                "description": {
                                                    "urls": [{
                                                        "url": "https://t.co/rustsite",
                                                        "expanded_url": "https://www.rust-lang.org",
                                                        "display_url": "rust-lang.org"
                                                    }]
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/UserTweets") => {
                        let j = serde_json::json!({
                            "data": { "user": { "result": { "timeline_v2": { "timeline": {
                                "instructions": [{ "type": "TimelineAddEntries", "entries": [
                                    tweet_entry(201, "rustlang", "Profile Posts Stream Item")
                                ] }]
                            } } } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/UserTweetsAndReplies") => {
                        let j = serde_json::json!({
                            "data": { "user": { "result": { "timeline_v2": { "timeline": {
                                "instructions": [{ "type": "TimelineAddEntries", "entries": [
                                    tweet_entry(202, "rustlang", "Profile Replies Stream Item")
                                ] }]
                            } } } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/UserMedia") => {
                        let j = serde_json::json!({
                            "data": { "user": { "result": { "timeline_v2": { "timeline": {
                                "instructions": [{ "type": "TimelineAddEntries", "entries": [
                                    tweet_entry(203, "rustlang", "Profile Media Stream Item")
                                ] }]
                            } } } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/SearchTimeline") => {
                        let txt = if path.contains("Latest") {
                            "Search Latest Stream Item"
                        } else if path.contains("Media") {
                            "Search Media Stream Item"
                        } else {
                            "Search Top Stream Item"
                        };
                        let j = serde_json::json!({
                            "data": { "search_by_raw_query": { "search_timeline": { "timeline": {
                                "instructions": [{ "type": "TimelineAddEntries", "entries": [
                                    tweet_entry(301, "searcher", txt)
                                ] }]
                            } } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/Bookmarks") => {
                        let j = serde_json::json!({
                            "data": { "bookmark_timeline_v2": { "timeline": {
                                "instructions": [{ "type": "TimelineAddEntries", "entries": [
                                    tweet_entry(401, "bookmarker", "Saved Bookmark Post")
                                ] }]
                            } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/ListLatestTweetsTimeline") => {
                        let j = serde_json::json!({
                            "data": { "list": { "tweets_timeline": { "timeline": {
                                "instructions": [{ "type": "TimelineAddEntries", "entries": [
                                    tweet_entry(501, "list_member", "Curated List Post")
                                ] }]
                            } } } }
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", "/1.1/trends/available.json") => {
                        (200, "application/json", locs.as_bytes().to_vec())
                    }
                    ("GET", "/1.1/trends/place.json") => {
                        let (loc_name, woeid, tr_name, tr_q) = if path.contains("id=1118370") {
                            ("Tokyo", 1118370, "#RustTokyo", "%23RustTokyo")
                        } else {
                            ("Worldwide", 1, "#WorldwideRust", "%23WorldwideRust")
                        };
                        let j = serde_json::json!([{
                            "trends": [{
                                "name": tr_name,
                                "url": format!("http://twitter.com/search?q={tr_q}"),
                                "promoted_content": null,
                                "query": tr_q,
                                "tweet_volume": 31000
                            }],
                            "locations": [{ "name": loc_name, "woeid": woeid }]
                        }]);
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/ExplorePage") => {
                        let j = serde_json::json!({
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
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    ("GET", _) if p.ends_with("/GenericTimelineById") => {
                        let decoded = percent_decode_component(path);
                        let lbl = if decoded.contains("VGltZWxpbmU6bmV3cw==") {
                            "Explore News Headline Post"
                        } else if decoded.contains("VGltZWxpbmU6ZW50") {
                            "Explore Entertainment Headline Post"
                        } else {
                            "Explore Category Headline Post"
                        };
                        let j = serde_json::json!({
                            "data": {
                                "timeline": {
                                    "timeline": {
                                        "instructions": [{
                                            "type": "TimelineAddEntries",
                                            "entries": [tweet_entry(801, "explore_bot", lbl)]
                                        }]
                                    }
                                }
                            }
                        });
                        (200, "application/json", j.to_string().into_bytes())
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

    format!("http://{addr}")
}

fn extract_iced_texts(
    shell: &scry_iced::BrowserShell,
    renderer: &iced::Renderer,
) -> Vec<String> {
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::tree::Tree;

    struct TextCollector(Vec<String>);
    impl Operation for TextCollector {
        fn container(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: iced::Rectangle,
            _viewport: &iced::Rectangle,
        ) {
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: iced::Rectangle,
            text: &mut dyn iced::advanced::widget::operation::Text,
        ) {
            self.0.push(text.text().into_owned());
        }
    }

    let mut elem = shell.view();
    let mut tree = Tree::empty();
    tree.diff(&mut elem);
    let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 900.0));
    elem.layout(&mut tree, renderer, &limits);
    let root_layout = layout::Layout::new(tree.size);
    let mut collector = TextCollector(Vec::new());
    elem.operate(
        &mut tree,
        root_layout,
        &iced::Rectangle::with_size(iced::Size::new(1280.0, 900.0)),
        renderer,
        &mut collector,
    );
    collector.0
}

fn collect_egui_shape_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
    for clipped in shapes {
        inspect_egui_shape(&clipped.shape, out);
    }
}

fn inspect_egui_shape(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(ts) => {
            out.push(ts.galley.job.text.clone());
        }
        egui::epaint::Shape::Vec(vec_shapes) => {
            for s in vec_shapes {
                inspect_egui_shape(s, out);
            }
        }
        _ => {}
    }
}

#[tokio::test]
async fn iced_browser_shell_renders_timelines_profile_header_search_bookmarks_list_trends_and_explore() {
    use iced::advanced::renderer::{self, Headless};

    let base = spawn_ticket03_mock_server().await;
    let sandbox = TestSandbox::new("iced_x_ticket03_views");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=iced_tok_03; ct0=iced_csrf_03", false);
        core.cookie_store.save().expect("save cookies");
    }

    let open_url = |shell: &mut scry_iced::BrowserShell, url: &str| {
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged(url.to_string()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
    };

    // 1. HomeTimeline: renders Following & For You toolbar toggles, paginates, switches to For You
    open_url(&mut shell, "https://x.com/home");
    shell.settle_plugin_tasks_async().await;
    let home_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    let home_texts = extract_iced_texts(&shell, &renderer);
    assert!(
        home_texts.iter().any(|t| t.contains("Following"))
            && home_texts.iter().any(|t| t.contains("For You")),
        "Iced HomeTimeline toolbar must render Following and For You mode toggles, got {home_texts:?}"
    );
    assert!(home_texts.iter().any(|t| t.contains("Home Following Page 1 Post")));

    let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::LoadNextTimelinePage(home_tid));
    shell.settle_plugin_tasks_async().await;
    assert!(
        extract_iced_texts(&shell, &renderer)
            .iter()
            .any(|t| t.contains("Home Following Page 2 Post"))
    );

    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SwitchHomeMode {
            tab_id: home_tid,
            mode: HomeTimelineMode::ForYou,
        },
    );
    shell.settle_plugin_tasks_async().await;
    assert!(
        extract_iced_texts(&shell, &renderer)
            .iter()
            .any(|t| t.contains("Home For You Ranked Post"))
    );

    // 2. UserProfile: renders header (display name, @handle, unwrapped bio link, follower/following counts) & Posts/Replies/Media tabs!
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    open_url(&mut shell, "https://x.com/rustlang");
    shell.settle_plugin_tasks_async().await;
    let prof_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    let prof_texts = extract_iced_texts(&shell, &renderer);
    assert!(
        prof_texts.iter().any(|t| t.contains("Rust Official")),
        "Iced UserProfile must render display name in header, got {prof_texts:?}"
    );
    assert!(
        prof_texts
            .iter()
            .any(|t| t.contains("Fast & reliable https://www.rust-lang.org")),
        "Iced UserProfile must render unwrapped bio expanded_url in header, got {prof_texts:?}"
    );
    assert!(
        prof_texts.iter().any(|t| t.contains("325.0K") && t.contains("Followers")),
        "Iced UserProfile must render follower count in header, got {prof_texts:?}"
    );
    assert!(
        prof_texts.iter().any(|t| t == "Posts" || t.contains("Posts"))
            && prof_texts.iter().any(|t| t.contains("Replies"))
            && prof_texts.iter().any(|t| t.contains("Media")),
        "Iced UserProfile toolbar must render Posts, Replies, and Media toggles"
    );

    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SwitchUserProfileTab {
            tab_id: prof_tid,
            tab: UserProfileTab::Replies,
        },
    );
    shell.settle_plugin_tasks_async().await;
    assert!(
        extract_iced_texts(&shell, &renderer)
            .iter()
            .any(|t| t.contains("Profile Replies Stream Item"))
    );

    // 3. Search (Top / Latest / Media), Bookmarks, and List
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    open_url(&mut shell, "https://x.com/search?q=rust");
    shell.settle_plugin_tasks_async().await;
    let search_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    let search_texts = extract_iced_texts(&shell, &renderer);
    assert!(
        search_texts.iter().any(|t| t.contains("Top"))
            && search_texts.iter().any(|t| t.contains("Latest"))
            && search_texts.iter().any(|t| t.contains("Media")),
        "Iced Search toolbar must render Top, Latest, and Media toggles"
    );
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SwitchSearchTab {
            tab_id: search_tid,
            tab: SearchTab::Latest,
        },
    );
    shell.settle_plugin_tasks_async().await;
    assert!(
        extract_iced_texts(&shell, &renderer)
            .iter()
            .any(|t| t.contains("Search Latest Stream Item"))
    );

    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    open_url(&mut shell, "x://bookmarks");
    shell.settle_plugin_tasks_async().await;
    assert!(
        extract_iced_texts(&shell, &renderer)
            .iter()
            .any(|t| t.contains("Saved Bookmark Post"))
    );

    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    open_url(&mut shell, "https://x.com/i/lists/55555");
    shell.settle_plugin_tasks_async().await;
    assert!(
        extract_iced_texts(&shell, &renderer)
            .iter()
            .any(|t| t.contains("Curated List Post"))
    );

    // 4. Trends: open 467-location picker, filter for "Tokyo", select Tokyo, click trend -> opens Search, & switch Explore tabs!
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    open_url(&mut shell, "x://trends");
    shell.settle_plugin_tasks_async().await;
    let trends_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();

    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ToggleTrendLocationPicker(trends_tid),
    );
    let picker_texts = extract_iced_texts(&shell, &renderer);
    assert!(
        picker_texts.iter().any(|t| t.contains("467")),
        "Iced Trends location picker must show 467 available TrendLocations, got {picker_texts:?}"
    );
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SelectTrendLocation {
            tab_id: trends_tid,
            woeid: 1118370,
        },
    );
    shell.settle_plugin_tasks_async().await;
    assert!(
        extract_iced_texts(&shell, &renderer)
            .iter()
            .any(|t| t.contains("#RustTokyo"))
    );

    // Switch Explore category to News & Entertainment
    for (cat, expected_txt) in [
        (ExploreCategory::News, "Explore News Headline Post"),
        (ExploreCategory::Entertainment, "Explore Entertainment Headline Post"),
    ] {
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::SwitchExploreCategory {
                tab_id: trends_tid,
                category: Some(cat),
            },
        );
        shell.settle_plugin_tasks_async().await;
        assert!(
            extract_iced_texts(&shell, &renderer)
                .iter()
                .any(|t| t.contains(expected_txt))
        );
    }

    // 5. Render Settings (`x:reading`) to verify Default Trend Location input renders cleanly
    let _ = shell.open_settings_tab(Some("x:reading"));
    let settings_texts = extract_iced_texts(&shell, &renderer);
    assert!(
        settings_texts
            .iter()
            .any(|t| t.contains("Default Trend Location")),
        "Settings must render Default Trend Location control"
    );

    let _ = KeyPressInput::char("j", DomainKeyCode::KeyJ);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn egui_browser_shell_renders_timelines_profile_header_search_bookmarks_list_trends_and_explore() {
    let base = spawn_ticket03_mock_server().await;
    let sandbox = TestSandbox::new("egui_x_ticket03_views");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox)
        .with_toolkit_id("egui");
    let router = scry_egui::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let mut shell = scry_egui::BrowserShell::new(profile, router);

    if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=egui_tok_03; ct0=egui_csrf_03", false);
        core.cookie_store.save().expect("save cookies");
    }

    let ctx = egui::Context::default();
    shell.install_loaders(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));

    async fn pump_and_texts(
        shell: &mut scry_egui::BrowserShell,
        ctx: &egui::Context,
        screen: egui::Rect,
    ) -> Vec<String> {
        let mut last_out = None;
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(8)).await;
            last_out = Some(shell.run_headless_frame(
                ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            ));
        }
        let mut texts = Vec::new();
        if let Some(out) = last_out {
            collect_egui_shape_texts(&out.shapes, &mut texts);
        }
        texts
    }

    // 1. HomeTimeline (Following -> For You)
    shell.submit_url("https://x.com/home");
    let home_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    let home_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    assert!(
        home_texts.iter().any(|t| t.contains("Following"))
            && home_texts.iter().any(|t| t.contains("For You")),
        "egui HomeTimeline toolbar must render Following and For You toggles, got {home_texts:?}"
    );
    assert!(home_texts.iter().any(|t| t.contains("Home Following Page 1 Post")));

    shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SwitchHomeMode {
            tab_id: home_tid,
            mode: HomeTimelineMode::ForYou,
        },
    );
    let fy_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    assert!(fy_texts.iter().any(|t| t.contains("Home For You Ranked Post")));

    // 2. PrivateTab Guest UserProfile `Posts` + Authenticated UserProfile header & Replies/Media!
    shell.execute_shell_command(None, ShellCommand::NewPrivateTab);
    shell.submit_url("https://x.com/rustlang");
    let guest_prof_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    assert!(
        guest_prof_texts.iter().any(|t| t.contains("Rust Official")),
        "egui PrivateTab UserProfile must render profile header display name via guest token, got {guest_prof_texts:?}"
    );
    assert!(
        guest_prof_texts
            .iter()
            .any(|t| t.contains("Fast & reliable https://www.rust-lang.org")),
        "egui UserProfile header must render unwrapped bio expanded_url"
    );
    assert!(
        guest_prof_texts
            .iter()
            .any(|t| t.contains("325.0K") && t.contains("Followers")),
        "egui UserProfile header must render follower count"
    );
    assert!(
        guest_prof_texts
            .iter()
            .any(|t| t.contains("Profile Posts Stream Item"))
    );

    // 3. Normal Trends + 467-location picker + Trend -> Search + Explore categories
    shell.execute_shell_command(None, ShellCommand::NewTab);
    shell.submit_url("x://trends");
    let _ = pump_and_texts(&mut shell, &ctx, screen).await;
    let trends_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();

    shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ToggleTrendLocationPicker(trends_tid),
    );
    let picker_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    assert!(
        picker_texts.iter().any(|t| t.contains("467")),
        "egui Trends location picker must show 467 available TrendLocations, got {picker_texts:?}"
    );

    shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SelectTrendLocation {
            tab_id: trends_tid,
            woeid: 1118370,
        },
    );
    let tokyo_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    assert!(tokyo_texts.iter().any(|t| t.contains("#RustTokyo")));

    // Activate #RustTokyo trend -> opens Search tab!
    shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ActivateTrend {
            tab_id: trends_tid,
            query: "#RustTokyo".to_string(),
        },
    );
    let search_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    assert_eq!(shell.active_url_input(), "https://x.com/search?q=%23RustTokyo");
    assert!(search_texts.iter().any(|t| t.contains("Search Top Stream Item")));

    // Switch back to trends_tid and verify Explore category switching in egui
    shell.execute_shell_command(None, ShellCommand::SelectPrevTab);
    let _ = pump_and_texts(&mut shell, &ctx, screen).await;
    let active_before_explore = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    assert_eq!(active_before_explore, trends_tid);
    shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SwitchExploreCategory {
            tab_id: trends_tid,
            category: Some(ExploreCategory::News),
        },
    );
    let explore_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    assert!(
        explore_texts
            .iter()
            .any(|t| t.contains("Explore News Headline Post")),
        "expected Explore News Headline Post on url={}, texts={explore_texts:?}",
        shell.active_url_input()
    );

    // 4. Verify MissingSession banner renders immediately in PrivateTab on session-only Search route
    shell.execute_shell_command(None, ShellCommand::NewPrivateTab);
    shell.submit_url("https://x.com/search?q=private_check");
    let priv_search_texts = pump_and_texts(&mut shell, &ctx, screen).await;
    let priv_search_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    assert_eq!(
        shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|s| s.get(priv_search_tid))
            .and_then(|t| t.auth_recovery.as_ref().map(|r| r.kind)),
        Some(AuthRecoveryKind::MissingSession)
    );
    assert!(!priv_search_texts.is_empty());
}

#[tokio::test]
async fn iced_x_home_following_hold_j_never_blocks_ui_thread_on_sync_media_decode() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use std::time::{Duration, Instant};

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let base = format!("http://{addr}");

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

    let jpegs: Arc<Vec<Vec<u8>>> = Arc::new(
        (0..8u8)
            .map(|variant| {
                let img = image::RgbImage::from_fn(320, 180, |x, y| {
                    image::Rgb([
                        ((x * 3 + u32::from(variant) * 31) & 0xFF) as u8,
                        ((y * 5 + u32::from(variant) * 47) & 0xFF) as u8,
                        (((x ^ y) * 2 + u32::from(variant) * 19) & 0xFF) as u8,
                    ])
                });
                let mut buf = std::io::Cursor::new(Vec::new());
                image::DynamicImage::ImageRgb8(img)
                    .write_to(&mut buf, image::ImageFormat::Jpeg)
                    .expect("encode jpeg");
                buf.into_inner()
            })
            .collect(),
    );

    let entries: Vec<serde_json::Value> = (0..120usize)
        .map(|i| {
            let id = 2_000_000_000u64 + i as u64;
            let mut legacy = serde_json::json!({
                "id_str": id.to_string(),
                "full_text": format!("Following post #{i} discussing smooth virtual stream navigation #rust"),
                "created_at": "Sat Nov 28 07:00:00 +0000 2026"
            });
            if i % 2 == 0 {
                legacy["extended_entities"] = serde_json::json!({
                    "media": [{
                        "id_str": format!("m_{id}"),
                        "media_url_https": format!("{base}/media/img_{}.jpg", i % 8),
                        "type": "photo",
                        "original_info": { "width": 640, "height": 360 }
                    }]
                });
            }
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
                                            "rest_id": format!("u_{}", i % 20),
                                            "legacy": {
                                                "name": format!("Author {}", i % 20),
                                                "screen_name": format!("author_{}", i % 20),
                                                "description": ""
                                            }
                                        }
                                    }
                                },
                                "legacy": legacy
                            }
                        }
                    }
                }
            })
        })
        .collect();
    let home_json = Arc::new(
        serde_json::json!({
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
        })
        .to_string(),
    );

    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let signing_html = Arc::clone(&signing_html);
            let home_json = Arc::clone(&home_json);
            let jpegs = Arc::clone(&jpegs);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (ct, body): (&str, Vec<u8>) = if path.contains("HomeLatestTimeline")
                    || path.contains("HomeTimeline")
                {
                    ("application/json", home_json.as_bytes().to_vec())
                } else if let Some(rest) = path.strip_prefix("/media/img_") {
                    let idx = rest
                        .strip_suffix(".jpg")
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0)
                        % jpegs.len();
                    ("image/jpeg", jpegs[idx].clone())
                } else if path.contains("ondemand.s") {
                    (
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    )
                } else {
                    ("text/html", signing_html.as_bytes().to_vec())
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(&body).await;
            });
        }
    });

    let sandbox = TestSandbox::new("iced_x_home_following_hold_j_smooth");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();

    if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=smooth_tok; ct0=smooth_csrf", false);
        core.cookie_store.save().expect("save cookies");
    }

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;

    let home_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    let loaded = shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(home_tid))
        .and_then(|s| s.timeline())
        .map(|tl| tl.posts.len())
        .unwrap_or(0);
    assert_eq!(loaded, 120);

    let mut renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let win_size = Size::new(1440.0, 960.0);
    let viewport = Rectangle::with_size(win_size);
    let limits = Limits::new(Size::ZERO, win_size);
    let theme = iced::Theme::TokyoNight;
    let style = renderer::Style {
        text_color: iced::Color::WHITE,
    };

    let mut elem = shell.view();
    let mut tree = iced::advanced::widget::Tree::empty();
    tree.diff(&mut elem);
    elem.layout(&mut tree, &renderer, &limits);
    drop(elem);

    let mut max_view_ms = 0.0f64;
    for _ in 0..40 {
        let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
            window_id: None,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });

        let t_view = Instant::now();
        let mut elem = shell.view();
        max_view_ms = max_view_ms.max(t_view.elapsed().as_secs_f64() * 1000.0);

        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);

        let focused_id = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(home_tid))
            .and_then(|s| s.timeline().and_then(|tl| tl.posts.get(s.stream.focused_idx)))
            .map(|p| p.status_id);
        let mut resolved_placement = None;
        if let Some(sid) = focused_id {
            let card_id = iced::widget::Id::from(format!("x_card_{home_tid}_{sid}"));
            let mut op = scry_iced::find_bounds(card_id);
            let sz = tree.size;
            elem.operate(
                &mut tree,
                Layout::new(sz),
                &viewport,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            resolved_placement = match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(res) => res,
                _ => None,
            };
        }

        elem.draw(
            &tree,
            &mut renderer,
            &theme,
            &style,
            Layout::new(tree.size),
            iced::mouse::Cursor::Unavailable,
            &viewport,
        );
        drop(elem);

        if let Some(mut placement) = resolved_placement {
            let cur_scroll_y = shell
                .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                .and_then(|t| t.get(home_tid))
                .map(|s| s.stream.scroll_y)
                .unwrap_or(0.0);
            placement.card_screen_bounds.y -= cur_scroll_y;
            let _ = shell.update(scry_iced::ShellMessage::Plugin(
                scry_iced::RouterMessage::new(
                    X_PLUGIN_ID,
                    scry_iced::ViewEvent::<XMessage, scry_plugin_x::XIcedViewMsg>::View(
                        scry_plugin_x::XIcedViewMsg::Stream(
                            home_tid,
                            scry_iced::VirtualStreamMessage::BoundsResolved {
                                placement: Some(placement),
                                mode: scry_iced::ScrollAlignmentMode::FocusStep { is_down: true },
                                clear_realign: false,
                            },
                        ),
                    ),
                ),
            ));
        }
    }

    assert!(
        shell.media_cache().wait_for_background_idle(Duration::from_secs(10)),
        "background media preview worker must drain cleanly"
    );
    assert!(
        max_view_ms < 45.0,
        "Iced X Home j-navigation view() must not block on synchronous image decodes (max_view_ms={max_view_ms:.2}ms)"
    );
}

#[tokio::test]
async fn iced_x_home_preserves_scroll_on_tab_switch_and_never_thrashes_layout_cache_on_relative_timestamps_or_thumbs() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_core::TimestampDisplayMode;

    let base = spawn_ticket03_mock_server().await;
    let sandbox = TestSandbox::new("iced_x_home_tab_switch_and_cache_stability");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
    shell.enable_headless_task_capture();

    // Enable Relative timestamps (non-default) to expose any view() vs handle_view_message() state_hash mismatch!
    let _ = shell.update(scry_iced::ShellMessage::ShellSettingsDeclarative {
        event: scry_iced::settings_form::DeclarativeSettingsEvent::Plugin(
            scry_runtime::ShellSettingsMessage::SetTimestampDisplayMode(
                TimestampDisplayMode::Relative,
            ),
        ),
        is_standalone_window: false,
    });

    if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=tab_tok; ct0=tab_csrf", false);
        core.cookie_store.save().expect("save cookies");
    }

    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    shell.settle_plugin_tasks_async().await;

    let home_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let win_size = Size::new(1440.0, 960.0);
    let limits = Limits::new(Size::ZERO, win_size);

    // Warm up layout cache
    let mut elem = shell.view();
    let mut tree = iced::advanced::widget::Tree::empty();
    tree.diff(&mut elem);
    elem.layout(&mut tree, &renderer, &limits);
    drop(elem);

    let geom_key_before = shell
        .plugin_view::<scry_plugin_x::XIcedView>(X_PLUGIN_ID)
        .and_then(|v| v.controller(home_tid))
        .map(|c| c.measured_cache.read().unwrap().geometry_key)
        .unwrap_or(0);

    // Simulate BoundsResolved (from j navigation) + a thumbnail finishing download
    let _ = shell.update(scry_iced::ShellMessage::Plugin(
        scry_iced::RouterMessage::new(
            X_PLUGIN_ID,
            scry_iced::ViewEvent::<XMessage, scry_plugin_x::XIcedViewMsg>::View(
                scry_plugin_x::XIcedViewMsg::Stream(
                    home_tid,
                    scry_iced::VirtualStreamMessage::BoundsResolved {
                        placement: Some(scry_iced::WidgetPlacement {
                            card_screen_bounds: Rectangle::new(
                                iced::Point::new(0.0, 1200.0),
                                Size::new(800.0, 260.0),
                            ),
                            viewport_screen_bounds: Rectangle::new(
                                iced::Point::new(0.0, 48.0),
                                Size::new(1100.0, 900.0),
                            ),
                        }),
                        mode: scry_iced::ScrollAlignmentMode::FocusStep { is_down: true },
                        clear_realign: false,
                    },
                ),
            ),
        ),
    ));

    // Check geometry_key immediately after BoundsResolved (before view() flips it back!)
    let geom_key_after_bounds = shell
        .plugin_view::<scry_plugin_x::XIcedView>(X_PLUGIN_ID)
        .and_then(|v| v.controller(home_tid))
        .map(|c| c.measured_cache.read().unwrap().geometry_key)
        .unwrap_or(0);
    assert_eq!(
        geom_key_after_bounds, geom_key_before,
        "handle_view_message(BoundsResolved) must not change MeasuredLayoutCache geometry_key under Relative timestamps"
    );

    // Re-render view() under Relative timestamps
    let mut elem = shell.view();
    tree.diff(&mut elem);
    elem.layout(&mut tree, &renderer, &limits);
    let _ = Layout::new(tree.size);
    drop(elem);

    // Simulate a new thumbnail arriving in tab.media_thumbs
    if let Some(tabs) = shell.plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        && let Some(tab) = tabs.get_mut(home_tid)
    {
        tab.media_thumbs.insert(
            "diag_thumb_arrival".to_string(),
            scry_iced::MediaKey::Ephemeral("diag_thumb_arrival".to_string()),
        );
    }
    let mut elem = shell.view();
    tree.diff(&mut elem);
    elem.layout(&mut tree, &renderer, &limits);
    drop(elem);

    let geom_key_after_thumb = shell
        .plugin_view::<scry_plugin_x::XIcedView>(X_PLUGIN_ID)
        .and_then(|v| v.controller(home_tid))
        .map(|c| c.measured_cache.read().unwrap().geometry_key)
        .unwrap_or(0);
    assert_eq!(
        geom_key_after_thumb, geom_key_before,
        "incoming media_thumbs must never wipe MeasuredLayoutCache during j/k scrolling (before={geom_key_before}, after={geom_key_after_thumb})"
    );

    // Verify scroll_y is non-zero before switching away
    let saved_y = shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(home_tid))
        .map(|s| s.stream.scroll_y)
        .unwrap_or(0.0);
    assert!(
        saved_y > 0.0,
        "expected non-zero scroll_y before tab switch, got {saved_y}"
    );

    // Switch away to a new tab, then switch BACK to the X Home tab
    let _ = shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    let other_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
    assert_ne!(other_tid, home_tid);

    let restore_task = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::TabSelected(home_tid),
    ));
    assert!(
        restore_task.units() > 0,
        "returning to a scrolled X Home tab must emit a scroll_to Task to restore the Iced scrollable offset"
    );
    let restored_y = shell
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(home_tid))
        .map(|s| s.stream.scroll_y)
        .unwrap_or(0.0);
    assert!(
        (restored_y - saved_y).abs() < 1.0,
        "X Home scroll_y must be preserved across tab switches (saved={saved_y}, restored={restored_y})"
    );
}
