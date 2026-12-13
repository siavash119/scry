//! Regression tests for cold-start stale-cache media hydration across X (For You & Thread)
//! and Reddit tabs: when cold-starting to another tab and switching to a restored X or Reddit
//! tab whose SQLite cache is stale (> `auto_refresh_stale_pages_mins`), missing thumbnails for
//! hydrated cached posts must download immediately on the FIRST visit without having to leave
//! the tab and revisit it.

#![cfg(all(feature = "chan", feature = "x", feature = "reddit"))]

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
