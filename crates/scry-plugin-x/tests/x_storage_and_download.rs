#![recursion_limit = "512"]

use scry_core::TestSandbox;
use scry_plugin_x::model::post::{
    ConversationThreadData, XAuthor, XMediaAttachment, XMediaKind, XPost,
};
use scry_plugin_x::{RetentionPolicy, XStore};

fn sample_post(status_id: u64, handle: &str, text: &str, created_at_unix: i64) -> XPost {
    XPost {
        status_id,
        author: XAuthor {
            rest_id: format!("u_{status_id}"),
            name: format!("Name {handle}"),
            handle: handle.to_string(),
            avatar_url: None,
            bio: String::new(),
            verified: false,
            protected: false,
        },
        text: text.to_string(),
        is_note_tweet: false,
        created_at_unix,
        created_at_display: "2026-11-28 05:00 UTC".to_string(),
        in_reply_to_status_id: None,
        in_reply_to_handle: None,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: vec![XMediaAttachment {
            media_id: format!("m_{status_id}"),
            kind: XMediaKind::Image,
            thumb_url: format!("https://pbs.twimg.com/media/m_{status_id}?format=png&name=small"),
            full_urls: vec![
                format!("https://pbs.twimg.com/media/m_{status_id}?format=png&name=orig"),
                format!("https://pbs.twimg.com/media/m_{status_id}?format=png&name=4096x4096"),
                format!("https://pbs.twimg.com/media/m_{status_id}?format=png&name=large"),
            ],
            video_mp4_url: None,
            alt_text: None,
            width: Some(800),
            height: Some(600),
            thumb_key: None,
            full_key: None,
        }],
        quoted_post: None,
        poll: None,
        reply_count: 1,
        repost_count: 2,
        like_count: 3,
        bookmark_count: 0,
        view_count: Some(10),
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        is_tombstone: false,
        deleted: false,
    }
}

fn sample_thread(focal_id: u64, reply_id: u64, text: &str, ts: i64) -> ConversationThreadData {
    let focal = sample_post(focal_id, "focal_dev", text, ts);
    let mut reply = sample_post(reply_id, "reply_dev", &format!("Reply to {focal_id}"), ts + 10);
    reply.in_reply_to_status_id = Some(focal_id);
    reply.in_reply_to_handle = Some("focal_dev".to_string());
    ConversationThreadData {
        focal_status_id: focal_id,
        ancestors: Vec::new(),
        focal_post: Some(focal),
        replies: vec![(reply, 1)],
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    }
}

#[test]
fn store_enforces_wal_mode_and_three_retention_policies_with_age_and_budget_eviction() {
    let sandbox = TestSandbox::new("x_store_retention_policies");
    let data_dir = sandbox.join("plugins").join("x");
    let store = XStore::new(&data_dir);

    let now: i64 = 1_800_000_000;
    let forty_days_ago = now - (40 * 86_400);

    // 1. PinnedOnly: unpinned thread ingest must not create x_store.db or write rows
    let unpinned_skipped = sample_thread(10, 11, "RAM only thread", now);
    store
        .ingest_thread(&unpinned_skipped, RetentionPolicy::ArchivedOnly, false, now)
        .expect("pinned_only skip");
    assert!(
        !store.db_path().exists(),
        "PinnedOnly must not touch SQLite when ingesting unpinned data"
    );

    // 2. RollingWithPinned: ingest old unpinned thread (40d ago), two recent unpinned threads,
    //    and one old PinnedArchive thread (40d ago, pinned = true).
    let old_rolling = sample_thread(100, 101, "Old rolling thread", forty_days_ago);
    store
        .ingest_thread(
            &old_rolling,
            RetentionPolicy::RollingWithArchived,
            false,
            forty_days_ago,
        )
        .expect("ingest old rolling");
    store
        .write_thumb_bytes(100, "m_100", "png", &[0x89, b'P', b'N', b'G'], false, forty_days_ago)
        .expect("write old rolling thumb");

    assert_eq!(
        store.journal_mode().expect("wal mode").to_ascii_lowercase(),
        "wal",
        "x_store.db must run in SQLite WAL journal mode"
    );

    let old_pinned = sample_thread(200, 201, "Old pinned archive thread", forty_days_ago);
    store
        .ingest_thread(
            &old_pinned,
            RetentionPolicy::RollingWithArchived,
            true,
            forty_days_ago,
        )
        .expect("ingest old pinned");
    let pinned_thumb = store
        .write_thumb_bytes(
            200,
            "m_200",
            "png",
            &[0x89, b'P', b'N', b'G', 1, 2, 3, 4],
            true,
            forty_days_ago,
        )
        .expect("write pinned thumb");

    let recent_a = sample_thread(300, 301, "Recent rolling A", now - 3600);
    store
        .ingest_thread(
            &recent_a,
            RetentionPolicy::RollingWithArchived,
            false,
            now - 3600,
        )
        .expect("ingest recent A");
    let mut big_thumb_a = vec![0x89, b'P', b'N', b'G'];
    big_thumb_a.resize(600 * 1024, 0xAA);
    let thumb_a_path = store
        .write_thumb_bytes(300, "m_300", "png", &big_thumb_a, false, now - 3600)
        .expect("write thumb A");

    let recent_b = sample_thread(400, 401, "Recent rolling B", now - 60);
    store
        .ingest_thread(
            &recent_b,
            RetentionPolicy::RollingWithArchived,
            false,
            now - 60,
        )
        .expect("ingest recent B");
    let mut big_thumb_b = vec![0x89, b'P', b'N', b'G'];
    big_thumb_b.resize(600 * 1024, 0xBB);
    let thumb_b_path = store
        .write_thumb_bytes(400, "m_400", "png", &big_thumb_b, false, now - 60)
        .expect("write thumb B");

    // Prune with max_age_days = 30 and max_size_bytes = 800 KiB:
    // - old_rolling (100) evicted by age (> 30d)
    // - recent_a (300, 600 KiB) evicted by size budget (600 + 600 > 800 KiB, oldest unpinned first)
    // - recent_b (400, 600 KiB) kept (fits under 800 KiB)
    // - old_pinned (200) EXEMPT despite being 40 days old!
    store
        .prune_rolling_cache_with_budget_bytes(now, 30, 800 * 1024)
        .expect("prune rolling cache");

    assert!(
        store.load_thread(100).expect("q100").is_none(),
        "40-day-old RollingCache thread must be pruned beyond 30-day max age"
    );
    assert!(
        store.load_thread(300).expect("q300").is_none(),
        "oldest unpinned RollingCache thread exceeding byte budget must be evicted"
    );
    assert!(
        !thumb_a_path.exists(),
        "evicted RollingCache thumbnail file must be removed from disk"
    );
    assert!(
        store.load_thread(400).expect("q400").is_some(),
        "newest RollingCache thread within disk budget must remain cached"
    );
    assert!(thumb_b_path.exists());

    let loaded_pinned = store
        .load_thread(200)
        .expect("q200")
        .expect("PinnedArchive must survive age and size eviction");
    assert!(loaded_pinned.pinned);
    assert_eq!(
        loaded_pinned.thread.focal_post.as_ref().unwrap().text,
        "Old pinned archive thread"
    );
    assert!(pinned_thumb.exists(), "PinnedArchive media must remain on disk");

    // 3. ArchiveEverything: every ingested thread/post is automatically stored with pinned = true
    let archive_all = sample_thread(500, 501, "ArchiveEverything post", forty_days_ago);
    store
        .ingest_thread(
            &archive_all,
            RetentionPolicy::ArchiveEverything,
            false,
            forty_days_ago,
        )
        .expect("ingest archive_everything");
    store
        .prune_rolling_cache_with_budget_bytes(now, 1, 1)
        .expect("aggressive prune");
    let loaded_500 = store
        .load_thread(500)
        .expect("q500")
        .expect("ArchiveEverything thread must be pinned and eviction-exempt");
    assert!(loaded_500.pinned);
}

#[test]
fn pinned_archive_refresh_preserves_tombstoned_omitted_and_not_found_posts_with_deleted_flag() {
    let sandbox = TestSandbox::new("x_store_ghost_post_preservation");
    let store = XStore::new(sandbox.join("plugins").join("x"));
    let now: i64 = 1_800_000_000;

    let mut original = sample_thread(700, 701, "Important focal post text", now);
    let mut second_reply = sample_post(702, "carol_sec", "Second archived reply", now + 20);
    second_reply.in_reply_to_status_id = Some(700);
    original.replies.push((second_reply, 1));

    store
        .ingest_thread(&original, RetentionPolicy::ArchiveEverything, true, now)
        .expect("initial archive ingest");
    let thumb_701 = store
        .write_thumb_bytes(701, "m_701", "png", &[0x89, b'P', b'N', b'G'], true, now)
        .expect("thumb 701");

    // Remote refresh:
    // - Reply 701 comes back as a TweetTombstone ("This Post is unavailable.", empty media)
    // - Reply 702 is silently omitted from remote response
    // - New reply 703 appears live
    let mut tombstoned_701 = sample_post(701, "unavailable", "This Post is unavailable.", 0);
    tombstoned_701.media.clear();
    tombstoned_701.is_tombstone = true;
    let mut new_reply_703 = sample_post(703, "dave_live", "Brand new reply 703", now + 30);
    new_reply_703.in_reply_to_status_id = Some(700);

    let refreshed_remote = ConversationThreadData {
        focal_status_id: 700,
        ancestors: Vec::new(),
        focal_post: original.focal_post.clone(),
        replies: vec![(tombstoned_701, 1), (new_reply_703, 1)],
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };

    let merged = store
        .ingest_thread(
            &refreshed_remote,
            RetentionPolicy::RollingWithArchived,
            false,
            now + 60,
        )
        .expect("refresh pinned thread");

    let r701 = merged.find_post(701).expect("reply 701 preserved");
    assert!(r701.deleted, "tombstoned reply in PinnedArchive must be marked deleted");
    assert!(!r701.is_tombstone);
    assert_eq!(r701.text, "Reply to 700", "original archived text must be preserved");
    assert_eq!(r701.author.handle, "reply_dev", "original author must be preserved");
    assert_eq!(r701.media.len(), 1, "original media metadata must be preserved");
    assert!(thumb_701.exists(), "original cached media file must remain on disk");

    let r702 = merged.find_post(702).expect("omitted reply 702 preserved");
    assert!(r702.deleted, "omitted reply in PinnedArchive must be marked deleted");
    assert_eq!(r702.text, "Second archived reply");

    let r703 = merged.find_post(703).expect("new reply 703 added");
    assert!(!r703.deleted);

    // Full remote 404 / NotFound on PinnedArchive thread marks focal post deleted without purging
    let after_404 = store
        .mark_pinned_thread_remotely_deleted(700, now + 120)
        .expect("mark 404")
        .expect("pinned thread still exists");
    let fp = after_404.thread.focal_post.as_ref().expect("focal preserved");
    assert!(fp.deleted, "404 on PinnedArchive thread must mark focal post deleted");
    assert_eq!(fp.text, "Important focal post text");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_download_archives_thread_verifies_orig_fallback_and_mp4_with_zero_cdn_cookies() {
    use std::sync::{Arc, Mutex};
    use base64::Engine as _;
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::XPlugin;
    use scry_runtime::{RuntimeRouter, ShellProfile, resolve_and_dispatch_cli};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let sandbox = TestSandbox::new("x_cli_download_seam");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    // Seed authenticated .x.com cookies in XPlugin's isolated cookies.json
    let x_data_dir = sandbox.join("data").join("plugins").join("x");
    std::fs::create_dir_all(&x_data_dir).expect("mkdir");
    let cstore = scry_plugin_x::XCookieStore::load_from_path(x_data_dir.join("cookies.json"));
    cstore.import_from_raw_str(
        "Cookie: auth_token=cli_secret_auth; ct0=cli_csrf_tok; twid=u%3D42",
        false,
    );
    cstore.save().expect("save cookies");

    // Separate CDN mock server from API mock server so we can assert ZERO cookies/auth leak to CDN!
    type CdnReqEntry = (String, Vec<(String, String)>);
    let cdn_requests: Arc<Mutex<Vec<CdnReqEntry>>> = Arc::new(Mutex::new(Vec::new()));
    let cdn_req_clone = Arc::clone(&cdn_requests);
    let cdn_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind cdn");
    let cdn_addr = cdn_listener.local_addr().expect("cdn addr");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = cdn_listener.accept().await {
            let log = Arc::clone(&cdn_req_clone);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16_384];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let raw = String::from_utf8_lossy(&buf[..n]);
                let mut lines = raw.split("\r\n");
                let req_line = lines.next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut headers = Vec::new();
                for line in lines {
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                    }
                }
                log.lock().expect("lock").push((path.clone(), headers));

                // Fallback verification test:
                // - `name=orig` -> 404 Not Found
                // - `name=4096x4096` -> 200 OK with HTML/corrupt non-image bytes (must fail verification!)
                // - `name=large` -> 200 OK with valid PNG signature
                // - `name=small` -> 200 OK with valid PNG signature
                // - `1080p.mp4` -> 200 OK with valid ISO BMFF `ftyp` MP4 bytes
                let (status, ct, body): (u16, &str, Vec<u8>) = if path.contains("name=orig") {
                    (404, "text/plain", b"not found".to_vec())
                } else if path.contains("name=4096x4096") {
                    (200, "text/html", b"<html>corrupt gateway error</html>".to_vec())
                } else if path.contains("name=large") {
                    (200, "image/png", vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, b'L'])
                } else if path.ends_with("1080p.mp4") {
                    (200, "video/mp4", b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec())
                } else {
                    (200, "image/png", vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, b'S'])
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

    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    );

    let api_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind api");
    let api_addr = api_listener.local_addr().expect("api addr");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = api_listener.accept().await {
            let html = signing_html.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let raw = String::from_utf8_lossy(&buf[..n]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = path.split('?').next().unwrap_or(path);
                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.into_bytes()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.ends_with("/TweetDetail") => {
                        let detail = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [{
                                            "entryId": "tweet-200",
                                            "content": {
                                                "entryType": "TimelineTimelineItem",
                                                "itemContent": {
                                                    "itemType": "TimelineTweet",
                                                    "tweet_results": {
                                                        "result": {
                                                            "__typename": "Tweet",
                                                            "rest_id": "200",
                                                            "core": {"user_results": {"result": {"rest_id": "u2", "legacy": {"name": "CLI Author", "screen_name": "cli_rust", "description": ""}}}},
                                                            "legacy": {
                                                                "id_str": "200",
                                                                "full_text": "CLI archived post with photo & video",
                                                                "created_at": "Sat Nov 28 05:02:00 +0000 2026",
                                                                "extended_entities": {
                                                                    "media": [
                                                                        {"id_str": "img_a", "type": "photo", "media_url_https": "https://pbs.twimg.com/media/img_a.png", "original_info": {"width": 1600, "height": 1200}},
                                                                        {"id_str": "vid_b", "type": "video", "media_url_https": "https://pbs.twimg.com/ext_tw_video_thumb/vid_b.png", "original_info": {"width": 1920, "height": 1080}, "video_info": {
                                                                            "variants": [
                                                                                {"content_type": "application/x-mpegURL", "url": "https://video.twimg.com/ext_tw_video/master.m3u8"},
                                                                                {"bitrate": 500000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext_tw_video/360p.mp4"},
                                                                                {"bitrate": 2500000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext_tw_video/1080p.mp4"}
                                                                            ]
                                                                        }}
                                                                    ]
                                                                }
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
                        (200, "application/json", detail.to_string().into_bytes())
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

    let api_base = format!("http://{api_addr}");
    let cdn_base = format!("http://{cdn_addr}");
    let mut endpoints = XEndpoints::with_loopback_base(&api_base);
    endpoints.pbs_origin = cdn_base.clone();
    endpoints.video_origin = cdn_base;

    let router = RuntimeRouter::new().with_plugin(XPlugin::new().with_endpoints(endpoints));
    let args = vec![
        "x".to_string(),
        "download".to_string(),
        "https://fxtwitter.com/cli_rust/status/200".to_string(),
    ];
    let res = resolve_and_dispatch_cli(&router, profile, &args);
    assert!(res.is_ok(), "scry x download failed: {res:?}");

    // 1. Verify PinnedArchive thread + `:small` thumbs + `:orig` fallback (`large`) + `1080p.mp4`
    let store = XStore::new(&x_data_dir);
    let cached = store
        .load_thread(200)
        .expect("load 200")
        .expect("thread 200 archived");
    assert!(cached.pinned, "scry x download must pin thread in PinnedArchive");
    assert!(cached.media_thumbs.contains_key("img_a"));
    assert!(cached.media_thumbs.contains_key("vid_b"));
    let orig_img_path = cached
        .media_origs
        .get("img_a")
        .and_then(|k| k.as_disk_path())
        .expect("verified fallback image on disk");
    assert_eq!(
        std::fs::read(orig_img_path).expect("read img").last().copied(),
        Some(b'L'),
        ":orig -> 4096x4096 (corrupt) -> large fallback must save verified :large image"
    );
    let orig_vid_path = cached
        .media_origs
        .get("vid_b")
        .and_then(|k| k.as_disk_path())
        .expect("verified highest-bitrate mp4 on disk");
    assert!(
        orig_vid_path.to_string_lossy().ends_with("1080p.mp4"),
        "highest-bitrate progressive .mp4 must be archived: {}",
        orig_vid_path.display()
    );

    // 2. Verify ZERO cookies or Authorization headers were sent to CDN (`pbs` / `video`)!
    let logged = cdn_requests.lock().expect("cdn log");
    assert!(!logged.is_empty());
    for (req_path, headers) in logged.iter() {
        for (hk, hv) in headers {
            assert_ne!(
                hk, "cookie",
                "CDN request {req_path} leaked Cookie header: {hv}"
            );
            assert_ne!(
                hk, "authorization",
                "CDN request {req_path} leaked Authorization header: {hv}"
            );
        }
    }
}

#[test]
fn core_exposes_declarative_storage_settings_and_enforces_auto_pin_and_pinned_only_modes() {
    use scry_core::PluginTabStore;
    use scry_plugin_x::{RetentionPolicy, XMessage, XPlugin};
    use scry_runtime::{
        MediaStore, PluginCore, PluginStateRef, PluginTopology, PluginUpdateContext,
        ShellWorkspace,
    };

    let sandbox = TestSandbox::new("x_core_storage_settings");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let pctx = profile.plugin_context("x");

    let mut core = XPlugin::new();
    let mut tabs = PluginTabStore::new();
    let _ = core.init(&pctx, Default::default(), &mut tabs);

    // Verify declarative `Archiving & Storage` and aligned XPlugin section labels are registered
    let sections = core.settings_sections();
    assert_eq!(
        sections
            .iter()
            .map(|s| (s.id.as_str(), s.label.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("reading", "Reading"),
            ("session", "Session & Auth"),
            ("storage", "Archiving & Storage"),
            ("filters", "Filters"),
        ],
        "XPlugin must contribute aligned settings section labels, got: {sections:?}"
    );
    let spec = core.settings_section_spec("storage");
    assert!(!spec.cards.is_empty());

    // Mutate settings via declarative messages
    let mut media = MediaStore::new();
    let workspace = ShellWorkspace::new();
    let uctx = PluginUpdateContext::default();
    let _ = core.update(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", None, &[]),
            media: &mut media,
        },
        XMessage::SetRetentionPolicy(RetentionPolicy::ArchivedOnly),
    );
    assert_eq!(
        core.effective_archive_settings().retention_policy,
        RetentionPolicy::ArchivedOnly
    );
    assert!(!core.settings().archive_override.inherit_global);

    let _ = core.update(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", None, &[]),
            media: &mut media,
        },
        XMessage::ToggleArchiveFullMediaByDefault(true),
    );
    assert!(core.effective_archive_settings().archive_full_media_by_default);

    let _ = core.update(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", None, &[]),
            media: &mut media,
        },
        XMessage::StepRollingMaxAgeDays(15),
    );
    assert_eq!(core.effective_archive_settings().rolling_max_age_days, 45);

    let _ = core.update(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", None, &[]),
            media: &mut media,
        },
        XMessage::StepRollingMaxSizeMib(-512),
    );
    assert_eq!(core.effective_archive_settings().rolling_max_size_mib, 1536);
}

#[cfg(all(feature = "iced", feature = "egui"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dual_frontend_offline_first_private_tab_zero_disk_pin_action_and_ghost_post_badge() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use base64::Engine as _;
    use scry_core::ShellCommand;
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::{RetentionPolicy, XMessage, XPlugin, X_PLUGIN_ID};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let remote_deleted = Arc::new(AtomicBool::new(false));
    let remote_deleted_srv = Arc::clone(&remote_deleted);

    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    );

    let img_small = {
        let img = image::RgbaImage::from_pixel(32, 24, image::Rgba([40, 120, 200, 255]));
        let mut c = std::io::Cursor::new(Vec::new());
        img.write_to(&mut c, image::ImageFormat::Png).expect("png");
        c.into_inner()
    };
    let img_large = {
        let img = image::RgbaImage::from_pixel(640, 480, image::Rgba([200, 80, 40, 255]));
        let mut c = std::io::Cursor::new(Vec::new());
        img.write_to(&mut c, image::ImageFormat::Png).expect("png");
        c.into_inner()
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = signing_html.clone();
            let spng = img_small.clone();
            let lpng = img_large.clone();
            let is_del = remote_deleted_srv.load(Ordering::Acquire);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let raw = String::from_utf8_lossy(&buf[..n]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = path.split('?').next().unwrap_or(path);
                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.into_bytes()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.starts_with("/media/") || path_only.contains("_thumb/") => {
                        if path.contains("name=orig") {
                            (404, "text/plain", b"orig missing".to_vec())
                        } else if path.contains("name=4096x4096") {
                            (200, "image/png", lpng)
                        } else {
                            (200, "image/png", spng)
                        }
                    }
                    _ if path_only.ends_with(".mp4") => (
                        200,
                        "video/mp4",
                        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec(),
                    ),
                    "/tweet-result" => {
                        let j = serde_json::json!({
                            "id_str": "900",
                            "text": "Private guest post 900",
                            "created_at": "2026-11-28T05:02:00.000Z",
                            "user": {"id_str": "u9", "name": "Priv Author", "screen_name": "priv_dev"},
                            "mediaDetails": [
                                {"id_str": "pm_900", "type": "photo", "media_url_https": "https://pbs.twimg.com/media/pm_900.png", "original_info": {"width": 320, "height": 240}}
                            ]
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    "/i/status/900" => (200, "text/html", b"<html></html>".to_vec()),
                    _ if path_only.ends_with("/TweetDetail") => {
                        let reply_result = if is_del {
                            serde_json::json!({
                                "__typename": "TweetTombstone",
                                "rest_id": "801",
                                "tombstone": {"text": {"text": "This Post was deleted by the Post author."}}
                            })
                        } else {
                            serde_json::json!({
                                "__typename": "Tweet",
                                "rest_id": "801",
                                "core": {"user_results": {"result": {"rest_id": "u81", "legacy": {"name": "Reply Author", "screen_name": "reply_keep", "description": ""}}}},
                                "legacy": {
                                    "id_str": "801",
                                    "full_text": "Precious reply 801 preserved forever!",
                                    "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                    "in_reply_to_status_id_str": "800",
                                    "in_reply_to_screen_name": "arch_focal"
                                }
                            })
                        };
                        let detail = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [
                                            {
                                                "entryId": "tweet-800",
                                                "content": {
                                                    "entryType": "TimelineTimelineItem",
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "800",
                                                                "core": {"user_results": {"result": {"rest_id": "u80", "legacy": {"name": "Focal Arch", "screen_name": "arch_focal", "description": ""}}}},
                                                                "legacy": {
                                                                    "id_str": "800",
                                                                    "full_text": "Focal post 800 with fallback image & video",
                                                                    "created_at": "Sat Nov 28 05:00:00 +0000 2026",
                                                                    "extended_entities": {
                                                                        "media": [
                                                                            {"id_str": "m_800_i", "type": "photo", "media_url_https": "https://pbs.twimg.com/media/m_800_i.png", "original_info": {"width": 640, "height": 480}},
                                                                            {"id_str": "m_800_v", "type": "video", "media_url_https": "https://pbs.twimg.com/ext_tw_video_thumb/m_800_v.png", "original_info": {"width": 640, "height": 480}, "video_info": {"variants": [{"bitrate": 1500000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext_tw_video/clip800.mp4"}]}}
                                                                        ]
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            },
                                            {
                                                "entryId": "conversationthread-801",
                                                "content": {
                                                    "entryType": "TimelineTimelineModule",
                                                    "items": [{
                                                        "entryId": "conversationthread-801-tweet-801",
                                                        "item": {
                                                            "itemContent": {
                                                                "itemType": "TimelineTweet",
                                                                "tweet_results": {"result": reply_result}
                                                            }
                                                        }
                                                    }]
                                                }
                                            }
                                        ]
                                    }]
                                }
                            }
                        });
                        (200, "application/json", detail.to_string().into_bytes())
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
    let base = format!("http://{addr}");

    // --- PART A: PrivateTab zero-disk isolation & close purge in Iced BrowserShell ---
    {
        let priv_sandbox = TestSandbox::new("iced_private_zero_disk");
        let priv_profile =
            scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &priv_sandbox);
        let x_data_dir = priv_sandbox.join("data").join("plugins").join("x");
        let router = scry_iced::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
        let (mut shell, _) = scry_iced::BrowserShell::new(priv_profile, router);
        shell.enable_headless_task_capture();

        let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
            ShellCommand::NewPrivateTab,
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged("https://x.com/priv_dev/status/900".into()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;

        let priv_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("private tab");
        let eph_key = {
            let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
            let tstate = tabs.get(priv_tid).expect("tstate");
            let tk = tstate.media_thumbs.get("pm_900").expect("ephemeral thumb").clone();
            assert!(tk.is_ephemeral(), "PrivateTab media MUST be MediaKey::Ephemeral");
            tk
        };
        assert!(
            !x_data_dir.join("x_store.db").exists(),
            "PrivateTab/PrivateWindow MUST NOT create x_store.db"
        );
        assert!(
            !x_data_dir.join("media").exists(),
            "PrivateTab/PrivateWindow MUST NOT create media/ directory on disk"
        );

        // Close private tab -> ephemeral buffer must be purged from MediaStore!
        let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
            ShellCommand::CloseActiveTab,
        ));
        let media_store_opt: Option<scry_runtime::MediaStore> = shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .and_then(|c| c.media_store.clone());
        if let Some(ms) = media_store_opt {
            assert!(
                !ms.has_private_bytes(&eph_key),
                "Closing PrivateTab must purge its ephemeral media bytes from MediaStore"
            );
        }
    }

    // --- PART B: Offline-first SQLite hydration, PinnedOnly -> Pin/Archive action, & GhostPost badge across Iced + egui ---
    let shared_sandbox = TestSandbox::new("dual_storage_pin_and_ghost");
    let _x_data_dir = shared_sandbox.join("data").join("plugins").join("x");
    {
        let iced_profile =
            scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &shared_sandbox);
        let router = scry_iced::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
        let (mut shell, _) = scry_iced::BrowserShell::new(iced_profile, router);
        shell.enable_headless_task_capture();

        if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("Cookie: auth_token=tok800; ct0=csrf800", false);
            core.cookie_store.save().expect("save");
        }
        // Switch to PinnedOnly first: browsing 800 stays in RAM only until TogglePinThread!
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::SetRetentionPolicy(RetentionPolicy::ArchivedOnly),
        );

        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged("https://x.com/arch_focal/status/800".into()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;

        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("tab 800");
        let store = shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .and_then(|c| c.store.clone())
            .expect("store");
        assert!(
            store.load_thread(800).expect("q").is_none(),
            "PinnedOnly must keep unpinned thread in RAM only"
        );

        // Trigger explicit toolbar Archive action (`TogglePinThread`) -> writes SQLite metadata + thumbs
        let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::TogglePinThread(tid));
        shell.settle_plugin_tasks_async().await;

        let pinned_rec = store
            .load_thread(800)
            .expect("q")
            .expect("ThreadArchive persisted");
        assert!(pinned_rec.pinned);
        assert!(
            !pinned_rec.media_origs.contains_key("m_800_i"),
            "TogglePinThread with archive_full_media_by_default=false must not auto-download orig"
        );

        // Trigger explicit 1-click Archive Full (`ArchiveThreadFullMedia`) -> downloads `:orig` fallback + `.mp4`!
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::ArchiveThreadFullMedia(tid),
        );
        shell.settle_plugin_tasks_async().await;

        let pinned_rec = store
            .load_thread(800)
            .expect("q")
            .expect("FullMediaArchive persisted");
        assert!(pinned_rec.pinned);
        assert!(pinned_rec.media_origs.contains_key("m_800_i"), "fallback 4096x4096 image archived");
        assert!(pinned_rec.media_origs.contains_key("m_800_v"), "highest-bitrate mp4 archived");

        // Now simulate remote deletion of reply 801 on X and refresh!
        remote_deleted.store(true, Ordering::Release);
        let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::RefreshTab(tid));
        shell.settle_plugin_tasks_async().await;

        {
            let tabs = shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
            let tstate = tabs.get(tid).expect("tstate");
            let r801 = tstate
                .thread()
                .and_then(|th| th.find_post(801))
                .expect("reply 801 preserved");
            assert!(r801.deleted, "remotely deleted reply must carry deleted = true");
            assert_eq!(r801.text, "Precious reply 801 preserved forever!");
        }

        // Render Iced view + `scry://settings` Storage & Archiving section through headless tiny-skia
        use iced::advanced::Widget as _;
        use iced::advanced::layout;
        use iced::advanced::renderer::{self, Headless};
        use iced::advanced::widget::tree::Tree;
        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("headless renderer");
        let mut elem = shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 840.0)),
        );
    }

    // --- PART C: Launch `scry-egui` against the same profile with an OFFLINE endpoint (`127.0.0.1:1`)
    //     to prove offline-first SQLite WAL hydration BEFORE network refresh + GhostPost rendering + egui settings! ---
    {
        let egui_profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &shared_sandbox)
            .with_toolkit_id("egui");
        let offline_x = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base("http://127.0.0.1:1"));
        let router = scry_egui::ViewRouter::new().with_plugin(offline_x);
        let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, router);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));

        // Submit URL while completely offline -> must hydrate immediately from x_store.db BEFORE network completes!
        egui_shell.submit_url("https://x.com/arch_focal/status/800");
        let egui_tid = egui_shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("egui tab");
        {
            let tabs = egui_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("egui tabs");
            let tstate = tabs.get(egui_tid).expect("hydrated offline tab");
            let th = tstate
                .thread()
                .expect("offline-first SQLite WAL cache must hydrate thread immediately before network refresh");
            assert!(tstate.is_archived());
            let r801 = th.find_post(801).expect("cached ghost post 801");
            assert!(r801.deleted);
            assert_eq!(r801.text, "Precious reply 801 preserved forever!");
        }

        // Run headless egui frames (also settling failed offline refresh — cached thread MUST survive!)
        for _ in 0..6 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
        }
        {
            let tabs = egui_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("egui tabs");
            let tstate = tabs.get(egui_tid).expect("tstate after offline refresh");
            assert!(
                tstate.thread().is_some(),
                "offline network error must preserve cached SQLite thread in tab state"
            );
        }

        // Open `scry://settings` in egui and render a frame to exercise `Storage & Archiving` section
        egui_shell.submit_url("scry://settings");
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );
    }

    // --- PART D: RollingWithArchived is strictly manual (never auto-archives), ArchiveEverything auto-archives, & inline expand ':orig' fallback ---
    {
        let auto_sandbox = TestSandbox::new("auto_pin_and_inline_orig_fallback");
        let auto_profile =
            scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &auto_sandbox);
        let router = scry_iced::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
        let (mut shell, _) = scry_iced::BrowserShell::new(auto_profile, router);
        shell.enable_headless_task_capture();

        if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("Cookie: auth_token=tok_auto; ct0=csrf_auto", false);
            core.cookie_store.save().expect("save");
        }
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::SetRetentionPolicy(RetentionPolicy::RollingWithArchived),
        );

        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged("https://x.com/arch_focal/status/800".into()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;

        let auto_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("auto_tid");
        let auto_store = shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .and_then(|c| c.store.clone())
            .expect("auto_store");
        assert!(
            !auto_store.is_thread_pinned(800).expect("q"),
            "RollingWithArchived must be strictly manual and NEVER auto-archive visited threads"
        );
        assert!(
            auto_store.load_thread(800).expect("q").is_some(),
            "RollingWithArchived must persist visited thread in RollingCache"
        );

        // Switching to ArchiveEverything and refreshing DOES auto-archive the thread
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::SetRetentionPolicy(RetentionPolicy::ArchiveEverything),
        );
        let _ = shell.send_plugin_message::<XPlugin>(X_PLUGIN_ID, XMessage::RefreshTab(auto_tid));
        shell.settle_plugin_tasks_async().await;
        assert!(
            auto_store.is_thread_pinned(800).expect("q"),
            "ArchiveEverything must auto-archive opened ConversationThread"
        );

        // Inline expand image tile 0 -> fetches & verifies 4096x4096 fallback after orig 404!
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::ActivateMediaTile {
                tab_id: auto_tid,
                status_id: 800,
                tile_idx: 0,
            },
        );
        shell.settle_plugin_tasks_async().await;
        let rec = auto_store
            .load_thread(800)
            .expect("q")
            .expect("cached 800");
        assert!(
            rec.media_origs.contains_key("m_800_i"),
            "Inline image expansion must fetch & verify :orig fallback onto disk"
        );
    }
}

#[cfg(all(feature = "iced", feature = "egui"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn non_thread_feeds_and_user_profiles_persist_to_rolling_and_archive_hydrate_offline_and_support_per_card_archive_footer() {
    use std::sync::Arc;
    use base64::Engine as _;
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::model::route::{ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute};
    use scry_plugin_x::{X_PLUGIN_ID, XMessage, XPlugin};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    );

    let make_urt_post = |sid: u64, handle: &str, text: &str| {
        serde_json::json!({
            "entryId": format!("tweet-{sid}"),
            "content": {
                "entryType": "TimelineTimelineItem",
                "itemContent": {
                    "itemType": "TimelineTweet",
                    "tweet_results": {
                        "result": {
                            "__typename": "Tweet",
                            "rest_id": sid.to_string(),
                            "core": {
                                "user_results": {
                                    "result": {
                                        "rest_id": format!("u_{sid}"),
                                        "legacy": {
                                            "name": format!("User {handle}"),
                                            "screen_name": handle,
                                            "description": ""
                                        }
                                    }
                                }
                            },
                            "legacy": {
                                "id_str": sid.to_string(),
                                "full_text": text,
                                "created_at": "Sat Nov 28 06:00:00 +0000 2026",
                                "extended_entities": {
                                    "media": [
                                        {
                                            "id_str": format!("fm_{sid}_i"),
                                            "type": "photo",
                                            "media_url_https": format!("https://pbs.twimg.com/media/fm_{sid}_i.png"),
                                            "original_info": {"width": 640, "height": 480}
                                        },
                                        {
                                            "id_str": format!("fm_{sid}_v"),
                                            "type": "video",
                                            "media_url_https": format!("https://pbs.twimg.com/ext_tw_video_thumb/fm_{sid}_v.png"),
                                            "original_info": {"width": 1280, "height": 720},
                                            "video_info": {
                                                "variants": [
                                                    {"bitrate": 2000000, "content_type": "video/mp4", "url": format!("https://video.twimg.com/ext_tw_video/fm_{sid}_v.mp4")}
                                                ]
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }
                }
            }
        })
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let html_arc = Arc::new(signing_html);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let html = Arc::clone(&html_arc);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let raw = String::from_utf8_lossy(&buf[..n]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let p = path.split('?').next().unwrap_or(path);

                let (status, ct, body): (u16, &str, Vec<u8>) = match p {
                    "/" | "/i/embed" => (200, "text/html", html.as_bytes().to_vec()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if p.starts_with("/media/") || p.starts_with("/ext_tw_video_thumb/") || p.starts_with("/profile_images/") => (
                        200,
                        "image/png",
                        vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, b'T'],
                    ),
                    _ if p.starts_with("/ext_tw_video/") && p.ends_with(".mp4") => (
                        200,
                        "video/mp4",
                        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec(),
                    ),
                    _ if p.ends_with("/HomeLatestTimeline") => {
                        let j = serde_json::json!({"data":{"home":{"home_timeline_urt":{"instructions":[{"type":"TimelineAddEntries","entries":[make_urt_post(9101, "home_alice", "Cached Home post 9101")]}]}}}});
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if p.ends_with("/SearchTimeline") => {
                        let j = serde_json::json!({"data":{"search_by_raw_query":{"search_timeline":{"timeline":{"instructions":[{"type":"TimelineAddEntries","entries":[make_urt_post(9102, "search_bob", "Cached Search post 9102")]}]}}}}});
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if p.ends_with("/Bookmarks") => {
                        let j = serde_json::json!({"data":{"bookmark_timeline_v2":{"timeline":{"instructions":[{"type":"TimelineAddEntries","entries":[make_urt_post(9103, "bm_carol", "Cached Bookmark post 9103")]}]}}}});
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if p.ends_with("/ListLatestTweetsTimeline") => {
                        let j = serde_json::json!({"data":{"list":{"tweets_timeline":{"timeline":{"instructions":[{"type":"TimelineAddEntries","entries":[make_urt_post(9104, "list_dave", "Cached List post 9104")]}]}}}}});
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if p.ends_with("/ExplorePage") => {
                        let j = serde_json::json!({"data":{"explore_page":{"body":{"timelines":[{"id":"news_unified","label":"News","timeline":{"id":"VGltZWxpbmU6bmV3cw"}}]}} }});
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if p.ends_with("/GenericTimelineById") => {
                        let j = serde_json::json!({"data":{"timeline":{"timeline":{"instructions":[{"type":"TimelineAddEntries","entries":[make_urt_post(9105, "explore_eve", "Cached Explore News post 9105")]}]}}}});
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if p.ends_with("/UserByScreenName") => {
                        let j = serde_json::json!({
                            "data": {"user": {"result": {
                                "__typename": "User",
                                "rest_id": "u_9106",
                                "legacy": {
                                    "name": "Profile Frank",
                                    "screen_name": "frank_prof",
                                    "description": "Offline profile bio",
                                    "followers_count": 777,
                                    "friends_count": 88,
                                    "statuses_count": 99,
                                    "profile_image_url_https": "https://pbs.twimg.com/profile_images/u_9106/av.png"
                                }
                            }}}
                        });
                        (200, "application/json", j.to_string().into_bytes())
                    }
                    _ if p.ends_with("/UserTweets") => {
                        let j = serde_json::json!({"data":{"user":{"result":{"timeline_v2":{"timeline":{"instructions":[{"type":"TimelineAddEntries","entries":[make_urt_post(9106, "frank_prof", "Cached Profile post 9106")]}]}}}}}});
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
    let base = format!("http://{addr}");

    // 1. Browse all 6 non-thread feed/profile routes under RollingWithPinned -> verify SQLite ingestion + thumb retention!
    let sandbox = TestSandbox::new("x_feed_persistence_and_card_pin");
    let _x_data_dir = sandbox.join("data").join("plugins").join("x");
    {
        let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
        let router = scry_iced::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
        let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
        shell.enable_headless_task_capture();

        if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("Cookie: auth_token=tok_feed; ct0=csrf_feed", false);
            core.cookie_store.save().expect("save");
        }

        for url in [
            "x://home",
            "https://x.com/search?q=rust",
            "x://bookmarks",
            "https://x.com/i/lists/555",
            "https://x.com/explore/tabs/news",
            "https://x.com/frank_prof",
        ] {
            let _ = shell.update(scry_iced::ShellMessage::ShellCmd(
                scry_core::ShellCommand::NewTab,
            ));
            let _ = shell.update(scry_iced::ShellMessage::Sidebar(
                scry_iced::SidebarMessage::UrlInputChanged(url.to_string()),
            ));
            let _ = shell.update(scry_iced::ShellMessage::Sidebar(
                scry_iced::SidebarMessage::UrlSubmitted,
            ));
            shell.settle_plugin_tasks_async().await;
        }

        let store = shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .and_then(|c| c.store.clone())
            .expect("store");
        let stats = store.stats().expect("stats");
        assert!(
            stats.rolling_posts >= 6,
            "All 6 non-thread feed/profile routes must ingest posts into RollingCache, got {stats:?}"
        );

        // Ingest an old unpinned thread with a 700 KiB thumbnail and prune with a 500 KiB budget so the old thread is evicted:
        // feed post thumbnails MUST NOT be wiped out as orphaned!
        let old_thread = sample_thread(7700, 7701, "Evictable thread", 1_700_000_000);
        store
            .ingest_thread(&old_thread, RetentionPolicy::RollingWithArchived, false, 1_700_000_000)
            .expect("ingest old thread");
        let mut big_bytes = vec![0x89, b'P', b'N', b'G'];
        big_bytes.resize(700 * 1024, 0xCC);
        store
            .write_thumb_bytes(7700, "m_7700", "png", &big_bytes, false, 1_700_000_000)
            .expect("write big thumb");
        store
            .prune_rolling_cache_with_budget_bytes(scry_plugin_x::model::store::now_unix_secs(), 30, 500 * 1024)
            .expect("prune budget");
        assert!(store.load_thread(7700).expect("q7700").is_none());
        let post_prune_stats = store.stats().expect("stats after prune");
        assert!(
            post_prune_stats.rolling_posts >= 6 && post_prune_stats.rolling_media_bytes > 0,
            "Feed posts and their thumbnails must NOT be deleted as orphaned when an unpinned thread is evicted: {post_prune_stats:?}"
        );
    }

    // 2. Launch OFFLINE `scry-egui` against the same profile -> `x://home` and `https://x.com/frank_prof` must hydrate immediately!
    {
        let egui_profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox)
            .with_toolkit_id("egui");
        let offline_x = XPlugin::new().with_endpoints(XEndpoints::with_loopback_base("http://127.0.0.1:1"));
        let router = scry_egui::ViewRouter::new().with_plugin(offline_x);
        let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, router);

        egui_shell.submit_url("x://home");
        let home_tid = egui_shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("home_tid");
        {
            let tabs = egui_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
            let tstate = tabs.get(home_tid).expect("home tab");
            let tl = tstate
                .timeline()
                .expect("offline HomeTimeline must hydrate from SQLite feed_views before network refresh");
            assert_eq!(tl.posts.len(), 1);
            assert_eq!(tl.posts[0].status_id, 9101);
            assert!(tstate.media_thumbs.contains_key("fm_9101_i"));
        }

        egui_shell.submit_url("https://x.com/frank_prof");
        let prof_tid = egui_shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("prof_tid");
        {
            let tabs = egui_shell.plugin_tabs::<XPlugin>(X_PLUGIN_ID).expect("tabs");
            let tstate = tabs.get(prof_tid).expect("prof tab");
            assert_eq!(
                tstate.user_profile.as_ref().map(|p| p.handle.as_str()),
                Some("frank_prof"),
                "offline UserProfile must hydrate cached XUserProfile header"
            );
            assert_eq!(
                tstate.timeline().map(|tl| tl.posts.len()),
                Some(1)
            );
        }
        assert_eq!(
            XRoute::HomeTimeline { mode: HomeTimelineMode::Following }.canonical_url(),
            "https://x.com/home"
        );
        let _ = (SearchTab::Top, UserProfileTab::Posts, ExploreCategory::News);
    }

    // 3. Per-card `📌 Archive` / `📌 Pinned` footer action in BOTH `scry-iced` & `scry-egui` (under PinnedOnly):
    let pin_sandbox = TestSandbox::new("x_per_card_pin_footer");
    let pin_data_dir = pin_sandbox.join("data").join("plugins").join("x");
    {
        let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &pin_sandbox);
        let router = scry_iced::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
        let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);
        shell.enable_headless_task_capture();
        if let Some(core) = shell.plugin::<XPlugin>(X_PLUGIN_ID) {
            core.cookie_store
                .import_from_raw_str("Cookie: auth_token=tok_pin; ct0=csrf_pin", false);
            core.cookie_store.save().expect("save");
        }
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::SetRetentionPolicy(RetentionPolicy::ArchivedOnly),
        );
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlInputChanged("x://home".into()),
        ));
        let _ = shell.update(scry_iced::ShellMessage::Sidebar(
            scry_iced::SidebarMessage::UrlSubmitted,
        ));
        shell.settle_plugin_tasks_async().await;

        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("tid");
        let store = XStore::new(&pin_data_dir);
        assert!(!store.is_post_pinned(9101).expect("q"));

        // Pin individual post 9101 via per-card footer action `TogglePinPost` -> writes pinned post + `:orig` + `.mp4`!
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::TogglePinPost {
                tab_id: tid,
                status_id: 9101,
            },
        );
        shell.settle_plugin_tasks_async().await;

        assert!(
            store.is_post_pinned(9101).expect("q"),
            "TogglePinPost must pin individual XPost in PinnedArchive"
        );
        let loaded_9101 = store
            .load_thread(9101)
            .expect("load 9101")
            .expect("pinned post retrievable");
        assert!(loaded_9101.media_origs.contains_key("fm_9101_i"), ":orig image downloaded on card pin");
        assert!(loaded_9101.media_origs.contains_key("fm_9101_v"), ".mp4 video downloaded on card pin");

        // Verify egui renders "📌 Pinned" on normal tab and omits it on PrivateTab!
        let egui_profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &pin_sandbox)
            .with_toolkit_id("egui");
        let router = scry_egui::ViewRouter::new()
            .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
        let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, router);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        egui_shell.submit_url("x://home");
        for _ in 0..8 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            egui_shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
        }
        let frame_out = egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );
        fn gather_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        gather_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for s in &frame_out.shapes {
            gather_texts(&s.shape, &mut texts);
        }
        let joined = texts.join("\n");
        assert!(
            joined.contains("💾 Archived"),
            "egui post card footer must render 💾 Archived for archived post 9101, got:\n{joined}"
        );

        // Toggling TogglePinPost again unpins post 9101
        let _ = shell.send_plugin_message::<XPlugin>(
            X_PLUGIN_ID,
            XMessage::TogglePinPost {
                tab_id: tid,
                status_id: 9101,
            },
        );
        shell.settle_plugin_tasks_async().await;
        assert!(
            !store.is_post_pinned(9101).expect("q"),
            "Second TogglePinPost must unpin post 9101"
        );
    }
}

#[test]
fn separate_rolling_cache_and_pinned_archive_dirs_with_naming_templates_and_legacy_compat() {
    use scry_plugin_x::{XArchiveNamingConfig, XSettings};

    let sandbox = TestSandbox::new("x_separate_dirs_and_templates");
    let default_data_dir = sandbox.join("data").join("plugins").join("x");
    let custom_pinned_dir = sandbox.join("nas_pinned_archive");
    let custom_rolling_dir = sandbox.join("nvme_rolling_cache");

    // 1. Seed a legacy `x_store.db` + `media/orig/` + `media/thumbs/` inside `default_data_dir`
    std::fs::create_dir_all(default_data_dir.join("media/thumbs")).expect("mkdir legacy thumbs");
    std::fs::create_dir_all(default_data_dir.join("media/orig")).expect("mkdir legacy orig");
    let legacy_thumb_file = default_data_dir.join("media/thumbs/m_900_small.png");
    let legacy_orig_file = default_data_dir.join("media/orig/m_900_orig.png");
    std::fs::write(&legacy_thumb_file, b"\x89PNG\r\n\x1a\nlegacyT").expect("legacy thumb");
    std::fs::write(&legacy_orig_file, b"\x89PNG\r\n\x1a\nlegacyO").expect("legacy orig");
    {
        let conn = rusqlite::Connection::open(default_data_dir.join("x_store.db")).expect("open legacy db");
        conn.execute_batch(
            r#"
            CREATE TABLE posts (
                status_id INTEGER PRIMARY KEY,
                author_handle TEXT NOT NULL,
                created_at_unix INTEGER NOT NULL,
                ingested_at_unix INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                deleted INTEGER NOT NULL DEFAULT 0,
                post_json TEXT NOT NULL
            );
            CREATE TABLE threads (
                focal_status_id INTEGER PRIMARY KEY,
                ingested_at_unix INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                deleted INTEGER NOT NULL DEFAULT 0,
                thread_json TEXT NOT NULL
            );
            CREATE TABLE thread_posts (
                focal_status_id INTEGER NOT NULL,
                status_id INTEGER NOT NULL,
                PRIMARY KEY (focal_status_id, status_id)
            );
            CREATE TABLE media_assets (
                media_id TEXT PRIMARY KEY,
                status_id INTEGER NOT NULL,
                thumb_rel_path TEXT,
                orig_rel_path TEXT,
                thumb_bytes INTEGER NOT NULL DEFAULT 0,
                orig_bytes INTEGER NOT NULL DEFAULT 0,
                updated_at_unix INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE feed_views (
                route_key TEXT PRIMARY KEY,
                updated_at_unix INTEGER NOT NULL,
                profile_json TEXT,
                page_json TEXT NOT NULL
            );
            "#,
        )
        .expect("legacy schema");
        let legacy_th = sample_thread(900, 901, "Legacy archived thread", 1_700_000_000);
        let legacy_fp = legacy_th.focal_post.as_ref().expect("fp");
        conn.execute(
            "INSERT INTO threads (focal_status_id, ingested_at_unix, pinned, deleted, thread_json) VALUES (?1, ?2, 1, 0, ?3)",
            rusqlite::params![900i64, 1_700_000_000i64, serde_json::to_string(&legacy_th).expect("j")],
        )
        .expect("ins legacy thread");
        conn.execute(
            "INSERT INTO posts (status_id, author_handle, created_at_unix, ingested_at_unix, pinned, deleted, post_json) VALUES (?1, ?2, ?3, ?4, 1, 0, ?5)",
            rusqlite::params![900i64, "focal_dev", 1_700_000_000i64, 1_700_000_000i64, serde_json::to_string(legacy_fp).expect("pj")],
        )
        .expect("ins legacy post");
        conn.execute(
            "INSERT INTO media_assets (media_id, status_id, thumb_rel_path, orig_rel_path, thumb_bytes, orig_bytes, updated_at_unix, pinned) VALUES ('m_900', 900, 'thumbs/m_900_small.png', 'orig/m_900_orig.png', 16, 16, 1_700_000_000, 1)",
            [],
        )
        .expect("ins legacy media");
    }

    // Verify legacy `media/orig/` & `media/thumbs/` continue to load 100% intact
    let default_store = XStore::from_settings(&default_data_dir, &XSettings::default());
    let loaded_legacy = default_store
        .load_thread(900)
        .expect("load legacy")
        .expect("legacy 900 present");
    assert_eq!(
        loaded_legacy.media_thumbs.get("m_900").and_then(|k| k.as_disk_path()),
        Some(legacy_thumb_file.as_path())
    );
    assert_eq!(
        loaded_legacy.media_origs.get("m_900").and_then(|k| k.as_disk_path()),
        Some(legacy_orig_file.as_path())
    );
    assert_eq!(
        XArchiveNamingConfig::default().preview_sample(),
        "threads/rustlang/2026-11/1800000000000000000/1800000000000000000_1_media1.jpg"
    );

    // 2. Configure separate `pinned_archive_dir` + `rolling_cache_dir` + custom templates (including traversal defense!)
    let settings = XSettings {
        pinned_archive_dir: Some(custom_pinned_dir.clone()),
        rolling_cache_dir: Some(custom_rolling_dir.clone()),
        archive_naming: XArchiveNamingConfig {
            thread_folder_template: "/../../saved/{handle}/{YYYY}-{MM}/{thread}".to_string(),
            media_filename_template: "../{handle}_{post}_{index}_{media_id}".to_string(),
        },
        ..Default::default()
    };
    let split_store = XStore::from_settings(&default_data_dir, &settings);

    // 2026-11-15 UTC = 1794700800
    let ts_nov_2026: i64 = 1_794_700_800;

    // 2a. Unpinned RollingCache thread + thumbnail lives strictly under `custom_rolling_dir`!
    let unpinned_th = sample_thread(3100, 3101, "Fast NVMe rolling cache thread", ts_nov_2026);
    split_store
        .ingest_thread(
            &unpinned_th,
            RetentionPolicy::RollingWithArchived,
            false,
            ts_nov_2026,
        )
        .expect("ingest rolling");
    let rolling_thumb = split_store
        .write_thumb_bytes(3100, "m_3100", "jpg", b"\xff\xd8\xff\xe0rolling", false, ts_nov_2026)
        .expect("rolling thumb");
    assert!(
        rolling_thumb.starts_with(&custom_rolling_dir),
        "Unpinned rolling thumbnail must live inside custom_rolling_dir: {}",
        rolling_thumb.display()
    );
    assert!(
        !custom_pinned_dir.exists(),
        "Unpinned RollingCache writes must NOT touch custom_pinned_dir"
    );

    // 2b. Pinned thread persists `thread.json`, templated media, and `screenshots/` inside `custom_pinned_dir`!
    let pinned_th = sample_thread(4200, 4201, "Permanent NAS archived thread", ts_nov_2026);
    split_store
        .ingest_thread(&pinned_th, RetentionPolicy::ArchiveEverything, true, ts_nov_2026)
        .expect("ingest pinned");
    let pinned_orig = split_store
        .write_orig_bytes(
            4200,
            "m_4200",
            "orig.png",
            b"\x89PNG\r\n\x1a\npinned",
            true,
            ts_nov_2026,
        )
        .expect("pinned orig");
    let expected_thread_dir = custom_pinned_dir
        .join("saved")
        .join("focal_dev")
        .join("2026-11")
        .join("4200");
    assert!(
        expected_thread_dir.join("thread.json").is_file(),
        "Pinned thread must persist thread.json inside sanitized template folder {}",
        expected_thread_dir.display()
    );
    assert_eq!(
        pinned_orig,
        expected_thread_dir.join("focal_dev_4200_1_m_4200.png"),
        "Pinned media must use sanitized media_filename_template inside thread folder"
    );
    assert_eq!(
        split_store.pinned_thread_screenshots_dir(4200),
        Some(expected_thread_dir.join("screenshots")),
        "RelativeToArchive screenshots must resolve next to archived thread"
    );

    // 2c. Promoting `3100` from RollingCache to PinnedArchive moves/promotes thread + thumb into `custom_pinned_dir`!
    split_store
        .set_thread_pinned(3100, true, Some(&unpinned_th), ts_nov_2026 + 10)
        .expect("promote 3100");
    let promoted_dir = custom_pinned_dir
        .join("saved")
        .join("focal_dev")
        .join("2026-11")
        .join("3100");
    assert!(promoted_dir.join("thread.json").is_file());
    let loaded_3100 = split_store
        .load_thread(3100)
        .expect("load 3100")
        .expect("3100 promoted");
    assert!(loaded_3100.pinned);
    let promoted_thumb_path = loaded_3100
        .media_thumbs
        .get("m_3100")
        .and_then(|k| k.as_disk_path())
        .expect("promoted thumb on disk");
    assert!(
        promoted_thumb_path.starts_with(&promoted_dir),
        "Promoted thumbnail must reside in pinned thread folder: {}",
        promoted_thumb_path.display()
    );
}

#[test]
fn declarative_x_storage_directories_templates_and_typable_steppers_work_end_to_end() {
    use scry_core::PluginTabStore;
    use scry_plugin_x::{RetentionPolicy, XMessage, XPlugin};
    use scry_runtime::{
        MediaStore, PluginCore, PluginStateRef, PluginTopology, PluginUpdateContext,
        SettingsControlSpec, SettingsStatus, ShellWorkspace,
    };

    let sandbox = TestSandbox::new("x_storage_dirs_templates_steppers");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let pctx = profile.plugin_context("x");

    let mut core = XPlugin::new();
    let mut tabs = PluginTabStore::new();
    let _ = core.init(&pctx, Default::default(), &mut tabs);

    // 1. Inspect `x:storage` 3-card structure + `x:reading` typable stepper
    let storage_spec = core.settings_section_spec("storage");
    assert_eq!(storage_spec.cards.len(), 3);
    assert_eq!(storage_spec.cards[0].title, "Archiving & Rolling Cache");
    assert_eq!(storage_spec.cards[1].title, "Storage & Cache Directories");
    assert_eq!(storage_spec.cards[2].title, "Archive Naming Templates");

    // Verify "Inherit Global Archiving & Rolling Cache" toggle is present by default, then switch to custom override
    assert!(storage_spec.cards[0].controls.iter().any(|c| matches!(
        c,
        SettingsControlSpec::Toggle { label, value, .. }
            if label == "Inherit Global Archiving & Rolling Cache" && *value
    )));
    let mut media = MediaStore::new();
    let workspace = ShellWorkspace::new();
    let _ = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", None, &[]),
            media: &mut media,
        },
        XMessage::ToggleArchiveInheritGlobal(false),
    );
    let storage_spec = core.settings_section_spec("storage");
    // Verify typable inline_input on Rolling Cache Max Age (days) and Rolling Cache Max Size (MiB)
    for label_expected in [
        "Rolling Cache Max Age (days)",
        "Rolling Cache Max Size (MiB)",
    ] {
        assert!(
            storage_spec.cards[0].controls.iter().any(|c| matches!(
                c,
                SettingsControlSpec::Stepper {
                    label,
                    inline_input: Some(_),
                    ..
                } if label == label_expected
            )),
            "Stepper '{label_expected}' must carry SettingsInlineInput"
        );
    }
    let reading_spec = core.settings_section_spec("reading");
    assert!(
        reading_spec.iter_controls().any(|c| matches!(
            c,
            SettingsControlSpec::Stepper {
                label,
                inline_input: Some(_),
                ..
            } if label == "Background Auto-Refresh Interval"
        )),
        "Background Auto-Refresh Interval stepper must carry SettingsInlineInput"
    );

    // Verify both PathRows on Card 2 ("Pinned Archive Directory" & "Rolling Cache Directory")
    let path_rows: Vec<_> = storage_spec.cards[1]
        .controls
        .iter()
        .filter_map(|c| match c {
            SettingsControlSpec::PathRow(d) => Some(d),
            _ => None,
        })
        .collect();
    assert_eq!(path_rows.len(), 2);
    assert_eq!(path_rows[0].label, "Pinned Archive Directory");
    assert!(path_rows[0].on_save.is_some());
    assert!(path_rows[0].browse_dialog.is_some());
    assert!(path_rows[0].on_open_folder.is_some());
    assert!(path_rows[0].on_reset.is_none());
    assert_eq!(path_rows[1].label, "Rolling Cache Directory");
    assert!(path_rows[1].on_save.is_some());
    assert!(path_rows[1].browse_dialog.is_some());
    assert!(path_rows[1].on_open_folder.is_some());
    assert!(path_rows[1].on_reset.is_none());

    // Verify Card 3 live Preview callout + Save Templates button
    assert!(storage_spec.cards[2].controls.iter().any(|c| matches!(
        c,
        SettingsControlSpec::InfoCallout {
            text,
            trailing_button: Some(btn),
            ..
        } if text == "Preview: threads/rustlang/2026-11/1800000000000000000/1800000000000000000_1_media1.jpg"
            && btn.label == "Save Templates"
            && !btn.is_active
    )));

    let mut send = |core: &mut XPlugin, msg: XMessage| {
        core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, "x", None, &[]),
                media: &mut media,
            },
            msg,
        )
    };

    // 2. Mutate typable steppers via inline_input + commit
    let _ = send(&mut core, XMessage::SetRollingMaxAgeDaysInput("14".into()));
    let _ = send(&mut core, XMessage::CommitRollingMaxAgeDaysInput);
    assert_eq!(core.effective_archive_settings().rolling_max_age_days, 14);

    let _ = send(&mut core, XMessage::SetRollingMaxSizeMibInput("4096".into()));
    let _ = send(&mut core, XMessage::CommitRollingMaxSizeMibInput);
    assert_eq!(core.effective_archive_settings().rolling_max_size_mib, 4096);

    let _ = send(
        &mut core,
        XMessage::SetAutoRefreshIntervalSecsInput("120".into()),
    );
    let _ = send(&mut core, XMessage::CommitAutoRefreshIntervalSecsInput);
    assert_eq!(core.settings().auto_refresh_interval_secs, 120);

    // 3. Configure custom Pinned Archive & Rolling Cache directories, verify Open Folder is sandbox-safe, and Reset!
    let custom_pin = sandbox.join("custom_x_pinned");
    let custom_roll = sandbox.join("custom_x_rolling");
    let _ = send(
        &mut core,
        XMessage::SetPinnedArchiveDirDraft(custom_pin.to_string_lossy().into_owned()),
    );
    let _ = send(&mut core, XMessage::SavePinnedArchiveDir);
    let _ = send(
        &mut core,
        XMessage::RollingCacheDirPicked(Some(custom_roll.clone())),
    );
    assert_eq!(
        core.settings().pinned_archive_dir.as_deref(),
        Some(custom_pin.as_path())
    );
    assert_eq!(
        core.settings().rolling_cache_dir.as_deref(),
        Some(custom_roll.as_path())
    );
    assert_eq!(
        core.store.as_ref().map(|s| s.pinned_archive_dir()),
        Some(custom_pin.as_path())
    );
    assert_eq!(
        core.store.as_ref().map(|s| s.rolling_cache_dir()),
        Some(custom_roll.as_path())
    );

    let open_out = send(&mut core, XMessage::OpenPinnedArchiveFolder);
    assert!(matches!(
        open_out.settings_status,
        Some(SettingsStatus::Success(_))
    ));
    assert_eq!(core.opened_folders.last(), Some(&custom_pin));

    let spec_overridden = core.settings_section_spec("storage");
    let overridden_rows: Vec<_> = spec_overridden.cards[1]
        .controls
        .iter()
        .filter_map(|c| match c {
            SettingsControlSpec::PathRow(d) => Some(d),
            _ => None,
        })
        .collect();
    assert!(overridden_rows[0].on_reset.is_some());
    assert!(overridden_rows[1].on_reset.is_some());

    // 4. Edit Archive Naming Templates -> live Preview updates + is_dirty = true -> Save -> Reset Templates!
    let _ = send(
        &mut core,
        XMessage::SetThreadFolderTemplateDraft("by_author/{handle}/{YYYY}/{thread}".into()),
    );
    let _ = send(
        &mut core,
        XMessage::SetMediaFilenameTemplateDraft("{handle}_{post}_{index}".into()),
    );
    let dirty_spec = core.settings_section_spec("storage");
    assert!(dirty_spec.cards[2].controls.iter().any(|c| matches!(
        c,
        SettingsControlSpec::InfoCallout {
            text,
            trailing_button: Some(btn),
            ..
        } if text == "Preview: by_author/rustlang/2026/1800000000000000000/rustlang_1800000000000000000_1.jpg"
            && btn.label == "Save Templates"
            && btn.is_active
    )));

    let save_tpl_out = send(&mut core, XMessage::SaveArchiveNamingTemplates);
    assert!(save_tpl_out.save_settings);
    assert_eq!(
        core.settings().archive_naming.thread_folder_template,
        "by_author/{handle}/{YYYY}/{thread}"
    );
    let saved_spec = core.settings_section_spec("storage");
    assert_eq!(
        saved_spec.cards[2].reset_action.as_ref().map(|(l, _)| l.as_str()),
        Some("Reset Templates")
    );

    // Verify store immediately reflects saved templates
    let sample_th = sample_thread(5500, 5501, "Templated archive check", 1_794_700_800);
    let store = core.store.as_ref().expect("store");
    let _ = store
        .ingest_thread(&sample_th, RetentionPolicy::ArchiveEverything, true, 1_794_700_800)
        .expect("ingest 5500");
    assert!(
        custom_pin
            .join("by_author/focal_dev/2026/5500/thread.json")
            .is_file()
    );

    let _ = send(&mut core, XMessage::ResetArchiveNamingTemplates);
    let _ = send(&mut core, XMessage::ResetPinnedArchiveDir);
    let _ = send(&mut core, XMessage::ResetRollingCacheDir);
    assert!(core.settings().pinned_archive_dir.is_none());
    assert!(core.settings().rolling_cache_dir.is_none());
    assert_eq!(
        core.settings().archive_naming,
        scry_plugin_x::XArchiveNamingConfig::default()
    );
}

#[tokio::test]
async fn unified_archive_inheritance_migration_shared_keybinds_and_unarchive_semantics() {
    use scry_core::{
        ArchiveSettings, FullMediaButtonState, PluginTabStore,
        STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA, STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
        ShellSettings, TestSandbox, default_stream_keybind_specs,
    };
    use scry_plugin_x::model::settings::XSettings;
    use scry_plugin_x::{XMessage, XPlugin, XRoute, X_PLUGIN_ID};
    use scry_runtime::{
        MediaStore, PluginContext, PluginCore, PluginEvent, PluginStateRef, PluginTask,
        PluginTopology, PluginUpdateContext, ShellWorkspace,
    };

    // 0. Verify canonical SharedKeybind defaults: Ctrl+Alt+a and Alt+Shift+a
    let stream_specs = default_stream_keybind_specs();
    let toggle_spec = stream_specs
        .iter()
        .find(|s| s.action_id == STREAM_ACTION_TOGGLE_ARCHIVE_THREAD)
        .expect("toggle_archive_thread spec");
    assert_eq!(toggle_spec.default_sequences, vec!["Ctrl+Alt+a"]);
    let full_spec = stream_specs
        .iter()
        .find(|s| s.action_id == STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA)
        .expect("archive_thread_full_media spec");
    assert_eq!(full_spec.default_sequences, vec!["Alt+Shift+a"]);

    // 1. Fresh default XSettings inherits global ArchiveSettings
    let fresh = XSettings::default();
    assert!(fresh.archive_override.inherit_global);
    let custom_global = ArchiveSettings {
        retention_policy: RetentionPolicy::ArchivedOnly,
        rolling_max_age_days: 7,
        rolling_max_size_mib: 512,
        archive_full_media_by_default: true,
    };
    assert_eq!(fresh.effective_archive_settings(custom_global), custom_global);

    // 2. Legacy x.json with explicit non-default retention_policy / rolling_max_age_days migrates to custom override
    let legacy_json = r#"{
        "default_conversation_mode": "threaded_tree",
        "card_width_mode": "fixed",
        "max_card_width": 800,
        "blur_sensitive_media": true,
        "enforce_rate_limits": true,
        "retention_policy": "pinned_only",
        "rolling_max_age_days": 14,
        "rolling_max_size_mib": 1024
    }"#;
    let migrated: XSettings = serde_json::from_str(legacy_json).expect("legacy x.json parses");
    assert!(!migrated.archive_override.inherit_global);
    assert_eq!(
        migrated.archive_override.settings.retention_policy,
        RetentionPolicy::ArchivedOnly
    );
    assert_eq!(migrated.archive_override.settings.rolling_max_age_days, 14);
    assert_eq!(migrated.archive_override.settings.rolling_max_size_mib, 1024);

    // Legacy x.json with auto_pin_threads: true and no archive_override migrates once to ArchiveEverything
    let legacy_auto_pin_json = r#"{
        "retention_policy": "RollingWithPinned",
        "auto_pin_threads": true
    }"#;
    let migrated_auto: XSettings =
        serde_json::from_str(legacy_auto_pin_json).expect("legacy auto_pin x.json parses");
    assert!(!migrated_auto.archive_override.inherit_global);
    assert_eq!(
        migrated_auto.archive_override.settings.retention_policy,
        RetentionPolicy::ArchiveEverything
    );

    // Legacy x.json with all-default values stays inherited
    let legacy_default_json = r#"{
        "retention_policy": "RollingWithPinned",
        "rolling_max_age_days": 30,
        "rolling_max_size_mib": 2048,
        "auto_pin_threads": false
    }"#;
    let migrated_default: XSettings =
        serde_json::from_str(legacy_default_json).expect("legacy default x.json parses");
    assert!(migrated_default.archive_override.inherit_global);

    // 3. Global inheritance + per-plugin override via on_shell_settings_changed + shared rolling_cache_dir
    let sandbox = TestSandbox::new("x_unified_archive_semantics");
    let data_dir = sandbox.join("data");
    let shared_rolling_dir = sandbox.join("rolling_cache").join("x");
    let mut core = XPlugin::new();
    let mut tabs: PluginTabStore<scry_plugin_x::XTabSession> = PluginTabStore::new();
    let ctx = PluginContext {
        plugin_id: X_PLUGIN_ID.to_string(),
        app_id: "scry".to_string(),
        toolkit_id: "iced".to_string(),
        is_standalone: false,
        is_sandboxed: true,
        config_file: sandbox.join("x.json"),
        plugin_config_dir: sandbox.join("config"),
        plugin_data_dir: data_dir.clone(),
        plugin_cache_dir: sandbox.join("cache"),
        rolling_cache_dir: shared_rolling_dir.clone(),
        saved_media_dir: sandbox.join("saved_media"),
        effective_theme: Default::default(),
        default_user_agent: "scry-test/1.0".to_string(),
        use_account_cookies_in_private_tabs: false,
        cookie_import_source: Default::default(),
        external_player_command: scry_core::DEFAULT_EXTERNAL_PLAYER_COMMAND.to_string(),
        yt_dlp_command: scry_core::DEFAULT_YT_DLP_COMMAND.to_string(),
        screenshots_directory: sandbox.join("shots"),
        screenshot_storage_mode: Default::default(),
        screenshot_render_width: None,
        screenshot_filename_config: Default::default(),
        screenshot_save_to_disk: true,
        screenshot_copy_to_clipboard: false,
    };
    let init_task = core.init(&ctx, XSettings::default(), &mut tabs);
    let store = core.store.clone().expect("store");
    assert_eq!(
        store.rolling_cache_dir(),
        shared_rolling_dir.as_path(),
        "XStore must default to shared app-wide pctx.rolling_cache_dir"
    );

    let shell_settings = ShellSettings {
        archive: ArchiveSettings {
            retention_policy: RetentionPolicy::RollingWithArchived,
            rolling_max_age_days: 21,
            rolling_max_size_mib: 1024,
            archive_full_media_by_default: false,
        },
        ..Default::default()
    };
    core.on_shell_settings_changed(&shell_settings);
    assert_eq!(core.effective_archive_settings(), shell_settings.archive);

    let mut media = MediaStore::new();
    let route_norm = XRoute::ConversationThread {
        status_id: 6100,
        author_hint: Some("focal_dev".into()),
    };
    let route_priv = XRoute::ConversationThread {
        status_id: 6200,
        author_hint: Some("focal_dev".into()),
    };
    let pr_norm = scry_runtime::PluginRoute::from_typed(
        X_PLUGIN_ID,
        core.route_meta(&route_norm),
        &route_norm,
    )
    .expect("pr_norm");
    let pr_priv = scry_runtime::PluginRoute::from_typed(
        X_PLUGIN_ID,
        core.route_meta(&route_priv),
        &route_priv,
    )
    .expect("pr_priv");
    let tab_id: scry_core::TabId = 1;
    let priv_tab_id: scry_core::TabId = 2;
    let mut tree = scry_core::TabTree::new();
    tree.nodes.insert(
        tab_id,
        scry_core::TabNode::new(
            tab_id,
            None,
            "Thread 6100".to_string(),
            scry_core::ShellTabKind::View(pr_norm),
        ),
    );
    let mut priv_node = scry_core::TabNode::new(
        priv_tab_id,
        None,
        "Private 6200".to_string(),
        scry_core::ShellTabKind::View(pr_priv),
    );
    priv_node.is_private = true;
    tree.nodes.insert(priv_tab_id, priv_node);
    tree.root_tabs.push(tab_id);
    tree.root_tabs.push(priv_tab_id);
    tree.active_tab_id = Some(tab_id);
    let mut workspace = ShellWorkspace::new();
    let _ = workspace.open_window(
        scry_runtime::RuntimeWindowId::unique(),
        tree,
        scry_core::WindowGeometry::default(),
        true,
    );

    let th6100 = sample_thread(6100, 6101, "Unified archive thread", 1_794_700_800);
    tabs.entry_or_default(tab_id, false)
        .set_thread(Some(th6100.clone()));
    tabs.entry_or_default(priv_tab_id, true)
        .set_thread(Some(sample_thread(6200, 6201, "Private thread", 1_794_700_800)));

    let ctx_for = |tid: scry_core::TabId| PluginUpdateContext {
        active_tab: Some(tid),
        ..Default::default()
    };

    async fn pump_task(
        core: &mut XPlugin,
        tabs: &mut PluginTabStore<scry_plugin_x::XTabSession>,
        workspace: &ShellWorkspace,
        media: &mut MediaStore,
        active_tab: scry_core::TabId,
        task: PluginTask<XMessage>,
    ) {
        let (ready, futs) = task.into_parts();
        let mut msgs = ready;
        for f in futs {
            msgs.push(f.await);
        }
        for msg in msgs {
            let _ = core.update(
                PluginUpdateContext {
                    active_tab: Some(active_tab),
                    ..Default::default()
                },
                PluginStateRef {
                    tabs,
                    topology: PluginTopology::new(workspace, "x", Some(active_tab), &[]),
                    media,
                },
                msg,
            );
        }
    }

    pump_task(&mut core, &mut tabs, &workspace, &mut media, tab_id, init_task).await;

    // 4. SharedKeybind `Ctrl+Alt+a` (STREAM_ACTION_TOGGLE_ARCHIVE_THREAD) archives & unarchives under RollingWithArchived
    let out = core.on_event(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(tabs.get(tab_id).expect("t").is_archived());
    assert!(!tabs.get(tab_id).expect("t").archive_state.is_full_media_archived);
    pump_task(&mut core, &mut tabs, &workspace, &mut media, tab_id, out.tasks).await;
    assert!(store.is_thread_pinned(6100).expect("q"));
    assert_eq!(core.cached_store_stats.pinned_threads, 1);

    // Unarchive under RollingWithArchived -> demotes back to rolling cache (pinned = false, still cached)
    let out = core.on_event(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(!tabs.get(tab_id).expect("t").is_archived());
    pump_task(&mut core, &mut tabs, &workspace, &mut media, tab_id, out.tasks).await;
    assert!(!store.is_thread_pinned(6100).expect("q"));
    let demoted = store
        .load_thread(6100)
        .expect("q")
        .expect("demoted thread remains in rolling cache");
    assert!(!demoted.pinned);

    // 5. SharedKeybind `Alt+Shift+a` (STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA) archives & marks full_media_archived
    let out = core.on_event(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA.to_string()),
    );
    assert!(tabs.get(tab_id).expect("t").is_archived());
    assert!(tabs.get(tab_id).expect("t").archive_state.is_full_media_archived);
    // While full-media downloads are in flight, button is Downloading (disabled)
    assert_eq!(
        tabs.get(tab_id)
            .expect("t")
            .archive_state
            .full_media_button_state(true),
        FullMediaButtonState::Downloading
    );
    assert!(
        !tabs
            .get(tab_id)
            .expect("t")
            .archive_state
            .full_media_button_state(true)
            .is_enabled()
    );
    // Once full-media downloads finish verified, button is Complete (disabled) until any media is missing
    tabs.get_mut(tab_id)
        .expect("t")
        .archive_state
        .finish_full_media_download(true);
    assert_eq!(
        tabs.get(tab_id)
            .expect("t")
            .archive_state
            .full_media_button_state(false),
        FullMediaButtonState::Complete
    );
    assert!(
        !tabs
            .get(tab_id)
            .expect("t")
            .archive_state
            .full_media_button_state(false)
            .is_enabled()
    );
    assert_eq!(
        tabs.get(tab_id)
            .expect("t")
            .archive_state
            .full_media_button_state(true),
        FullMediaButtonState::Actionable
    );
    pump_task(&mut core, &mut tabs, &workspace, &mut media, tab_id, out.tasks).await;
    assert!(store.is_thread_pinned(6100).expect("q"));

    // 6. Unarchive under ArchivedOnly -> removes from disk while keeping tab in RAM
    let _ = core.update(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        XMessage::SetRetentionPolicy(RetentionPolicy::ArchivedOnly),
    );
    let out = core.update(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        XMessage::TogglePinThread(tab_id),
    );
    assert!(!tabs.get(tab_id).expect("t").is_archived());
    assert!(tabs.get(tab_id).expect("t").thread().is_some(), "open tab stays in RAM");
    pump_task(&mut core, &mut tabs, &workspace, &mut media, tab_id, out.tasks).await;
    assert!(
        store.load_thread(6100).expect("q").is_none(),
        "ArchivedOnly unarchive must remove thread from disk"
    );

    // 7. Unarchive under ArchiveEverything -> sets explicitly_unarchived = true so refresh does not re-archive
    let _ = core.update(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        XMessage::SetRetentionPolicy(RetentionPolicy::ArchiveEverything),
    );
    let out = core.update(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        XMessage::TogglePinThread(tab_id),
    );
    assert!(tabs.get(tab_id).expect("t").is_archived());
    pump_task(&mut core, &mut tabs, &workspace, &mut media, tab_id, out.tasks).await;
    let out = core.update(
        ctx_for(tab_id),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "x", Some(tab_id), &[]),
            media: &mut media,
        },
        XMessage::TogglePinThread(tab_id),
    );
    assert!(!tabs.get(tab_id).expect("t").is_archived());
    assert!(tabs.get(tab_id).expect("t").archive_state.explicitly_unarchived);
    pump_task(&mut core, &mut tabs, &workspace, &mut media, tab_id, out.tasks).await;
    assert!(store.load_thread(6100).expect("q").is_none());

    // 8. PrivateTab is strictly zero-disk-write for both Ctrl+Alt+a and Alt+Shift+a
    for action_id in [
        STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
        STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
    ] {
        let out = core.on_event(
            ctx_for(priv_tab_id),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, "x", Some(priv_tab_id), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(action_id.to_string()),
        );
        pump_task(&mut core, &mut tabs, &workspace, &mut media, priv_tab_id, out.tasks).await;
    }
    assert!(!tabs.get(priv_tab_id).expect("pt").is_archived());
    assert!(
        !tabs
            .get(priv_tab_id)
            .expect("pt")
            .archive_state
            .is_full_media_archived
    );
    assert!(store.load_thread(6200).expect("q").is_none());

    // 9. RollingPruneThrottle throttles automatic ingests to at most once every 30s,
    //    while explicit manual prune_rolling_cache bypasses the throttle immediately!
    let t0 = 1_800_000_000i64;
    let expired_thread = sample_thread(6300, 6301, "Expired rolling thread", t0 - 40 * 86_400);
    store
        .ingest_thread(
            &expired_thread,
            RetentionPolicy::RollingWithArchived,
            false,
            t0 - 40 * 86_400,
        )
        .expect("ingest expired");
    assert!(store.prune_rolling_cache_throttled(t0, 30, 2048).expect("first throttled"));
    assert!(store.load_thread(6300).expect("q").is_none());

    // Second automatic prune 10s later is throttled and does not run
    let expired_thread2 = sample_thread(6302, 6303, "Expired rolling thread 2", t0 - 40 * 86_400);
    store
        .ingest_thread(
            &expired_thread2,
            RetentionPolicy::RollingWithArchived,
            false,
            t0 - 40 * 86_400,
        )
        .expect("ingest expired 2");
    assert!(
        !store
            .prune_rolling_cache_throttled(t0 + 10, 30, 2048)
            .expect("throttled skip")
    );
    assert!(
        store.load_thread(6302).expect("q").is_some(),
        "throttled automatic prune must skip within 30s window"
    );

    // Explicit manual prune bypasses the 30s throttle immediately
    store
        .prune_rolling_cache(t0 + 10, 30, 2048)
        .expect("manual prune");
    assert!(
        store.load_thread(6302).expect("q").is_none(),
        "explicit manual prune must bypass 30s throttle"
    );
}

#[tokio::test]
async fn saved_media_quicksave_save_as_private_export_and_open_file_explorer() {
    use scry_core::{
        PluginTabStore, STREAM_ACTION_OPEN_FILE_EXPLORER, STREAM_ACTION_SAVE_FOCUSED_MEDIA,
        STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS, ShellSettings, TabId,
    };
    use scry_plugin_x::{XMessage, XPlugin, XRoute, XSettings, X_PLUGIN_ID};
    use scry_runtime::{
        FileDialogKind, MediaStore, PluginContext, PluginCore, PluginEvent, PluginStateRef,
        PluginTask, PluginTopology, PluginUpdateContext, ShellProfile, ShellWorkspace,
    };

    let sandbox = TestSandbox::new("x_saved_media_and_file_explorer");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let pctx: PluginContext = profile.plugin_context(X_PLUGIN_ID);
    let default_saved_dir = pctx.saved_media_dir.clone();

    let mut core = XPlugin::new();
    let mut tabs: PluginTabStore<scry_plugin_x::XTabSession> = PluginTabStore::new();
    let mut media = MediaStore::new();
    let _init_task = core.init(&pctx, XSettings::default(), &mut tabs);
    assert_eq!(core.effective_saved_media_dir(), default_saved_dir);

    let store = core.store.clone().expect("store");
    let valid_png: Vec<u8> = vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE,
    ];
    let private_png: Vec<u8> = vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x02, 0x00, 0x00, 0x00, 0xFD,
        0xD4, 0x9A, 0x73,
    ];

    // Setup 4 tabs:
    // 1: Normal ConversationThread (7100, archived/pinned)
    // 2: Normal ConversationThread (7200, rolling cache only)
    // 3: Normal HomeTimeline (no thread)
    // 4: Private ConversationThread (7300, private MediaStore bytes only)
    let tab_archived: TabId = 1;
    let tab_rolling: TabId = 2;
    let tab_timeline: TabId = 3;
    let tab_private: TabId = 4;

    let r_arch = XRoute::ConversationThread {
        status_id: 7100,
        author_hint: Some("focal_dev".to_string()),
    };
    let r_roll = XRoute::ConversationThread {
        status_id: 7200,
        author_hint: Some("focal_dev".to_string()),
    };
    let r_tl = XRoute::HomeTimeline {
        mode: Default::default(),
    };
    let r_priv = XRoute::ConversationThread {
        status_id: 7300,
        author_hint: Some("priv_dev".to_string()),
    };

    let mut tree = scry_core::TabTree::new();
    for (tid, title, route, is_priv) in [
        (tab_archived, "Archived 7100", &r_arch, false),
        (tab_rolling, "Rolling 7200", &r_roll, false),
        (tab_timeline, "Home", &r_tl, false),
        (tab_private, "Private 7300", &r_priv, true),
    ] {
        let pr = scry_runtime::PluginRoute::from_typed(
            X_PLUGIN_ID,
            core.route_meta(route),
            route,
        )
        .expect("plugin route");
        let mut node = scry_core::TabNode::new(
            tid,
            None,
            title.to_string(),
            scry_core::ShellTabKind::View(pr),
        );
        node.is_private = is_priv;
        tree.nodes.insert(tid, node);
        tree.root_tabs.push(tid);
    }
    tree.active_tab_id = Some(tab_archived);

    let mut workspace = ShellWorkspace::new();
    let _ = workspace.open_window(
        scry_runtime::RuntimeWindowId::unique(),
        tree,
        scry_core::WindowGeometry::default(),
        true,
    );

    let now = 1_800_000_000i64;
    let th7100 = sample_thread(7100, 7101, "Archived thread 7100", now);
    store
        .ingest_thread(&th7100, RetentionPolicy::RollingWithArchived, true, now)
        .expect("ingest pinned 7100");
    let orig_7100 = store
        .write_orig_bytes(7100, "m_7100", "orig.png", &valid_png, true, now)
        .expect("write orig 7100");
    let t1 = tabs.entry_or_default(tab_archived, false);
    t1.set_thread(Some(th7100));
    t1.archive_state.is_archived = true;
    t1.media_origs
        .insert("m_7100".to_string(), scry_core::MediaKey::disk(orig_7100.clone()));

    let th7200 = sample_thread(7200, 7201, "Rolling thread 7200", now);
    store
        .ingest_thread(&th7200, RetentionPolicy::RollingWithArchived, false, now)
        .expect("ingest rolling 7200");
    tabs.entry_or_default(tab_rolling, false)
        .set_thread(Some(th7200));

    tabs.entry_or_default(tab_timeline, false);

    let th7300 = sample_thread(7300, 7301, "Private thread 7300", now);
    let priv_key = scry_core::MediaKey::ephemeral("m_7300_orig");
    media.store_private_bytes(&priv_key, private_png.clone());
    let t4 = tabs.entry_or_default(tab_private, true);
    t4.set_thread(Some(th7300));
    t4.media_origs.insert("m_7300".to_string(), priv_key);

    async fn pump_x_task(
        core: &mut XPlugin,
        tabs: &mut PluginTabStore<scry_plugin_x::XTabSession>,
        workspace: &ShellWorkspace,
        media: &mut MediaStore,
        active_tab: TabId,
        is_private: bool,
        task: PluginTask<XMessage>,
    ) {
        let (ready, futs) = task.into_parts();
        let mut msgs = ready;
        for f in futs {
            msgs.push(f.await);
        }
        for msg in msgs {
            let out = core.update(
                PluginUpdateContext {
                    active_tab: Some(active_tab),
                    is_private,
                    ..Default::default()
                },
                PluginStateRef {
                    tabs,
                    topology: PluginTopology::new(workspace, X_PLUGIN_ID, Some(active_tab), &[]),
                    media,
                },
                msg,
            );
            let (r2, f2) = out.tasks.into_parts();
            assert!(r2.is_empty() && f2.is_empty());
        }
    }

    // 1. Alt+Shift+m Quick-Save on archived tab -> writes focal_dev_7100_0.png, then collision-safe (1)
    let out1 = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_archived),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_archived), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA.to_string()),
    );
    pump_x_task(&mut core, &mut tabs, &workspace, &mut media, tab_archived, false, out1.tasks)
        .await;
    let first_saved = default_saved_dir.join("focal_dev_7100_0.png");
    assert_eq!(std::fs::read(&first_saved).expect("read first saved"), valid_png);

    let out2 = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_archived),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_archived), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA.to_string()),
    );
    pump_x_task(&mut core, &mut tabs, &workspace, &mut media, tab_archived, false, out2.tasks)
        .await;
    let second_saved = default_saved_dir.join("focal_dev_7100_0 (1).png");
    assert_eq!(
        std::fs::read(&second_saved).expect("read collision-safe saved"),
        valid_png
    );

    // 2. Alt+Shift+m Quick-Save inside PrivateTab -> exports from MediaStore private bytes without touching XStore!
    let out_priv = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_private),
            is_private: true,
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_private), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA.to_string()),
    );
    pump_x_task(&mut core, &mut tabs, &workspace, &mut media, tab_private, true, out_priv.tasks)
        .await;
    let priv_saved = default_saved_dir.join("focal_dev_7300_0.png");
    assert_eq!(
        std::fs::read(&priv_saved).expect("read private saved media"),
        private_png
    );
    assert!(
        store.load_thread(7300).expect("query 7300").is_none(),
        "PrivateTab Quick-Save must never write to XStore RollingCache or ThreadArchive"
    );
    assert!(
        store.find_orig_media_path("m_7300").is_none(),
        "PrivateTab Quick-Save must never persist media to XStore"
    );

    // 3. Ctrl+Alt+m Save Media As… -> emits FileDialogRequest::save_file; picking path writes file
    let out_save_as = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_archived),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_archived), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS.to_string()),
    );
    assert_eq!(out_save_as.file_dialogs.len(), 1);
    let dlg = &out_save_as.file_dialogs[0];
    assert!(matches!(dlg.spec.kind, FileDialogKind::PickSaveFile { .. }));
    assert_eq!(dlg.spec.title, "Save Media As…");
    assert_eq!(
        dlg.spec.initial_path.as_deref(),
        Some(default_saved_dir.join("focal_dev_7100_0.png").as_path())
    );
    let custom_dest = sandbox.join("custom_exports").join("picked_media.png");
    let picked_msg = (dlg.on_picked)(Some(custom_dest.clone()));
    let out_picked = core.update(
        PluginUpdateContext {
            active_tab: Some(tab_archived),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_archived), &[]),
            media: &mut media,
        },
        picked_msg,
    );
    pump_x_task(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_archived,
        false,
        out_picked.tasks,
    )
    .await;
    assert_eq!(std::fs::read(&custom_dest).expect("read save-as dest"), valid_png);

    // Also verify 💾 button message (`SavePostMedia { save_as: true }`) emits FileDialogRequest
    let out_btn = core.update(
        PluginUpdateContext {
            active_tab: Some(tab_archived),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_archived), &[]),
            media: &mut media,
        },
        XMessage::SavePostMedia {
            tab_id: tab_archived,
            status_id: 7100,
            attachment_idx: 0,
            save_as: true,
        },
    );
    assert_eq!(out_btn.file_dialogs.len(), 1);
    assert!(matches!(
        out_btn.file_dialogs[0].spec.kind,
        FileDialogKind::PickSaveFile { .. }
    ));

    // 4. Ctrl+e Open in File Manager target resolution
    // 4a. PrivateTab -> strict no-op
    core.opened_folders.clear();
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_private),
            is_private: true,
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_private), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_OPEN_FILE_EXPLORER.to_string()),
    );
    assert!(
        core.opened_folders.is_empty(),
        "Ctrl+e must be a strict no-op in PrivateTabs"
    );

    // 4b. Permanently archived thread -> opens its existing thread archive dir
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_archived),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_archived), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_OPEN_FILE_EXPLORER.to_string()),
    );
    assert_eq!(
        core.opened_folders.last().map(std::path::PathBuf::as_path),
        orig_7100.parent(),
        "Ctrl+e on permanently archived thread with on-disk folder must open thread archive dir"
    );

    // 4c. RollingCache thread -> opens rolling_cache_dir
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_rolling),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_rolling), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_OPEN_FILE_EXPLORER.to_string()),
    );
    assert_eq!(
        core.opened_folders.last().map(std::path::PathBuf::as_path),
        Some(store.rolling_cache_dir()),
        "Ctrl+e on RollingCache thread must open rolling_cache_dir"
    );

    // 4d. Timeline tab -> opens saved_media_dir, and honors saved_media_dir_override changes
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_timeline),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_timeline), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_OPEN_FILE_EXPLORER.to_string()),
    );
    assert_eq!(
        core.opened_folders.last().map(std::path::PathBuf::as_path),
        Some(default_saved_dir.as_path()),
        "Ctrl+e on timeline tab must fall back to saved_media_dir"
    );

    let custom_saved_dir = sandbox.join("custom_saved_media");
    let updated_shell = ShellSettings {
        saved_media_dir_override: Some(custom_saved_dir.clone()),
        ..Default::default()
    };
    core.on_shell_settings_changed(&updated_shell);
    assert_eq!(core.effective_saved_media_dir(), custom_saved_dir);

    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_timeline),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_timeline), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_OPEN_FILE_EXPLORER.to_string()),
    );
    assert_eq!(
        core.opened_folders.last().map(std::path::PathBuf::as_path),
        Some(custom_saved_dir.as_path()),
        "Ctrl+e must honor updated saved_media_dir_override"
    );
}

#[test]
fn agent_bridge_lists_archives_searches_fetches_and_saves_media_from_local_x_store() {
    use scry_plugin_x::{XCore, X_PLUGIN_ID};
    use scry_runtime::{
        AgentArchiveListOptions, AgentFetchOptions, AgentSearchOptions, AgentSearchScope,
        PluginCore, ShellProfile, sha256_hex,
    };

    let sandbox = TestSandbox::new("x_agent_bridge_local_store");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let ctx = profile.plugin_context(X_PLUGIN_ID);

    let store = XStore::from_settings_with_rolling_dir(
        &ctx.plugin_data_dir,
        &ctx.rolling_cache_dir,
        &scry_plugin_x::XSettings::default(),
    );

    let ts_old: i64 = 1_800_000_100;
    let ts_new: i64 = 1_800_000_500;

    // 1. Archive two pinned threads (one with full media, one metadata-only) and one unpinned rolling thread
    let old_thread = sample_thread(8100, 8101, "Older Rust async systems note", ts_old);
    store
        .ingest_thread(&old_thread, RetentionPolicy::ArchiveEverything, true, ts_old)
        .expect("ingest old pinned thread");

    let mut new_thread = sample_thread(
        8200,
        8201,
        "Newest AgentBridge architecture thread\nSecond line details",
        ts_new,
    );
    if let Some(ref mut fp) = new_thread.focal_post {
        fp.author.handle = "rust_dev".to_string();
    }
    if let Some((rep, _)) = new_thread.replies.first_mut() {
        rep.text = "Reply mentioning headless MCP bridge".to_string();
        rep.author.handle = "mcp_reviewer".to_string();
    }
    store
        .ingest_thread(&new_thread, RetentionPolicy::ArchiveEverything, true, ts_new)
        .expect("ingest new pinned thread");
    store
        .set_thread_full_media_archived(8200, true)
        .expect("mark full media archived");

    let png_bytes = vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 1, 2, 3, 4,
    ];
    let orig_path = store
        .write_orig_bytes(8200, "m_8200", "orig.png", &png_bytes, true, ts_new)
        .expect("write orig media");
    assert!(orig_path.is_file());

    let rolling_thread = sample_thread(8300, 8301, "Ephemeral rolling thread", ts_new + 50);
    store
        .ingest_thread(
            &rolling_thread,
            RetentionPolicy::RollingWithArchived,
            false,
            ts_new + 50,
        )
        .expect("ingest rolling thread");

    let core = XCore::new();

    // 2. agent_list_archives: newest-first, excludes unpinned rolling thread, supports filters & pagination
    let all_archives = core
        .agent_list_archives(&ctx, &AgentArchiveListOptions::default())
        .expect("agent_list_archives");
    assert_eq!(all_archives.len(), 2);
    assert_eq!(all_archives[0].thread_id, "8200");
    assert_eq!(all_archives[0].plugin_id, X_PLUGIN_ID);
    assert_eq!(all_archives[0].site, "x.com");
    assert_eq!(all_archives[0].author.as_deref(), Some("@rust_dev"));
    assert_eq!(all_archives[0].title, "Newest AgentBridge architecture thread");
    assert!(all_archives[0].is_full_media_archived);
    assert_eq!(all_archives[0].replies_count, 1);
    assert_eq!(all_archives[1].thread_id, "8100");
    assert!(!all_archives[1].is_full_media_archived);

    let full_media_only = core
        .agent_list_archives(
            &ctx,
            &AgentArchiveListOptions {
                full_media_only: true,
                ..Default::default()
            },
        )
        .expect("agent_list_archives full_media_only");
    assert_eq!(full_media_only.len(), 1);
    assert_eq!(full_media_only[0].thread_id, "8200");

    let filtered = core
        .agent_list_archives(
            &ctx,
            &AgentArchiveListOptions {
                query: Some("async".to_string()),
                ..Default::default()
            },
        )
        .expect("agent_list_archives query");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].thread_id, "8100");

    // 3. agent_search(Archive): matches both focal post and reply text, respects handle target
    let reply_hits = core
        .agent_search(
            &ctx,
            &AgentSearchOptions {
                query: "headless MCP".to_string(),
                scope: AgentSearchScope::Archive,
                plugin: Some(X_PLUGIN_ID.to_string()),
                target: None,
                limit: 10,
            },
        )
        .expect("agent_search archive");
    assert_eq!(reply_hits.len(), 1);
    assert_eq!(reply_hits[0].source, "archive");
    assert_eq!(reply_hits[0].plugin_id, X_PLUGIN_ID);
    assert!(reply_hits[0].url.ends_with("/rust_dev/status/8200"));
    assert!(reply_hits[0].snippet.contains("headless MCP"));
    assert!(reply_hits[0].is_archived);
    assert!(reply_hits[0].is_full_media_archived);

    let target_miss = core
        .agent_search(
            &ctx,
            &AgentSearchOptions {
                query: "AgentBridge".to_string(),
                scope: AgentSearchScope::Archive,
                plugin: Some(X_PLUGIN_ID.to_string()),
                target: Some("@other_handle".to_string()),
                limit: 10,
            },
        )
        .expect("agent_search target miss");
    assert!(target_miss.is_empty());

    // 4. agent_fetch on archived thread returns normalized AgentDocument with local_path on media
    let doc = core
        .agent_fetch(
            &ctx,
            "https://x.com/rust_dev/status/8200",
            &AgentFetchOptions::default(),
        )
        .expect("agent_fetch archived thread");
    assert_eq!(doc.plugin_id, X_PLUGIN_ID);
    assert_eq!(doc.route_kind, "thread");
    assert!(doc.is_archived);
    assert!(doc.is_full_media_archived);
    assert_eq!(doc.total_items, 2);
    assert_eq!(doc.items.len(), 2);
    assert_eq!(doc.items[0].id, "8200");
    assert_eq!(doc.items[0].author, "@rust_dev");
    assert!(doc.items[0].is_op);
    assert_eq!(doc.items[0].media.len(), 1);
    assert_eq!(doc.items[0].media[0].kind, "image");
    assert_eq!(doc.items[0].media[0].local_path.as_deref(), Some(orig_path.as_path()));
    assert_eq!(doc.items[1].id, "8201");
    assert_eq!(doc.items[1].parent_id.as_deref(), Some("8200"));

    let filtered_doc = core
        .agent_fetch(
            &ctx,
            "https://x.com/rust_dev/status/8200",
            &AgentFetchOptions {
                post_ids: vec!["8201".to_string()],
                ..Default::default()
            },
        )
        .expect("agent_fetch post_ids filter");
    assert_eq!(filtered_doc.total_items, 1);
    assert_eq!(filtered_doc.items.len(), 1);
    assert_eq!(filtered_doc.items[0].id, "8201");

    // 5. agent_save_media exports local XStore orig media into ctx.saved_media_dir and custom path
    let saved = core
        .agent_save_media(
            &ctx,
            "https://x.com/rust_dev/status/8200",
            None,
            0,
            None,
        )
        .expect("agent_save_media to SavedMedia");
    assert_eq!(saved.plugin_id, X_PLUGIN_ID);
    assert_eq!(saved.bytes, png_bytes.len());
    assert_eq!(saved.sha256, sha256_hex(&png_bytes));
    assert!(saved.saved_path.starts_with(&ctx.saved_media_dir));
    assert_eq!(
        std::fs::read(&saved.saved_path).expect("read saved media"),
        png_bytes
    );

    let explicit_out = sandbox.join("exported").join("custom_x_media.png");
    let saved_explicit = core
        .agent_save_media(
            &ctx,
            "https://x.com/rust_dev/status/8200",
            Some("8200"),
            0,
            Some(&explicit_out),
        )
        .expect("agent_save_media explicit path");
    assert_eq!(saved_explicit.saved_path, explicit_out);
    assert_eq!(saved_explicit.sha256, sha256_hex(&png_bytes));
    assert_eq!(
        std::fs::read(&explicit_out).expect("read explicit saved media"),
        png_bytes
    );
}



