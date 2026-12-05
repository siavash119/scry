use std::collections::HashMap;

use scry_core::{NavAction, PluginTabStore, ShellTabKind, TabTree, WindowGeometry};
use scry_runtime::{
    PluginCore, PluginEvent, PluginRoute, PluginRouteMeta, PluginStateRef, PluginTopology,
    PluginUpdateContext, ScrollOp, ShellWorkspace,
};
use scry_plugin_chan::core::geometry::source_thread_badge_for_site;
use scry_plugin_chan::core::{CHAN_PLUGIN_ID, ChanCore, IngestionPhase, Message};
use scry_plugin_chan::model::api::endpoint::{ChanSite, SiteId};
use scry_plugin_chan::model::api::post::Post;
use scry_plugin_chan::model::api::{ChanTaskError, Thread};
use scry_plugin_chan::model::archive_store::ArchiveStore;
use scry_plugin_chan::model::command::ChanCommand;
use scry_plugin_chan::model::repository::ChanRepository;
use scry_plugin_chan::model::session::{TabSession, ThreadIngestParams};
use scry_plugin_chan::model::settings::{AppSettings, TestSandbox};
use scry_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt, TabKind};

#[test]
fn test_tab_session_ingest_thread_consolidates_cached_disk_remote_synced_and_errors() {
    let mut session = TabSession::with_default_viewport(true, 960.0, 720.0);
    let tab_kind = TabKind::thread("g", 100, "", "4chan");

    let cached_thread = Thread::new(vec![
        Post {
            no: 100,
            resto: 0,
            time: 1_700_000_000,
            sub: Some("Unified Ingestion".to_string()),
            com: Some("OP body".to_string()),
            ..Default::default()
        },
        Post {
            no: 101,
            resto: 100,
            time: 1_700_000_010,
            com: Some("Cached reply".to_string()),
            ..Default::default()
        },
    ]);

    session.set_scroll_y(180.0);
    let tr_cached = session.ingest_thread(
        cached_thread,
        ThreadIngestParams {
            tab_kind: &tab_kind,
            actual_thread_no: Some(100),
            phase: IngestionPhase::CachedDisk {
                needs_remote_catchup: true,
            },
            merge_ghosts: true,
            is_active_tab: true,
            is_auto_update: false,
            is_private: false,
            extra_dead: false,
            node_unread: 0,
            show_archive_subposts: true,
            auto_scroll_at_bottom: true,
            auto_scroll_background_at_bottom: false,
            filters: &[],
        },
    );
    assert_eq!(tr_cached.scroll, Some(ScrollOp::ScrollToY(180.0)));
    assert_eq!(
        tr_cached.auto_title.as_deref(),
        Some("/g/ - Unified Ingestion")
    );
    assert_eq!(session.thread_data().map(|t| t.posts.len()), Some(2));

    // RemoteSynced appends a new post while focused at bottom -> follows bottom
    session.focus_item(1);
    let remote_thread = Thread::new(vec![
        Post {
            no: 100,
            resto: 0,
            time: 1_700_000_000,
            sub: Some("Unified Ingestion".to_string()),
            com: Some("OP body".to_string()),
            ..Default::default()
        },
        Post {
            no: 101,
            resto: 100,
            time: 1_700_000_010,
            deleted: Some(1),
            com: Some("Cached reply".to_string()),
        ..Default::default()
        },
        Post {
            no: 102,
            resto: 100,
            time: 1_700_000_020,
            com: Some("Remote new reply".to_string()),
            ..Default::default()
        },
    ]);
    let tr_remote = session.ingest_thread(
        remote_thread,
        ThreadIngestParams {
            tab_kind: &tab_kind,
            actual_thread_no: Some(100),
            phase: IngestionPhase::RemoteSynced,
            merge_ghosts: true,
            is_active_tab: true,
            is_auto_update: false,
            is_private: false,
            extra_dead: false,
            node_unread: 0,
            show_archive_subposts: true,
            auto_scroll_at_bottom: true,
            auto_scroll_background_at_bottom: false,
            filters: &[],
        },
    );
    assert_eq!(tr_remote.scroll, Some(ScrollOp::SnapBottom));
    assert_eq!(session.focused_idx(), 2);
    assert_eq!(session.unread_count(), 0);

    // 404 error marks dead and produces 404 alert badge
    let tr_err = session.ingest_thread_error(
        &ChanTaskError::NotFound("404".to_string()),
        None,
        ThreadIngestParams {
            tab_kind: &tab_kind,
            actual_thread_no: Some(100),
            phase: IngestionPhase::RemoteSynced,
            merge_ghosts: false,
            is_active_tab: true,
            is_auto_update: false,
            is_private: false,
            extra_dead: false,
            node_unread: 0,
            show_archive_subposts: true,
            auto_scroll_at_bottom: true,
            auto_scroll_background_at_bottom: false,
            filters: &[],
        },
    );
    assert!(session.is_dead());
    assert_eq!(
        tr_err.badge.and_then(|b| b.alert_label).as_deref(),
        Some("404")
    );
}

#[test]
fn test_you_post_map_isolates_same_board_and_post_no_across_4chan_and_8chan_moe() {
    let mut session = TabSession::default();
    let four = SiteId::four_chan();
    let moe = SiteId::eight_chan_moe();

    let mut db_map = HashMap::new();
    db_map.insert(
        (four.clone(), "v".to_string()),
        HashMap::from([(500_u64, "pw_4chan".to_string())]),
    );
    db_map.insert((moe.clone(), "v".to_string()), HashMap::new());
    session.merge_site_board_you_posts(db_map);

    let mut post_4chan_500 = Post {
        no: 500,
        time: 10,
        com: Some("My 4chan /v/ post".to_string()),
        ..Default::default()
    };
    post_4chan_500.stamp_context(&four, "v", 500);

    let mut post_moe_500 = Post {
        no: 500,
        time: 11,
        com: Some("Someone else's 8chan.moe /v/ post".to_string()),
        ..Default::default()
    };
    post_moe_500.stamp_context(&moe, "v", 500);

    let mut reply_4chan = Post {
        no: 501,
        resto: 500,
        time: 12,
        com: Some(">>500 replying on 4chan".to_string()),
        ..Default::default()
    };
    reply_4chan.stamp_context(&four, "v", 500);

    let mut reply_moe = Post {
        no: 501,
        resto: 500,
        time: 13,
        com: Some(">>500 replying on 8chan.moe".to_string()),
        ..Default::default()
    };
    reply_moe.stamp_context(&moe, "v", 500);

    assert!(session.is_post_you("v", &post_4chan_500));
    assert!(
        !session.is_post_you("v", &post_moe_500),
        "8chan.moe:/v/#500 must NOT inherit 4chan:/v/#500 (You) status"
    );
    assert!(session.post_quotes_you("v", &reply_4chan));
    assert!(
        !session.post_quotes_you("v", &reply_moe),
        "8chan.moe:/v/ reply quoting >>500 must NOT false-positive on 4chan:/v/#500"
    );
    assert!(
        session
            .you_posts_for_post("v", &reply_4chan)
            .contains_key(&500)
    );
    assert!(
        !session
            .you_posts_for_post("v", &reply_moe)
            .contains_key(&500)
    );
}

#[tokio::test]
async fn test_mixed_site_container_plugin_merged_interleaves_sites_pills_and_routing() {
    let sandbox = TestSandbox::new("mixed_site_container_merged");
    let store_4chan = ArchiveStore::with_site(sandbox.path(), SiteId::four_chan());
    let store_moe = ArchiveStore::with_site(sandbox.path(), SiteId::eight_chan_moe());

    let mut t_4chan = Thread::new(vec![Post {
        no: 456,
        resto: 0,
        time: 1_700_000_010,
        sub: Some("4chan /g/ thread".to_string()),
        com: Some("4chan post".to_string()),
        ..Default::default()
    }]);
    t_4chan.stamp_context(&SiteId::four_chan(), "g", 456);
    store_4chan.save_thread("g", 456, &t_4chan).unwrap();

    let mut t_moe = Thread::new(vec![Post {
        no: 123,
        resto: 0,
        time: 1_700_000_020,
        sub: Some("8chan.moe /tech/ thread".to_string()),
        com: Some("8chan post".to_string()),
        ..Default::default()
    }]);
    t_moe.stamp_context(&SiteId::eight_chan_moe(), "tech", 123);
    store_moe.save_thread("tech", 123, &t_moe).unwrap();

    let settings = AppSettings {
        storage_directory: sandbox.path().to_path_buf(),
        ..AppSettings::default()
    };
    let repo = ChanRepository::with_fixtures_and_registry(
        ChanSite::four_chan(),
        settings.site_registry.clone(),
        sandbox.path(),
    );

    let children = vec![
        scry_plugin_chan::model::tab::ChildThreadInfo {
            tab_id: 11,
            board_code: "g".to_string(),
            thread_no: 456,
            title: "4chan /g/".to_string(),
            site: "4chan".to_string(),
            is_private: false,
        },
        scry_plugin_chan::model::tab::ChildThreadInfo {
            tab_id: 12,
            board_code: "tech".to_string(),
            thread_no: 123,
            title: "8chan /tech/".to_string(),
            site: "8chan.moe".to_string(),
            is_private: false,
        },
    ];

    let (_phase, merged_res) = repo
        .load_container_cached_or_remote(false, children, HashMap::new())
        .await;
    let merged = merged_res.expect("mixed-site container must load");
    assert_eq!(merged.posts.len(), 2);
    assert_eq!(merged.posts[0].site_id, SiteId::four_chan());
    assert_eq!(merged.posts[0].board_code, "g");
    assert_eq!(merged.posts[0].post.no, 456);
    assert_eq!(merged.posts[1].site_id, SiteId::eight_chan_moe());
    assert_eq!(merged.posts[1].board_code, "tech");
    assert_eq!(merged.posts[1].post.no, 123);

    // Verify source pills: 4chan default renders `[/g/#456]`, 8chan.moe renders `[8chan.moe:/tech/#123]`
    let pill_4c = source_thread_badge_for_site(
        Some(&merged.posts[0].site_id),
        &SiteId::four_chan(),
        &merged.posts[0].board_code,
        merged.posts[0].thread_no,
        1.0,
    );
    let pill_moe = source_thread_badge_for_site(
        Some(&merged.posts[1].site_id),
        &SiteId::four_chan(),
        &merged.posts[1].board_code,
        merged.posts[1].thread_no,
        1.0,
    );
    assert_eq!(pill_4c.label.as_ref(), "[/g/#456]");
    assert_eq!(pill_moe.label.as_ref(), "[8chan.moe:/tech/#123]");

    // Verify `O` (`open_image_external` / `VisitOriginThread`) on focused 8chan.moe post routes to `site: "8chan.moe"`
    let mut core = ChanCore::with_settings(settings);
    let mut tabs = PluginTabStore::<TabSession>::new();
    let mut media = scry_runtime::MediaStore::new();
    let mut tree = TabTree::new();
    let cid = tree.add_container(None, "Tech Container".to_string());
    let c1_route = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        PluginRouteMeta {
            canonical_uri: Some("https://boards.4chan.org/g/thread/456".to_string()),
            default_title: "/g/ - #456".to_string(),
            icon: "💬".to_string(),
            display_type: "Thread".to_string(),
        },
        &ChanRoute::Thread {
            board_code: "g".to_string(),
            thread_no: 456,
            title: String::new(),
            site: "4chan".to_string(),
        },
    )
    .unwrap();
    let c2_route = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        PluginRouteMeta {
            canonical_uri: Some("https://8chan.moe/tech/res/123.html".to_string()),
            default_title: "[8chan.moe] /tech/ - #123".to_string(),
            icon: "💬".to_string(),
            display_type: "Thread".to_string(),
        },
        &ChanRoute::Thread {
            board_code: "tech".to_string(),
            thread_no: 123,
            title: String::new(),
            site: "8chan.moe".to_string(),
        },
    )
    .unwrap();
    tree.add_tab_unfocused(
        Some(cid),
        "/g/ - #456".to_string(),
        ShellTabKind::View(c1_route),
    );
    tree.add_tab_unfocused(
        Some(cid),
        "[8chan.moe] /tech/ - #123".to_string(),
        ShellTabKind::View(c2_route),
    );
    let (ws, _) = ShellWorkspace::from_single_tree(
        scry_runtime::RuntimeWindowId(1),
        tree,
        WindowGeometry::default(),
    );

    {
        let st = tabs.entry_or_default(cid, false);
        st.set_merged_posts(merged.posts);
        st.focus_item(1); // focus 8chan.moe:/tech/#123
    }

    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cid), &[]);
    let out = PluginCore::on_event(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        PluginEvent::KeybindAction("open_image_external".to_string()),
    );
    let opened = out
        .nav_actions
        .iter()
        .find_map(|(_, nav)| match nav {
            NavAction::FocusOrOpen { route, .. } => Some(route.clone()),
            _ => None,
        })
        .expect("O on container post must emit FocusOrOpen for origin thread");
    assert_eq!(
        opened,
        ChanRoute::Thread {
            board_code: "tech".to_string(),
            thread_no: 123,
            title: "/tech/ - #123".to_string(),
            site: "8chan.moe".to_string(),
        }
    );
}

#[test]
fn test_local_archive_explorer_filters_by_site_and_board_and_opens_record_site() {
    let sandbox = TestSandbox::new("archive_site_and_board_filters");
    let store_4c = ArchiveStore::with_site(sandbox.path(), SiteId::four_chan());
    let store_moe = ArchiveStore::with_site(sandbox.path(), SiteId::eight_chan_moe());

    let make_thread = |no: u64, time: u64, sub: &str| {
        Thread::new(vec![Post {
            no,
            resto: 0,
            time,
            sub: Some(sub.to_string()),
            com: Some(format!("Body {no}")),
            ..Default::default()
        }])
    };

    store_4c
        .save_thread("g", 1001, &make_thread(1001, 1_700_000_010, "4chan g"))
        .unwrap();
    store_4c
        .save_thread("v", 1002, &make_thread(1002, 1_700_000_020, "4chan v"))
        .unwrap();
    store_moe
        .save_thread("v", 2001, &make_thread(2001, 1_700_000_030, "8chan v"))
        .unwrap();
    store_moe
        .save_thread(
            "tech",
            2002,
            &make_thread(2002, 1_700_000_040, "8chan tech"),
        )
        .unwrap();

    // 1. All Sites, All Boards
    let (all_threads, sites, all_boards) = store_4c
        .list_indexed_threads_filtered(None, None, None, None)
        .unwrap();
    assert_eq!(all_threads.len(), 4);
    assert_eq!(sites, vec!["4chan".to_string(), "8chan.moe".to_string()]);
    assert_eq!(
        all_boards,
        vec!["g".to_string(), "tech".to_string(), "v".to_string()]
    );

    // 2. Site = 8chan.moe, Board = All Boards
    let (moe_threads, _, moe_boards) = store_4c
        .list_indexed_threads_filtered(Some("8chan.moe"), None, None, None)
        .unwrap();
    assert_eq!(moe_threads.len(), 2);
    assert!(moe_threads.iter().all(|r| r.effective_site() == "8chan.moe"));
    assert_eq!(moe_boards, vec!["tech".to_string(), "v".to_string()]);

    // 3. Site = 8chan.moe, Board = v (isolates 8chan.moe:/v/ from 4chan:/v/)
    let (moe_v, _, _) = store_4c
        .list_indexed_threads_filtered(Some("8chan.moe"), Some("v"), None, None)
        .unwrap();
    assert_eq!(moe_v.len(), 1);
    assert_eq!(moe_v[0].thread_no, 2001);

    // 4. Opening an 8chan.moe archived thread via ArchiveSession / ChanCore opens site: "8chan.moe"
    let settings = AppSettings {
        storage_directory: sandbox.path().to_path_buf(),
        ..AppSettings::default()
    };
    let mut core = ChanCore::with_settings(settings);
    let mut tabs = PluginTabStore::<TabSession>::new();
    let mut media = scry_runtime::MediaStore::new();
    let arch_route = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        PluginRouteMeta {
            canonical_uri: Some("8chan.moe:archive".to_string()),
            default_title: "[8chan.moe] Local Archive".to_string(),
            icon: "💾".to_string(),
            display_type: "Archive".to_string(),
        },
        &ChanRoute::Archive {
            board_code: None,
            site: Some("8chan.moe".to_string()),
        },
    )
    .unwrap();
    let mut tree = TabTree::new();
    let aid = tree.add_tab(
        None,
        "[8chan.moe] Local Archive".to_string(),
        ShellTabKind::View(arch_route),
    );
    let (ws, _) = ShellWorkspace::from_single_tree(
        scry_runtime::RuntimeWindowId(1),
        tree,
        WindowGeometry::default(),
    );
    {
        let st = tabs.entry_or_default(aid, false);
        st.set_archive_loaded_with_sites(moe_threads, sites, moe_boards);
        st.focus_item(0); // newest = 8chan.moe:/tech/#2002
    }
    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(aid), &[]);
    let out = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        Message::CommandTriggered(ChanCommand::OpenSelected),
    );
    let opened = out
        .nav_actions
        .iter()
        .find_map(|(_, nav)| match nav {
            NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => {
                Some(route.clone())
            }
            _ => None,
        })
        .expect("Enter on 8chan.moe archive card must open thread");
    assert!(
        matches!(
            opened,
            ChanRoute::Thread {
                ref board_code,
                thread_no: 2002,
                ref site,
                ..
            } if board_code == "tech" && site == "8chan.moe"
        ),
        "Expected 8chan.moe:/tech/#2002, got {opened:?}"
    );
}

#[tokio::test]
async fn test_mixed_site_container_you_loading_quote_reply_media_and_8chan_screenshot_paths() {
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::core::screenshot::{
        ChanScreenshotJob, resolve_screenshot_output_path_for_site,
    };
    use scry_plugin_chan::model::api::post::{LynxChanAttachmentSpec, PostAttachment, QuoteTarget};
    use scry_plugin_chan::model::session::{PostDestination, ScreenshotScope, ThreadViewMode};
    use scry_plugin_chan::model::settings::ScreenshotStorageMode;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let sandbox = TestSandbox::new("mixed_site_container_routing_and_8chan_screenshots");

    // Loopback server serving an 8chan.moe original PNG at `/.media/{sha}.png`
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let moe_hits = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let hits_bg = Arc::clone(&moe_hits);

    let mut png_bytes = Vec::new();
    {
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([40, 180, 220, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .unwrap();
    }
    let png_for_srv = png_bytes.clone();

    let srv_handle = std::thread::spawn(move || {
        while !stop_bg.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some( std::time::Duration::from_millis(250)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    hits_bg.lock().unwrap().push(path);
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        png_for_srv.len()
                    );
                    let _ = stream.write_all(hdr.as_bytes());
                    let _ = stream.write_all(&png_for_srv);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let base_url = format!("http://{addr}");
    let mut custom_moe = ChanSite::eight_chan_moe();
    custom_moe.api_base = base_url.clone();
    custom_moe.image_base = base_url.clone();
    custom_moe.static_base = base_url.clone();
    custom_moe.sys_base = base_url.clone();

    let hard_shots_dir = sandbox.path().join("hard_screenshots");
    let mut settings = AppSettings {
        storage_directory: sandbox.path().to_path_buf(),
        auto_update_threads: false,
        ..AppSettings::default()
    };
    settings.site_registry.upsert_site(custom_moe);

    let op_time = 1_700_000_000_u64;
    let store_4c = ArchiveStore::with_site(sandbox.path(), SiteId::four_chan());
    let store_moe = ArchiveStore::with_site(sandbox.path(), SiteId::eight_chan_moe());

    // Colliding board `v` and thread `500` on BOTH 4chan and 8chan.moe!
    // `#500` is `(You)` ONLY on `4chan:/v/`, while `#505` is `(You)` ONLY on `8chan.moe:/v/#500`.
    store_4c.set_user_post("v", 500, 500, Some("pw4chan"));
    store_moe.set_user_post("v", 500, 505, Some("pw8chan"));

    let sha_505 = scry_runtime::sha256_hex(&png_bytes);
    let att_505 = PostAttachment::from_lynxchan_sha256(LynxChanAttachmentSpec {
        site_id: &SiteId::eight_chan_moe(),
        board: "v",
        thread_no: 500,
        post_time: op_time,
        index: 0,
        sha256: &sha_505,
        filename: "moe_frame",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: png_bytes.len() as u64,
        w: Some(640),
        h: Some(480),
        tn_w: Some(160),
        tn_h: Some(120),
        spoiler: false,
        remote_url: ChanSite::eight_chan_moe().lynxchan_media_path(&sha_505, ".png"),
        remote_thumb_url: ChanSite::eight_chan_moe().lynxchan_thumb_path(&sha_505),
    });

    let mut p4c_500 = Post {
        no: 500,
        resto: 0,
        time: op_time,
        com: Some("4chan /v/ OP".to_string()),
        ..Default::default()
    };
    p4c_500.stamp_context(&SiteId::four_chan(), "v", 500);
    let mut pmoe_500 = Post {
        no: 500,
        resto: 0,
        time: op_time + 1,
        com: Some("8chan.moe /v/ OP".to_string()),
        ..Default::default()
    };
    pmoe_500.stamp_context(&SiteId::eight_chan_moe(), "v", 500);
    let mut pmoe_505 = Post {
        no: 505,
        resto: 500,
        time: op_time + 2,
        com: Some("8chan reply >>>/tech/ and >>>/tech/999".to_string()),
        ..Default::default()
    };
    pmoe_505.attachments = vec![att_505];
    pmoe_505.sync_legacy_fields_from_primary_attachment();
    pmoe_505.stamp_context(&SiteId::eight_chan_moe(), "v", 500);

    store_4c
        .save_thread("v", 500, &Thread::new(vec![p4c_500.clone()]))
        .unwrap();
    store_moe
        .save_thread(
            "v",
            500,
            &Thread::new(vec![pmoe_500.clone(), pmoe_505.clone()]),
        )
        .unwrap();

    // 1. Verify `ScopedChanRepo::load_you_posts_for_tab(TabKind::Container, ...)` queries each child's site!
    let mut core = ChanCore::with_settings(settings.clone());
    core.screenshot_prefs.screenshots_directory = hard_shots_dir.clone();
    core.screenshot_prefs.storage_mode = ScreenshotStorageMode::RelativeToArchive;
    core.screenshot_prefs.save_to_disk = true;
    let children_info = vec![
        scry_plugin_chan::model::tab::ChildThreadInfo {
            tab_id: 21,
            board_code: "v".to_string(),
            thread_no: 500,
            title: "/v/ - #500".to_string(),
            site: "4chan".to_string(),
            is_private: false,
        },
        scry_plugin_chan::model::tab::ChildThreadInfo {
            tab_id: 22,
            board_code: "v".to_string(),
            thread_no: 500,
            title: "[8chan.moe] /v/ - #500".to_string(),
            site: "8chan.moe".to_string(),
            is_private: false,
        },
    ];
    let loaded_you = core
        .repo
        .scoped(false)
        .load_you_posts_for_tab(
            scry_plugin_chan::model::tab::TabKind::Container,
            children_info,
        )
        .await;
    assert_eq!(
        loaded_you
            .get(&(SiteId::four_chan(), "v".to_string()))
            .and_then(|m| m.get(&500))
            .map(String::as_str),
        Some("pw4chan")
    );
    assert!(
        loaded_you
            .get(&(SiteId::four_chan(), "v".to_string()))
            .is_none_or(|m| !m.contains_key(&505)),
        "8chan.moe (You) #505 must never appear under 4chan:/v/"
    );
    assert_eq!(
        loaded_you
            .get(&(SiteId::eight_chan_moe(), "v".to_string()))
            .and_then(|m| m.get(&505))
            .map(String::as_str),
        Some("pw8chan")
    );
    assert!(
        loaded_you
            .get(&(SiteId::eight_chan_moe(), "v".to_string()))
            .is_none_or(|m| !m.contains_key(&500)),
        "4chan (You) #500 must never appear under 8chan.moe:/v/"
    );

    // 2. Build live mixed-site Container workspace (`4chan:/v/#500` + `8chan.moe:/v/#500`)
    let mut tabs = PluginTabStore::<TabSession>::new();
    let mut media = scry_runtime::MediaStore::new();
    let mut tree = TabTree::new();
    let cid = tree.add_container(None, "Mixed /v/ Container".to_string());
    let r_4c = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        PluginRouteMeta {
            canonical_uri: Some("https://boards.4chan.org/v/thread/500".to_string()),
            default_title: "/v/ - #500".to_string(),
            icon: "💬".to_string(),
            display_type: "Thread".to_string(),
        },
        &ChanRoute::Thread {
            board_code: "v".to_string(),
            thread_no: 500,
            title: "4chan /v/".to_string(),
            site: "4chan".to_string(),
        },
    )
    .unwrap();
    let r_moe = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        PluginRouteMeta {
            canonical_uri: Some("https://8chan.moe/v/res/500.html".to_string()),
            default_title: "[8chan.moe] /v/ - #500".to_string(),
            icon: "💬".to_string(),
            display_type: "Thread".to_string(),
        },
        &ChanRoute::Thread {
            board_code: "v".to_string(),
            thread_no: 500,
            title: "8chan /v/".to_string(),
            site: "8chan.moe".to_string(),
        },
    )
    .unwrap();
    let t_4c = tree.add_tab(Some(cid), "/v/ - #500".to_string(), ShellTabKind::View(r_4c));
    let t_moe = tree.add_tab(
        Some(cid),
        "[8chan.moe] /v/ - #500".to_string(),
        ShellTabKind::View(r_moe),
    );
    tree.select_tab(cid);
    let (ws, _) = ShellWorkspace::from_single_tree(
        scry_runtime::RuntimeWindowId(1),
        tree,
        WindowGeometry::default(),
    );

    {
        let st = tabs.entry_or_default(cid, false);
        st.merge_site_board_you_posts(loaded_you);
        st.set_merged_container_thread_ids(vec![t_4c, t_moe]);
        st.set_merged_posts(vec![
            scry_plugin_chan::model::session::MergedPostItem {
                site_id: SiteId::four_chan(),
                board_code: "v".to_string(),
                thread_no: 500,
                post: p4c_500.clone(),
            },
            scry_plugin_chan::model::session::MergedPostItem {
                site_id: SiteId::eight_chan_moe(),
                board_code: "v".to_string(),
                thread_no: 500,
                post: pmoe_500.clone(),
            },
            scry_plugin_chan::model::session::MergedPostItem {
                site_id: SiteId::eight_chan_moe(),
                board_code: "v".to_string(),
                thread_no: 500,
                post: pmoe_505.clone(),
            },
        ]);
        assert!(st.is_post_you("v", &p4c_500));
        assert!(!st.is_post_you("v", &pmoe_500));
        assert!(st.is_post_you("v", &pmoe_505));
        st.focus_item(2); // focus `8chan.moe:/v/#505`!
    }

    // 2a. Quoting focused `8chan.moe:/v/#505` inside mixed `/v/#500` Container selects `8chan.moe` Reply destination!
    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cid), &[]);
    let _ = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        Message::CommandTriggered(ChanCommand::QuoteSelectedPost),
    );
    {
        let draft = tabs.get(cid).unwrap().draft();
        assert_eq!(
            draft.destination_site.as_ref(),
            Some(&SiteId::eight_chan_moe()),
            "Quoting 8chan.moe:/v/#505 in mixed Container must select 8chan.moe destination_site, not 4chan"
        );
        assert_eq!(
            draft.destination,
            Some(PostDestination::Reply {
                board_code: "v".to_string(),
                thread_no: 500,
            })
        );
    }

    // 2b. Clicking `>>>/tech/` cross-board link inside `8chan.moe:/v/#505` opens `8chan.moe:/tech/` (NOT `4chan:/tech/`)!
    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cid), &[]);
    let cross_board_out = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![505],
            target: QuoteTarget::CrossBoard("tech".to_string()),
        }),
    );
    let opened_board = cross_board_out
        .nav_actions
        .iter()
        .find_map(|(_, nav)| match nav {
            NavAction::OpenNew { route, .. } | NavAction::FocusOrOpen { route, .. } => {
                Some(route.clone())
            }
            _ => None,
        })
        .expect("Cross-board link click must emit NavAction");
    assert_eq!(
        opened_board,
        ChanRoute::Board {
            board_code: "tech".to_string(),
            page: 1,
            site: "8chan.moe".to_string(),
        }
    );

    // 2c. Right-clicking `>>>/tech/999` inside `8chan.moe:/v/#505` opens `8chan.moe:/tech/#999`!
    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cid), &[]);
    let cross_thread_out = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        Message::PostStream(PostStreamMessage::QuoteRightClickedAt {
            path: vec![505],
            target: QuoteTarget::CrossThread {
                board_code: "tech".to_string(),
                thread_no: 999,
                post_no: Some(999),
            },
        }),
    );
    let opened_thread = cross_thread_out
        .nav_actions
        .iter()
        .find_map(|(_, nav)| match nav {
            NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => {
                Some(route.clone())
            }
            _ => None,
        })
        .expect("Cross-thread right-click must emit NavAction");
    assert!(
        matches!(
            opened_thread,
            ChanRoute::Thread {
                ref board_code,
                thread_no: 999,
                ref site,
                ..
            } if board_code == "tech" && site == "8chan.moe"
        ),
        "Expected 8chan.moe:/tech/#999, got {opened_thread:?}"
    );

    // 2d. Expanding media (`ToggleInlineExpand`) on `8chan.moe:/v/#505` inside Container downloads from `8chan.moe` into `{storage}/8chan.moe/v/.../`!
    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cid), &[]);
    let media_out = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        Message::CommandTriggered(ChanCommand::ToggleInlineExpand),
    );
    for dl_msg in media_out.tasks.collect_all().await {
        let topo2 = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cid), &[]);
        let _ = PluginCore::update(
            &mut core,
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: topo2,
                media: &mut media,
            },
            dl_msg,
        );
    }
    assert!(
        moe_hits
            .lock()
            .unwrap()
            .iter()
            .any(|p| p == &format!("/.media/{sha_505}.png")),
        "Inline expand in mixed Container must fetch from 8chan.moe origin"
    );
    let expected_moe_orig = store_moe
        .thread_dir("v", op_time + 1, 500)
        .join(format!("{sha_505}.png"));
    assert!(
        expected_moe_orig.exists(),
        "Downloaded 8chan.moe Container media must save under 8chan.moe/v/.../: {}",
        expected_moe_orig.display()
    );

    // 3. Verify `RelativeToData` screenshot output paths are site-qualified (`8chan.moe` vs `4chan`) across GUI & CLI!
    let moe_plan = scry_plugin_chan::model::session::ScreenshotPlan {
        post_nos: vec![123],
        single_thread: Some(("tech".to_string(), 123)),
        filename: "tech_123_all.png".to_string(),
        view_mode: ThreadViewMode::All,
    };
    let moe_shot_path = resolve_screenshot_output_path_for_site(
        &settings,
        &SiteId::eight_chan_moe(),
        &moe_plan,
        op_time,
        ScreenshotStorageMode::RelativeToArchive,
        &hard_shots_dir,
    );
    assert_eq!(
        moe_shot_path,
        store_moe
            .thread_screenshots_dir("tech", op_time, 123)
            .join("tech_123_all.png")
    );
    assert!(
        moe_shot_path
            .to_string_lossy()
            .contains("8chan.moe/tech/2023-11/123/screenshots/tech_123_all.png"),
        "Got {}",
        moe_shot_path.display()
    );

    // Also verify `ChanScreenshotJob::from_tab_session` on `t_moe` (`8chan.moe:/v/#500`) resolves under `8chan.moe/v/.../screenshots/`!
    {
        let st_moe = tabs.entry_or_default(t_moe, false);
        st_moe.set_thread_data(Some(Thread::new(vec![pmoe_500, pmoe_505])));
    }
    let topo_moe = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(t_moe), &[]);
    let gui_job = ChanScreenshotJob::from_tab_session(
        &mut core,
        &mut tabs,
        topo_moe,
        t_moe,
        ScreenshotScope::EntireThread,
    )
    .expect("8chan.moe thread screenshot job");
    let gui_dest = gui_job.save_dest.expect("RelativeToData save_dest");
    assert!(
        gui_dest
            .to_string_lossy()
            .contains("8chan.moe/v/2023-11/500/screenshots/"),
        "GUI RelativeToData screenshot on 8chan.moe tab must save under 8chan.moe/: got {}",
        gui_dest.display()
    );

    stop.store(true, Ordering::Release);
    let _ = std::net::TcpStream::connect(addr);
    let _ = srv_handle.join();
}
