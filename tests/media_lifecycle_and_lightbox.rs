
#[cfg(all(feature = "chan", feature = "x", feature = "reddit"))]
mod cold_start_media_hydration {
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use scry_core::{
    ArchiveSettings, NavAction, RetentionPolicy, ShellSettings, ShellTabKind as CoreTabKind,
    TabModifyOp, TestSandbox,
};
use scry_plugin_chan::ChanPlugin;
use scry_plugin_reddit::{
    REDDIT_PLUGIN_ID, RedditListingPage, RedditListingSort, RedditMediaKind, RedditPlugin,
    RedditRoute, RedditStore, RedditSubmission,
};
use scry_plugin_x::{
    ConversationThreadData, HomeTimelineMode, TimelinePage, XAuthor, XMediaAttachment, XMediaKind,
    XPlugin, XPost, XRoute, XSettings, XStore, X_PLUGIN_ID,
};
use scry_runtime::{RuntimeRouter, ShellAction, ShellBoot, ShellCore, ShellProfile};

fn make_png_4x4() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .expect("encode 4x4 png");
    out.into_inner()
}

fn spawn_png_server() -> (String, Arc<AtomicUsize>) {
    let png = make_png_4x4();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            hits_clone.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png.len()
            );
            let _ = stream.write_all(hdr.as_bytes());
            let _ = stream.write_all(&png);
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{}", addr.port()), hits)
}

fn mk_x_post(sid: u64, text: &str, media_id: &str, base: &str) -> XPost {
    XPost {
        status_id: sid,
        author: XAuthor {
            rest_id: sid.to_string(),
            name: "Alice".to_string(),
            handle: "alice".to_string(),
            avatar_url: None,
            bio: String::new(),
            verified: false,
            protected: false,
        },
        text: text.to_string(),
        media: vec![XMediaAttachment {
            media_id: media_id.to_string(),
            kind: XMediaKind::Image,
            thumb_url: format!("{base}/media/{media_id}.png"),
            full_urls: vec![format!("{base}/media/{media_id}.png")],
            video_mp4_url: None,
            width: Some(100),
            height: Some(100),
            alt_text: None,
            thumb_key: None,
            full_key: None,
        }],
        ..Default::default()
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_700_000_000)
}

#[tokio::test]
async fn test_cold_start_stale_x_for_you_and_thread_download_missing_thumbs_on_first_visit() {
    let (base, hits) = spawn_png_server();
    let sandbox = TestSandbox::new("cold_start_stale_x_media");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    let x_data_dir = profile.plugin_context(X_PLUGIN_ID).plugin_data_dir;
    let rolling_dir = profile.plugin_rolling_cache_dir(&ShellSettings::default(), X_PLUGIN_ID);
    std::fs::create_dir_all(&x_data_dir).expect("mkdir x_data_dir");
    let store =
        XStore::from_settings_with_rolling_dir(&x_data_dir, &rolling_dir, &XSettings::default());
    let stale_now = unix_now() - 3600;
    let png_4x4 = make_png_4x4();

    let for_you_route = XRoute::HomeTimeline {
        mode: HomeTimelineMode::ForYou,
    };
    let page = TimelinePage {
        posts: vec![
            mk_x_post(800_001, "Cached image post", "m_cached", &base),
            mk_x_post(800_002, "Remote image post", "m_missing", &base),
        ],
        trends: Vec::new(),
        top_cursor: None,
        bottom_cursor: None,
        resolved_location_name: None,
    };
    let _ = store
        .ingest_feed_view(
            &for_you_route.canonical_url(),
            None,
            &page,
            false,
            RetentionPolicy::RollingWithArchived,
            stale_now,
        )
        .expect("ingest for you");
    let _ = store
        .write_thumb_bytes(800_001, "m_cached", "png", &png_4x4, false, stale_now)
        .expect("write cached thumb");

    let thread_route = XRoute::ConversationThread {
        status_id: 900_001,
        author_hint: Some("alice".to_string()),
    };
    let thread = ConversationThreadData {
        focal_status_id: 900_001,
        ancestors: Vec::new(),
        focal_post: Some(mk_x_post(900_001, "Thread OP", "t_cached", &base)),
        replies: vec![(mk_x_post(900_002, "Thread Reply", "t_missing", &base), 1)],
        bottom_cursor: None,
        reply_cursors: Vec::new(),
    };
    let _ = store
        .ingest_thread(&thread, RetentionPolicy::RollingWithArchived, false, stale_now)
        .expect("ingest thread");
    let _ = store
        .write_thumb_bytes(900_001, "t_cached", "png", &png_4x4, false, stale_now)
        .expect("write thread cached thumb");
    drop(store);

    // Session 1: persist [Chan (active), X For You (inactive), X Thread (inactive)]
    let (chan_tab_id, fy_tab_id, th_tab_id);
    {
        let router1 = RuntimeRouter::new()
            .with_plugin(ChanPlugin::new())
            .with_plugin(XPlugin::new());
        let (mut core1, _) = ShellCore::boot(ShellBoot::new(profile.clone(), router1));
        let win1 = core1.workspace().focused_id().expect("win1");
        chan_tab_id = core1
            .workspace()
            .window(win1)
            .and_then(|w| w.tab_tree().active_tab_id)
            .expect("chan tab");
        let parse_url = |core: &mut ShellCore, url: &str| {
            let settings = core.settings().shell_settings().clone();
            let (nav, _) = core
                .router_mut()
                .parse_url(url, None, false, &settings, false)
                .expect("claim url");
            match nav {
                NavAction::OpenNew { route, .. }
                | NavAction::OpenBackground { route, .. }
                | NavAction::FocusOrOpen { route, .. }
                | NavAction::ReplaceActive { route, .. } => route,
            }
        };
        let fy_pr = parse_url(&mut core1, &for_you_route.canonical_url());
        let th_pr = parse_url(&mut core1, &thread_route.canonical_url());
        let _ = core1.dispatch(ShellAction::ModifyTab {
            window_id: win1,
            op: TabModifyOp::AddTab {
                parent_id: None,
                kind: CoreTabKind::View(fy_pr.clone()),
                title: "X For You".to_string(),
                select: false,
                force_private: false,
            },
        });
        let _ = core1.dispatch(ShellAction::ModifyTab {
            window_id: win1,
            op: TabModifyOp::AddTab {
                parent_id: None,
                kind: CoreTabKind::View(th_pr.clone()),
                title: "X Thread".to_string(),
                select: false,
                force_private: false,
            },
        });
        let nodes = &core1.workspace().window(win1).expect("win1").tab_tree().nodes;
        fy_tab_id = *nodes
            .iter()
            .find(|(_, n)| matches!(&n.kind, CoreTabKind::View(r) if *r == fy_pr))
            .expect("fy node")
            .0;
        th_tab_id = *nodes
            .iter()
            .find(|(_, n)| matches!(&n.kind, CoreTabKind::View(r) if *r == th_pr))
            .expect("th node")
            .0;
        let _ = core1.dispatch(ShellAction::SelectTab {
            window_id: Some(win1),
            tab_id: chan_tab_id,
        });
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // Session 2: cold start on Chan with 15m stale TTL, then switch to X For You and X Thread
    let router2 = RuntimeRouter::new()
        .with_plugin(ChanPlugin::new())
        .with_plugin(XPlugin::new());
    let (mut core2, _) = ShellCore::boot(ShellBoot::new(profile.clone(), router2));
    core2.set_settle_capture(true);
    let _ = core2.settle().await;
    if let Some(x_core) = core2.router_mut().plugin_mut::<XPlugin>(X_PLUGIN_ID) {
        x_core.settings.auto_refresh_stale_pages_mins = 15;
    }
    let win2 = core2.workspace().focused_id().expect("win2");

    // FIRST visit to X For You
    let _ = core2.dispatch(ShellAction::SelectTab {
        window_id: Some(win2),
        tab_id: fy_tab_id,
    });
    let _ = core2.settle().await;
    let fy_sess = core2
        .router()
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|ts| ts.get(fy_tab_id))
        .expect("fy session");
    assert!(fy_sess.media_thumbs.contains_key("m_cached"));
    assert!(
        fy_sess.media_thumbs.contains_key("m_missing"),
        "For You missing thumb must download on FIRST visit even when cache is stale"
    );

    // FIRST visit to X Thread
    let _ = core2.dispatch(ShellAction::SelectTab {
        window_id: Some(win2),
        tab_id: th_tab_id,
    });
    let _ = core2.settle().await;
    let th_sess = core2
        .router()
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|ts| ts.get(th_tab_id))
        .expect("th session");
    assert!(th_sess.media_thumbs.contains_key("t_cached"));
    assert!(
        th_sess.media_thumbs.contains_key("t_missing"),
        "Thread missing thumb must download on FIRST visit even when cache is stale"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn test_cold_start_stale_reddit_listing_downloads_missing_thumbs_on_first_visit() {
    let (base, hits) = spawn_png_server();
    let sandbox = TestSandbox::new("cold_start_stale_reddit_media");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    let r_data_dir = profile.plugin_context(REDDIT_PLUGIN_ID).plugin_data_dir;
    let r_rolling_dir =
        profile.plugin_rolling_cache_dir(&ShellSettings::default(), REDDIT_PLUGIN_ID);
    std::fs::create_dir_all(&r_data_dir).expect("mkdir r_data_dir");
    let store = RedditStore::new_with_rolling_dir(r_data_dir, r_rolling_dir);
    let stale_now = unix_now() - 3600;

    let sub_route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let thumb_url = format!("{base}/reddit/r_missing.png");
    let sub: RedditSubmission = serde_json::from_value(serde_json::json!({
        "id": "r_sub_1",
        "fullname": "t3_r_sub_1",
        "subreddit": "rust",
        "title": "Stale cached Reddit image post",
        "author": "ferris",
        "permalink": "/r/rust/comments/r_sub_1/stale_cached/",
        "domain": "i.redd.it",
        "url": thumb_url,
        "selftext": "",
        "score": 42,
        "num_comments": 1,
        "created_utc": stale_now,
        "over_18": false,
        "spoiler": false,
        "stickied": false,
        "locked": false,
        "archived": false,
        "is_self": false,
        "media": RedditMediaKind::Image {
            url: thumb_url.clone(),
            thumb_url: Some(thumb_url.clone()),
            width: Some(100),
            height: Some(100),
        }
    }))
    .expect("reddit submission json");
    let page = RedditListingPage {
        submissions: vec![sub],
        after: None,
        before: None,
    };
    store
        .save_listing(
            &sub_route.cache_key(),
            &page,
            ArchiveSettings::default(),
            stale_now,
        )
        .expect("save_listing");
    drop(store);

    let (chan_tab_id, r_tab_id);
    {
        let router1 = RuntimeRouter::new()
            .with_plugin(ChanPlugin::new())
            .with_plugin(RedditPlugin::new());
        let (mut core1, _) = ShellCore::boot(ShellBoot::new(profile.clone(), router1));
        let win1 = core1.workspace().focused_id().expect("win1");
        chan_tab_id = core1
            .workspace()
            .window(win1)
            .and_then(|w| w.tab_tree().active_tab_id)
            .expect("chan tab");
        let settings = core1.settings().shell_settings().clone();
        let (nav, _) = core1
            .router_mut()
            .parse_url(&sub_route.canonical_url(), None, false, &settings, false)
            .expect("claim reddit url");
        let r_pr = match nav {
            NavAction::OpenNew { route, .. }
            | NavAction::OpenBackground { route, .. }
            | NavAction::FocusOrOpen { route, .. }
            | NavAction::ReplaceActive { route, .. } => route,
        };
        let _ = core1.dispatch(ShellAction::ModifyTab {
            window_id: win1,
            op: TabModifyOp::AddTab {
                parent_id: None,
                kind: CoreTabKind::View(r_pr.clone()),
                title: "r/rust".to_string(),
                select: false,
                force_private: false,
            },
        });
        r_tab_id = *core1
            .workspace()
            .window(win1)
            .expect("win1")
            .tab_tree()
            .nodes
            .iter()
            .find(|(_, n)| matches!(&n.kind, CoreTabKind::View(r) if *r == r_pr))
            .expect("reddit node")
            .0;
        let _ = core1.dispatch(ShellAction::SelectTab {
            window_id: Some(win1),
            tab_id: chan_tab_id,
        });
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let router2 = RuntimeRouter::new()
        .with_plugin(ChanPlugin::new())
        .with_plugin(RedditPlugin::new());
    let (mut core2, _) = ShellCore::boot(ShellBoot::new(profile.clone(), router2));
    core2.set_settle_capture(true);
    let _ = core2.settle().await;
    if let Some(r_core) = core2
        .router_mut()
        .plugin_mut::<RedditPlugin>(REDDIT_PLUGIN_ID)
    {
        r_core.settings.auto_refresh_stale_pages_mins = 15;
    }
    let win2 = core2.workspace().focused_id().expect("win2");

    let _ = core2.dispatch(ShellAction::SelectTab {
        window_id: Some(win2),
        tab_id: r_tab_id,
    });
    let _ = core2.settle().await;
    let has_thumb_first = core2
        .router()
        .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
        .and_then(|ts| ts.get(r_tab_id))
        .is_some_and(|s| s.downloaded_media.contains_key(&thumb_url));
    assert!(
        has_thumb_first,
        "Reddit missing thumb must download on FIRST visit even when cache is stale"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

}


#[cfg(feature = "notes")]
mod media_lightbox {
use scry_core::{
    CardMediaTileKind, DomainKeyCode, DomainNamedKey, KeyPressInput, MediaKey,
    STREAM_ACTION_SAVE_FOCUSED_MEDIA, TabModifyOp, TestSandbox, WindowGeometry,
};
use scry_plugin_notes::NotesPlugin;
use scry_runtime::{
    ActiveModal, MediaLightboxAction, MediaLightboxItem, MediaLightboxRequest, MediaLightboxZoom,
    RuntimeRouter, RuntimeWindowId, ShellAction, ShellBoot, ShellCore, ShellProfile,
};

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

#[tokio::test]
async fn test_media_lightbox_navigation_zoom_saved_media_video_delegation_and_cleanup() {
    let sandbox = TestSandbox::new("media_lightbox_e2e");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    core.set_settle_capture(true);
    let win1 = core.workspace().focused_id().expect("initial window");

    // Stage a real disk image and an ephemeral (private) image in MediaStore.
    let disk_img = sandbox.path().join("sample_disk.png");
    std::fs::write(&disk_img, TINY_PNG).expect("write disk png");
    let ephem_key = MediaKey::Ephemeral("priv_lightbox_img".to_string());
    core.media_store_mut()
        .store_private_bytes(&ephem_key, TINY_PNG.to_vec());

    // 1. Single-video request delegates directly to external media player without opening overlay.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: MediaKey::Ephemeral("missing_video".to_string()),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Video,
                title: "Clip".to_string(),
                subtitle: "MP4".to_string(),
                suggested_filename: "clip.mp4".to_string(),
                external_url: Some("https://example.test/clip.mp4".to_string()),
                natural_dims: Some((1280, 720)),
                original_fetcher: None,
                source_item_key: None,
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(
        !core.media_lightbox().is_open,
        "single-video request must delegate to external player instead of opening static overlay"
    );
    assert!(
        core.recorded_external_media()
            .iter()
            .any(|u| u == "https://example.test/clip.mp4"),
        "single-video request must invoke external media player"
    );

    // 2. Open multi-item lightbox (disk image, ephemeral private image, video slide).
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![
                MediaLightboxItem {
                    media_key: MediaKey::Disk(disk_img.clone()),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Image,
                    title: "Disk Image".to_string(),
                    subtitle: "1x1 PNG".to_string(),
                    suggested_filename: "disk_pic.png".to_string(),
                    external_url: None,
                    natural_dims: Some((1, 1)),
                    original_fetcher: None,
                    source_item_key: None,
                },
                MediaLightboxItem {
                    media_key: ephem_key.clone(),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Image,
                    title: "Private Image".to_string(),
                    subtitle: "1x1 PNG".to_string(),
                    suggested_filename: "private_pic.png".to_string(),
                    external_url: None,
                    natural_dims: Some((1, 1)),
                    original_fetcher: None,
                    source_item_key: None,
                },
                MediaLightboxItem {
                    media_key: MediaKey::Ephemeral("missing_video_2".to_string()),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Video,
                    title: "Stream Video".to_string(),
                    subtitle: "WEBM".to_string(),
                    suggested_filename: "stream.webm".to_string(),
                    external_url: Some("https://example.test/stream.webm".to_string()),
                    natural_dims: Some((1920, 1080)),
                    original_fetcher: None,
                    source_item_key: None,
                },
            ],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(core.media_lightbox().is_open);
    assert_eq!(core.media_lightbox().index, 0);
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Fit);

    // 3. Toggle Fit <-> 1:1 with `z`, zoom in `+`, zoom out `-`, reset `0`.
    let fx_z = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
        is_input_focused: false,
    });
    assert!(fx_z.key_consumed);
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Actual);

    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("+", DomainKeyCode::Equal),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Custom(125));

    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("-", DomainKeyCode::Minus),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Actual);

    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("0", DomainKeyCode::Digit0),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().zoom, MediaLightboxZoom::Fit);

    // 4. Quick-Save disk image via `S` into saved_media_dir (off-thread via shell_tasks).
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("S", DomainKeyCode::KeyS).with_shift(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    let saved_dir = core
        .settings()
        .profile()
        .effective_saved_media_dir(core.settings());
    let saved_disk = saved_dir.join("disk_pic.png");
    assert!(
        saved_disk.is_file(),
        "S must Quick-Save disk image to saved_media_dir"
    );
    assert_eq!(std::fs::read(&saved_disk).expect("read saved"), TINY_PNG);

    // 5. Step Next (`ArrowRight`) to ephemeral private image and Quick-Save via S.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::ArrowRight, DomainKeyCode::ArrowRight),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 1);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("S", DomainKeyCode::KeyS).with_shift(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    let saved_priv = saved_dir.join("private_pic.png");
    assert!(
        saved_priv.is_file(),
        "S must export ephemeral private image bytes to saved_media_dir"
    );
    assert_eq!(std::fs::read(&saved_priv).expect("read export"), TINY_PNG);

    // 6. Step Next (`l`) to video slide -> Enter delegates playback to external media player.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("l", DomainKeyCode::KeyL),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 2);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: false,
    });
    assert!(
        core.recorded_external_media()
            .iter()
            .any(|u| u == "https://example.test/stream.webm"),
        "Enter on a Video slide in MediaLightbox must delegate to external media player"
    );

    // 7. Wrapping Next via Iced-style unmodified shifted `]` returns to index 0;
    //    Iced-style unmodified shifted `[` wraps back to index 2; Iced-style `o`+Shift launches video.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("]", DomainKeyCode::BracketRight).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 0);
    // Alt+Shift+s Save As in sandbox mode writes directly to default saved_media_dir path off-thread.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("s", DomainKeyCode::KeyS)
            .with_alt()
            .with_shift(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    assert!(
        core.media_lightbox()
            .status_text()
            .is_some_and(|s| s.starts_with("Saved to ")),
        "Alt+Shift+s must complete Save As in sandbox mode"
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("[", DomainKeyCode::BracketLeft).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(core.media_lightbox().index, 2);
    let before_ext = core.recorded_external_media().len();
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.recorded_external_media().len(),
        before_ext + 1,
        "Iced-style Shift+o must delegate Video slide to external media player"
    );

    // 8. Escape dismisses overlay and clears lightweight item list immediately.
    let fx_esc = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(fx_esc.key_consumed);
    assert!(!core.media_lightbox().is_open);
    assert!(core.media_lightbox().items.is_empty());

    // 9. Switching tabs also closes an open lightbox cleanly.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: MediaKey::Disk(disk_img),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Disk Image".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "disk_pic.png".to_string(),
                external_url: None,
                natural_dims: Some((1, 1)),
                original_fetcher: None,
                source_item_key: None,
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(core.media_lightbox().is_open);
    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: false,
            select: false,
        },
    );
    let other_tid = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().root_tabs.last().copied())
        .expect("second tab");
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win1),
        tab_id: other_tid,
    });
    assert!(
        !core.media_lightbox().is_open,
        "SelectTab must dismiss an open MediaLightbox"
    );

    // 10. Closing the owning PrivateWindow dismisses the lightbox, clears private metadata,
    //     and stops intercepting keys in the remaining normal window.
    let priv_win = RuntimeWindowId::unique();
    let mut priv_tree = scry_core::TabTree::new_private_window();
    priv_tree.bump_next_id(core.workspace().next_tab_id());
    let _ = core.workspace_mut().open_window(
        priv_win,
        priv_tree,
        WindowGeometry::default(),
        false,
    );
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(priv_win),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: ephem_key,
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Secret Private".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "secret.png".to_string(),
                external_url: None,
                natural_dims: Some((1, 1)),
                original_fetcher: None,
                source_item_key: None,
            }],
            initial_index: 0,
            is_private: true,
        },
    });
    assert!(core.media_lightbox().is_open);
    assert_eq!(core.media_lightbox().window_id, Some(priv_win));

    // Keys sent to win1 while lightbox is open on priv_win are NOT hijacked.
    let fx_other = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
        is_input_focused: false,
    });
    assert_eq!(
        core.media_lightbox().zoom,
        MediaLightboxZoom::Fit,
        "keys in non-lightbox window must not mutate lightbox zoom"
    );
    let _ = fx_other;

    let _ = core.dispatch(ShellAction::CloseWindow(priv_win));
    assert!(
        !core.media_lightbox().is_open,
        "closing the lightbox's owning window must dismiss MediaLightbox"
    );
    assert!(
        core.media_lightbox().items.is_empty(),
        "closing the private window must clear private MediaLightbox metadata"
    );

    // 11. ActiveModal exclusivity: opening QuickSwitcher while MediaLightbox is open closes
    //     MediaLightbox, and rebound SavedMedia keybinds are honored inside MediaLightbox.
    core.settings_mut()
        .set_stream_keybind(STREAM_ACTION_SAVE_FOCUSED_MEDIA, "Ctrl+Shift+y");
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: MediaKey::Disk(sandbox.path().join("sample_disk.png")),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Rebound Test".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "rebound_pic.png".to_string(),
                external_url: None,
                natural_dims: Some((1, 1)),
                original_fetcher: None,
                source_item_key: None,
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert_eq!(core.active_modal(), ActiveModal::MediaLightbox(win1));
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("Y", DomainKeyCode::KeyY)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    assert!(
        saved_dir.join("rebound_pic.png").is_file(),
        "MediaLightbox must honor user-rebound STREAM_ACTION_SAVE_FOCUSED_MEDIA keybind"
    );

    // Opening QuickSwitcher via QuickSwitcherAction::Open must automatically close MediaLightbox!
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: scry_runtime::QuickSwitcherAction::Open,
    });
    assert_eq!(core.active_modal(), ActiveModal::QuickSwitcher(win1));
    assert!(!core.media_lightbox().is_open);
    assert!(core.quick_switcher().is_open);

    // 12. Opening MediaLightbox with an uncached original + LightboxOriginalFetcher automatically
    //     closes QuickSwitcher, fetches the full original off-thread via shell_tasks, and stores it!
    let fetched_key = MediaKey::Ephemeral("lightbox:fetched_orig".to_string());
    assert!(!core.media_store().is_media_available(fetched_key.clone()));
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![MediaLightboxItem {
                media_key: fetched_key.clone(),
                fallback_thumbnail: None,
                kind: CardMediaTileKind::Image,
                title: "Remote Original".to_string(),
                subtitle: "1x1 PNG".to_string(),
                suggested_filename: "remote_orig.png".to_string(),
                external_url: Some("https://example.test/remote_orig.png".to_string()),
                natural_dims: Some((1, 1)),
                original_fetcher: Some(scry_runtime::LightboxOriginalFetcher::new(|| async {
                    Ok(TINY_PNG.to_vec())
                })),
                source_item_key: None,
            }],
            initial_index: 0,
            is_private: false,
        },
    });
    assert_eq!(core.active_modal(), ActiveModal::MediaLightbox(win1));
    assert!(!core.quick_switcher().is_open);
    assert!(core.media_lightbox().is_loading_original);
    let _ = core.settle().await;
    assert!(!core.media_lightbox().is_loading_original);
    assert_eq!(
        core.media_store().get_private_bytes(&fetched_key).as_deref(),
        Some(TINY_PNG),
        "MediaLightbox must auto-download full original bytes into MediaStore via shell_tasks"
    );

    // Close lightbox cleanly.
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::Close,
    });
    assert!(!core.media_lightbox().is_open);
}

#[tokio::test]
async fn test_unified_saved_media_export_remote_fallback_html_rejection_and_tab_toast() {
    let sandbox = TestSandbox::new("unified_saved_media_export");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    core.set_settle_capture(true);
    let win1 = core.workspace().focused_id().expect("initial window");
    let tab_id = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("active tab");

    // 1. Remote-fetcher fallback with valid PNG succeeds and sets uniform 3s tab toast.
    let _ = core.dispatch(ShellAction::SaveMediaExport(
        scry_runtime::SavedMediaExportRequest {
            tab_id: Some(tab_id),
            cached_key: None,
            fallback_key: None,
            disk_candidates: Vec::new(),
            remote_fetcher: Some(scry_runtime::MediaBytesFetcher::new(|| async {
                Ok(TINY_PNG.to_vec())
            })),
            suggested_filename: "remote_pic.png".to_string(),
            save_as: false,
            from_lightbox: false,
        },
    ));
    let _ = core.settle().await;
    let saved_dir = core
        .settings()
        .profile()
        .effective_saved_media_dir(core.settings());
    assert_eq!(
        std::fs::read(saved_dir.join("remote_pic.png")).expect("read remote saved"),
        TINY_PNG
    );
    assert!(
        core.tab_screenshot_status(tab_id)
            .is_some_and(|s| s.contains("Saved to")),
        "ShellCore must publish uniform 3s status toast after SavedMedia export"
    );

    // 2. Remote-fetcher returning an HTML challenge page is rejected by magic-byte verification.
    let _ = core.dispatch(ShellAction::SaveMediaExport(
        scry_runtime::SavedMediaExportRequest {
            tab_id: Some(tab_id),
            cached_key: None,
            fallback_key: None,
            disk_candidates: Vec::new(),
            remote_fetcher: Some(scry_runtime::MediaBytesFetcher::new(|| async {
                Ok(b"<html><body>Just a moment...</body></html>".to_vec())
            })),
            suggested_filename: "challenge.png".to_string(),
            save_as: false,
            from_lightbox: false,
        },
    ));
    let _ = core.settle().await;
    assert!(
        !saved_dir.join("challenge.png").exists(),
        "HTML challenge bytes must never be written to SavedMedia"
    );
    assert!(
        core.tab_screenshot_status(tab_id)
            .is_some_and(|s| s.contains("Save failed")),
        "Rejected payload must surface error in uniform tab toast"
    );

    // 3. `disk_candidates` hit succeeds off-thread without needing cached_key or remote_fetcher.
    let cand_path = sandbox.path().join("disk_candidate_src.png");
    std::fs::write(&cand_path, TINY_PNG).expect("write disk candidate");
    let _ = core.dispatch(ShellAction::SaveMediaExport(
        scry_runtime::SavedMediaExportRequest {
            tab_id: Some(tab_id),
            cached_key: None,
            fallback_key: None,
            disk_candidates: vec![cand_path],
            remote_fetcher: None,
            suggested_filename: "from_candidate.png".to_string(),
            save_as: false,
            from_lightbox: false,
        },
    ));
    let _ = core.settle().await;
    assert_eq!(
        std::fs::read(saved_dir.join("from_candidate.png")).expect("read candidate saved"),
        TINY_PNG
    );

    // 4. Native Save As picker flow: SaveMediaAs emits picker, cancel (`path: None`) writes nothing,
    //    and confirming (`path: Some(dest)`) writes atomically to the chosen explicit path.
    let mut non_sandbox_profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    non_sandbox_profile.is_sandboxed = false;
    let router2 = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let mut boot2 = ShellBoot::new(non_sandbox_profile, router2);
    boot2.capabilities.native_file_dialogs = true;
    let (mut core2, _) = ShellCore::boot(boot2);
    // Cancel flow:
    let fx_cancel = core2.dispatch(ShellAction::SaveMediaExport(
        scry_runtime::SavedMediaExportRequest {
            tab_id: None,
            cached_key: None,
            fallback_key: None,
            disk_candidates: Vec::new(),
            remote_fetcher: Some(scry_runtime::MediaBytesFetcher::new(|| async {
                Ok(TINY_PNG.to_vec())
            })),
            suggested_filename: "cancel_me.png".to_string(),
            save_as: true,
            from_lightbox: false,
        },
    ));
    let cancel_id = match fx_cancel.settings_pickers.first() {
        Some(scry_runtime::SettingsPickerKind::SaveMediaAs { export_id, .. }) => *export_id,
        other => panic!("expected SaveMediaAs picker, got {other:?}"),
    };
    let _ = core2.dispatch(ShellAction::SavedMediaAsPicked {
        export_id: cancel_id,
        path: None,
    });
    assert!(!saved_dir.join("cancel_me.png").exists());

    // Confirm flow:
    let explicit_dest = sandbox.path().join("explicit_save_as_dest.png");
    let fx_ok = core2.dispatch(ShellAction::SaveMediaExport(
        scry_runtime::SavedMediaExportRequest {
            tab_id: None,
            cached_key: None,
            fallback_key: None,
            disk_candidates: Vec::new(),
            remote_fetcher: Some(scry_runtime::MediaBytesFetcher::new(|| async {
                Ok(TINY_PNG.to_vec())
            })),
            suggested_filename: "confirm_me.png".to_string(),
            save_as: true,
            from_lightbox: false,
        },
    ));
    let ok_id = match fx_ok.settings_pickers.first() {
        Some(scry_runtime::SettingsPickerKind::SaveMediaAs { export_id, .. }) => *export_id,
        other => panic!("expected SaveMediaAs picker, got {other:?}"),
    };
    core2.set_settle_capture(true);
    let _ = core2.dispatch(ShellAction::SavedMediaAsPicked {
        export_id: ok_id,
        path: Some(explicit_dest.clone()),
    });
    let _ = core2.settle().await;
    assert_eq!(
        std::fs::read(&explicit_dest).expect("read explicit save_as"),
        TINY_PNG
    );
}

#[tokio::test]
async fn media_lightbox_open_external_video_skips_thumbnail_and_streams_external_url() {
    let sandbox = TestSandbox::new("lightbox_video_skip_thumb");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // 1. Undownloaded video whose `media_key` is a disk thumbnail matching `fallback_thumbnail`:
    //    pressing `O` must NOT pass the `.png` thumbnail to the external player; it must stream
    //    `external_url`.
    let thumb_path = sandbox.path().join("video_poster_thumb.png");
    std::fs::write(&thumb_path, TINY_PNG).expect("write poster thumb");
    let thumb_key = MediaKey::Disk(thumb_path.clone());

    // 2. Downloaded video whose `media_key` is a distinct local `.mp4` file:
    //    pressing `O` must open the local video file directly.
    let local_video_path = sandbox.path().join("downloaded_clip.mp4");
    std::fs::write(&local_video_path, b"ftypmp42").expect("write local video");
    let local_video_key = MediaKey::Disk(local_video_path.clone());

    // 3. Private-tab undownloaded video whose `media_key` is an ephemeral thumbnail in private bytes:
    //    pressing `O` must skip the thumbnail bytes and stream `external_url`.
    let priv_thumb_key = MediaKey::Ephemeral("priv_video_thumb".to_string());
    core.media_store_mut()
        .store_private_bytes(&priv_thumb_key, TINY_PNG.to_vec());

    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![
                MediaLightboxItem {
                    media_key: thumb_key.clone(),
                    fallback_thumbnail: Some(thumb_key.clone()),
                    kind: CardMediaTileKind::Video,
                    title: "Remote Video".to_string(),
                    subtitle: "v.redd.it".to_string(),
                    suggested_filename: "remote.mp4".to_string(),
                    external_url: Some("https://v.redd.it/abc123/DASHPlaylist.mpd".to_string()),
                    natural_dims: Some((1280, 720)),
                    original_fetcher: None,
                    source_item_key: None,
                },
                MediaLightboxItem {
                    media_key: local_video_key,
                    fallback_thumbnail: Some(thumb_key),
                    kind: CardMediaTileKind::Video,
                    title: "Local Video".to_string(),
                    subtitle: "cached".to_string(),
                    suggested_filename: "local.mp4".to_string(),
                    external_url: Some("https://example.test/remote.mp4".to_string()),
                    natural_dims: Some((1280, 720)),
                    original_fetcher: None,
                    source_item_key: None,
                },
                MediaLightboxItem {
                    media_key: priv_thumb_key.clone(),
                    fallback_thumbnail: Some(priv_thumb_key),
                    kind: CardMediaTileKind::Video,
                    title: "Private Remote Video".to_string(),
                    subtitle: "private".to_string(),
                    suggested_filename: "priv.mp4".to_string(),
                    external_url: Some("https://i.4cdn.org/gif/12345.webm".to_string()),
                    natural_dims: Some((1280, 720)),
                    original_fetcher: None,
                    source_item_key: None,
                },
            ],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(core.media_lightbox().is_open);

    // Slide 0: undownloaded disk-thumbnail video -> both `O` and `Enter` must stream DASHPlaylist.mpd,
    // not thumb_path; and `S` must NOT silently save PNG thumbnail bytes as `.mp4`.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.recorded_external_media().last().map(String::as_str),
        Some("https://v.redd.it/abc123/DASHPlaylist.mpd"),
        "O on undownloaded video must stream external_url instead of opening the poster thumbnail"
    );
    let before_enter = core.recorded_external_media().len();
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: false,
    });
    assert_eq!(core.recorded_external_media().len(), before_enter + 1);
    assert_eq!(
        core.recorded_external_media().last().map(String::as_str),
        Some("https://v.redd.it/abc123/DASHPlaylist.mpd"),
        "Enter on undownloaded video must also stream external_url instead of the poster thumbnail"
    );
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::SaveQuick,
    });
    let _ = core.settle().await;
    assert!(
        !sandbox.path().join("saved_media").join("remote.mp4").exists(),
        "SaveQuick on undownloaded video with no original_fetcher must not save poster thumbnail bytes as remote.mp4"
    );

    // Slide 1: downloaded local video -> must open local_video_path.
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::Next,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.recorded_external_media().last().map(String::as_str),
        Some(local_video_path.to_string_lossy().as_ref()),
        "O on downloaded video must open the local video file"
    );

    // Slide 2: private-tab undownloaded ephemeral-thumbnail video -> must stream external_url.
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::Next,
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("O", DomainKeyCode::KeyO).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        core.recorded_external_media().last().map(String::as_str),
        Some("https://i.4cdn.org/gif/12345.webm"),
        "O on private-tab undownloaded video must stream external_url instead of staging thumbnail bytes"
    );
}

#[tokio::test]
async fn media_lightbox_navigation_syncs_originating_tab_focus_and_scroll() {
    use scry_plugin_chan::ChanPlugin;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    let sandbox = TestSandbox::new("lightbox_nav_sync_focus");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(ChanPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // Open a Chan thread tab via ModifyTab::AddTab.
    let chan_route = scry_runtime::PluginRoute::from_typed(
        "chan",
        scry_runtime::PluginRouteMeta {
            canonical_uri: Some("https://boards.4chan.org/g/thread/100".to_string()),
            default_title: "/g/ #100".to_string(),
            display_type: "Thread".to_string(),
            icon: String::new(),
        },
        &scry_plugin_chan::model::tab::ChanRoute::Thread {
            site: "4chan".to_string(),
            board_code: "g".to_string(),
            thread_no: 100,
            title: "/g/ #100".to_string(),
        },
    )
    .expect("encode chan thread route");
    let _ = core.dispatch(ShellAction::ModifyTab {
        window_id: win1,
        op: scry_core::TabModifyOp::AddTab {
            parent_id: None,
            kind: scry_core::ShellTabKind::View(chan_route),
            title: "/g/ #100".to_string(),
            select: true,
            force_private: false,
        },
    });
    let tab_id = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("active chan tab");

    // Populate thread data directly in the Chan plugin session (100 = image, 101 = text, 102 = image).
    let sess = core
        .router_mut()
        .plugin_tabs_mut::<ChanPlugin>("chan")
        .expect("chan plugin tabs")
        .entry_or_default(tab_id, false);
    sess.set_thread_data(Some(Thread::new(vec![
        Post {
            no: 100,
            tim: Some(1000),
            filename: Some("first".to_string()),
            ext: Some(".png".to_string()),
            ..Default::default()
        },
        Post {
            no: 101,
            com: Some("text only".to_string()),
            ..Default::default()
        },
        Post {
            no: 102,
            tim: Some(1002),
            filename: Some("second".to_string()),
            ext: Some(".png".to_string()),
            ..Default::default()
        },
    ])));
    sess.focus_item(0);

    // Open MediaLightbox with slides for post 100 and post 102.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![
                MediaLightboxItem {
                    media_key: MediaKey::Ephemeral("lb_sync_100".to_string()),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Image,
                    title: "Post 100".to_string(),
                    subtitle: String::new(),
                    suggested_filename: "first.png".to_string(),
                    external_url: None,
                    natural_dims: Some((100, 100)),
                    original_fetcher: None,
                    source_item_key: Some(100),
                },
                MediaLightboxItem {
                    media_key: MediaKey::Ephemeral("lb_sync_102".to_string()),
                    fallback_thumbnail: None,
                    kind: CardMediaTileKind::Image,
                    title: "Post 102".to_string(),
                    subtitle: String::new(),
                    suggested_filename: "second.png".to_string(),
                    external_url: None,
                    natural_dims: Some((100, 100)),
                    original_fetcher: None,
                    source_item_key: Some(102),
                },
            ],
            initial_index: 0,
            is_private: false,
        },
    });

    // Navigate to slide 1 (post 102) -> active Chan tab focus must advance to index 2 (post 102)
    // and emit a ScrollIntent aligning to item_key 102!
    let fx_next = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::Next,
    });
    assert!(
        fx_next.scroll_intents.iter().any(|(_, intents)| {
            intents.iter().any(|si| {
                si.tab_id == tab_id
                    && matches!(
                        si.op,
                        scry_runtime::ScrollOp::AlignItem { item_key: 102, .. }
                    )
            })
        }),
        "Next in MediaLightbox must emit ScrollIntent for post 102, got {:?}",
        fx_next.scroll_intents
    );
    let focused_after_next = core
        .router()
        .plugin_tabs::<ChanPlugin>("chan")
        .and_then(|ts| ts.get(tab_id))
        .map(|s| s.focused_idx());
    assert_eq!(
        focused_after_next,
        Some(2),
        "Active tab must focus post 102 (index 2) after navigating to its slide in MediaLightbox"
    );

    // JumpTo slide 0 (post 100) -> active Chan tab focus must jump back to index 0 (post 100),
    // then JumpTo slide 1 (post 102) -> returns to index 2.
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::JumpTo(0),
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanPlugin>("chan")
            .and_then(|ts| ts.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(0),
        "JumpTo(0) from filmstrip must focus post 100 (index 0)"
    );
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::JumpTo(1),
    });
    assert_eq!(
        core.router()
            .plugin_tabs::<ChanPlugin>("chan")
            .and_then(|ts| ts.get(tab_id))
            .map(|s| s.focused_idx()),
        Some(2),
        "JumpTo(1) from filmstrip must focus post 102 (index 2)"
    );

    // Dismiss lightbox -> focus remains on post 102 (index 2).
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::Close,
    });
    assert!(!core.media_lightbox().is_open);
    let focused_after_close = core
        .router()
        .plugin_tabs::<ChanPlugin>("chan")
        .and_then(|ts| ts.get(tab_id))
        .map(|s| s.focused_idx());
    assert_eq!(focused_after_close, Some(2));
}

#[tokio::test]
async fn media_lightbox_filmstrip_toggle_single_item_autohide_and_private_isolation() {
    let sandbox = TestSandbox::new("lightbox_filmstrip_e2e");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    let mk_item = |key: &str| MediaLightboxItem {
        media_key: MediaKey::Ephemeral(key.to_string()),
        fallback_thumbnail: None,
        kind: CardMediaTileKind::Image,
        title: key.to_string(),
        subtitle: String::new(),
        suggested_filename: format!("{key}.png"),
        external_url: None,
        natural_dims: Some((100, 100)),
        original_fetcher: None,
        source_item_key: None,
    };

    // 1. Single-item lightbox auto-hides the filmstrip even though default preference is true.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![mk_item("single_0")],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(core.media_lightbox().filmstrip_open);
    assert!(
        !core.media_lightbox().show_filmstrip(),
        "Filmstrip must auto-hide when lightbox has <= 1 item"
    );

    // 2. Multi-item lightbox shows the filmstrip by default; pressing `f` toggles it off and persists.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![mk_item("multi_0"), mk_item("multi_1"), mk_item("multi_2")],
            initial_index: 0,
            is_private: false,
        },
    });
    assert!(core.media_lightbox().show_filmstrip());
    let fx_f = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF),
        is_input_focused: false,
    });
    assert!(fx_f.key_consumed);
    assert!(!core.media_lightbox().show_filmstrip());
    assert!(
        !core.settings().shell_settings().lightbox_filmstrip_open,
        "Non-private filmstrip toggle must persist to ShellSettings"
    );

    // 3. Re-toggling inside a PrivateTab lightbox updates UI state without mutating ShellSettings.
    let _ = core.dispatch(ShellAction::OpenMediaLightbox {
        window_id: Some(win1),
        request: MediaLightboxRequest {
            items: vec![mk_item("priv_0"), mk_item("priv_1")],
            initial_index: 0,
            is_private: true,
        },
    });
    assert!(!core.media_lightbox().show_filmstrip());
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::ToggleFilmstrip,
    });
    assert!(core.media_lightbox().show_filmstrip());
    assert!(
        !core.settings().shell_settings().lightbox_filmstrip_open,
        "PrivateTab filmstrip toggle must NOT overwrite persisted ShellSettings"
    );

    // 4. JumpTo selects the clicked slide directly.
    let _ = core.dispatch(ShellAction::MediaLightbox {
        window_id: Some(win1),
        action: MediaLightboxAction::JumpTo(1),
    });
    assert_eq!(core.media_lightbox().index, 1);
}

}
