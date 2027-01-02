use scry_core::NavAction;
use scry_plugin_chan::ChanCore;
use scry_plugin_chan::model::api::endpoint::{
    BoardCode, BoardSpec, BoardTarget, ChanDialect, ChanSite, OverboardKind, SiteId,
    SiteParsedTarget, SiteRegistry, ThreadKey,
};
use scry_plugin_chan::model::api::default_external_archive_providers;
use scry_plugin_chan::model::settings::AppSettings;
use scry_runtime::PluginCore;

#[test]
fn test_value_type_spine_and_multi_site_url_and_shorthand_routing() {
    // 1. BoardCode validation: 1..=32 ASCII [a-z0-9_]
    assert_eq!(BoardCode::parse("g").map(|b| b.as_str().to_string()), Some("g".to_string()));
    assert_eq!(
        BoardCode::parse("/Christianity_General_01/").map(|b| b.as_str().to_string()),
        Some("christianity_general_01".to_string())
    );
    let max_32 = "a".repeat(32);
    assert!(BoardCode::parse(&max_32).is_some());
    assert!(BoardCode::parse(&"a".repeat(33)).is_none(), "> 32 chars must fail");
    assert!(BoardCode::parse("").is_none());
    assert_eq!(
        BoardCode::parse("anime-manga").map(|b| b.as_str().to_string()),
        Some("anime-manga".to_string()),
        "internal ASCII hyphens must be accepted per [a-z0-9_-]"
    );
    assert!(BoardCode::parse("-leading").is_none(), "leading hyphen must be rejected");
    assert!(BoardCode::parse("trailing-").is_none(), "trailing hyphen must be rejected");
    assert!(BoardCode::parse("g+v").is_none(), "composite + is BoardSpec::Multi, not BoardCode");

    // 2. BoardSpec validation: Single, Multi (2..=10 unique boards), Overboard(All | Sfw)
    let multi = BoardSpec::parse_for_dialect("G+v+sci+g", ChanDialect::FourChan).expect("multi");
    assert_eq!(
        multi,
        BoardSpec::Multi(vec![
            BoardCode::parse("g").unwrap(),
            BoardCode::parse("v").unwrap(),
            BoardCode::parse("sci").unwrap(),
        ])
    );
    assert_eq!(multi.as_route_code(), "g+v+sci");

    let ten = (1..=10).map(|i| format!("b{i}")).collect::<Vec<_>>().join("+");
    assert!(BoardSpec::parse_for_dialect(&ten, ChanDialect::FourChan).is_some());
    let eleven = (1..=11).map(|i| format!("b{i}")).collect::<Vec<_>>().join("+");
    assert!(
        BoardSpec::parse_for_dialect(&eleven, ChanDialect::FourChan).is_none(),
        "> 10 boards must be rejected"
    );

    assert_eq!(
        BoardSpec::parse_for_dialect("overboard", ChanDialect::LynxChan),
        Some(BoardSpec::Overboard(OverboardKind::All))
    );
    assert_eq!(
        BoardSpec::parse_for_dialect("sfw", ChanDialect::LynxChan),
        Some(BoardSpec::Overboard(OverboardKind::Sfw))
    );

    // 3. SiteRegistry URL & shorthand resolution across 4chan, 8chan.moe, custom sites, and default_site
    let mut reg = SiteRegistry::default();
    let custom_id = SiteId::parse("lain-lynx").unwrap();
    reg.add_custom_site(ChanSite {
        id: custom_id.clone(),
        name: "Lain Lynx".to_string(),
        dialect: ChanDialect::LynxChan,
        api_base: "https://chan.lain.example".to_string(),
        image_base: "https://chan.lain.example".to_string(),
        static_base: "https://chan.lain.example".to_string(),
        sys_base: "https://chan.lain.example".to_string(),
    })
    .unwrap();
    let archives = default_external_archive_providers();

    // 8chan.moe full URLs (.html, .json, /res/, /last/, catalog.html, index.html, {N}.html, overboard, sfw)
    assert_eq!(
        reg.parse_target_url_with_post("https://8chan.moe/v/res/123.html#125", &archives),
        Some((
            SiteParsedTarget::Thread(ThreadKey {
                site: SiteId::eight_chan_moe(),
                board: BoardCode::parse("v").unwrap(),
                thread_no: 123,
            }),
            Some(125),
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("https://8chan.moe/christianity/res/999.json", &archives),
        Some((
            SiteParsedTarget::Thread(ThreadKey {
                site: SiteId::eight_chan_moe(),
                board: BoardCode::parse("christianity").unwrap(),
                thread_no: 999,
            }),
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("https://8chan.moe/v/last/123.html#q128", &archives),
        Some((
            SiteParsedTarget::Thread(ThreadKey {
                site: SiteId::eight_chan_moe(),
                board: BoardCode::parse("v").unwrap(),
                thread_no: 123,
            }),
            Some(128),
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("https://8chan.moe/v/catalog.html", &archives),
        Some((
            SiteParsedTarget::Catalog(BoardTarget {
                site: SiteId::eight_chan_moe(),
                spec: BoardSpec::Single(BoardCode::parse("v").unwrap()),
            }),
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("https://8chan.moe/v/index.html", &archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Single(BoardCode::parse("v").unwrap()),
                },
                page: 1,
            },
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("https://8chan.moe/v/2.html", &archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Single(BoardCode::parse("v").unwrap()),
                },
                page: 2,
            },
            None,
        ))
    );

    // <site>:/... shorthands (including 8chan:/ alias, 8chan.moe:/, 4chan:/, custom site)
    assert_eq!(
        reg.parse_target_url_with_post("8chan:/v/", &archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Single(BoardCode::parse("v").unwrap()),
                },
                page: 1,
            },
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("8chan.moe:/v+tech/catalog", &archives),
        Some((
            SiteParsedTarget::Catalog(BoardTarget {
                site: SiteId::eight_chan_moe(),
                spec: BoardSpec::Multi(vec![
                    BoardCode::parse("v").unwrap(),
                    BoardCode::parse("tech").unwrap(),
                ]),
            }),
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("4chan:/g+v/", &archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::four_chan(),
                    spec: BoardSpec::Multi(vec![
                        BoardCode::parse("g").unwrap(),
                        BoardCode::parse("v").unwrap(),
                    ]),
                },
                page: 1,
            },
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("8chan.moe:/overboard/", &archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Overboard(OverboardKind::All),
                },
                page: 1,
            },
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("8chan.moe:/sfw/2", &archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Overboard(OverboardKind::Sfw),
                },
                page: 2,
            },
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("lain-lynx:/cyberpunk/res/42.html", &archives),
        Some((
            SiteParsedTarget::Thread(ThreadKey {
                site: custom_id.clone(),
                board: BoardCode::parse("cyberpunk").unwrap(),
                thread_no: 42,
            }),
            None,
        ))
    );

    // Bare shorthands resolve against default_site
    assert_eq!(
        reg.parse_target_url_with_post("/g+v/catalog", &archives),
        Some((
            SiteParsedTarget::Catalog(BoardTarget {
                site: SiteId::four_chan(),
                spec: BoardSpec::Multi(vec![
                    BoardCode::parse("g").unwrap(),
                    BoardCode::parse("v").unwrap(),
                ]),
            }),
            None,
        ))
    );
    assert!(reg.set_default_site(&SiteId::eight_chan_moe()));
    assert_eq!(
        reg.parse_target_url_with_post("/v+tech/catalog", &archives),
        Some((
            SiteParsedTarget::Catalog(BoardTarget {
                site: SiteId::eight_chan_moe(),
                spec: BoardSpec::Multi(vec![
                    BoardCode::parse("v").unwrap(),
                    BoardCode::parse("tech").unwrap(),
                ]),
            }),
            None,
        ))
    );
    assert_eq!(
        reg.parse_target_url_with_post("/overboard/", &archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Overboard(OverboardKind::All),
                },
                page: 1,
            },
            None,
        ))
    );

    // Foreign schemes/domains rejected
    assert_eq!(reg.parse_target_url_with_post("https://example.com/v/", &archives), None);
    assert_eq!(reg.parse_target_url_with_post("note:todo", &archives), None);
    assert_eq!(reg.parse_target_url_with_post("notes://welcome", &archives), None);
    assert_eq!(reg.parse_target_url_with_post("scry://settings", &archives), None);

    // 4. ChanCore PluginCore::parse_url, canonical_uri(), routes_match, and [<site>] non-default tab titles
    let mut core = ChanCore::with_settings(AppSettings::default()); // default_site = 4chan
    let (nav_4chan, _) = core.parse_url("/v/catalog", None, false).expect("4chan /v/catalog");
    let (title_4chan, route_4chan) = match nav_4chan {
        NavAction::OpenNew { title, route } => (title, route),
        other => panic!("unexpected nav: {other:?}"),
    };
    assert_eq!(title_4chan, "/v/ - Catalog");

    let (nav_moe, _) = core
        .parse_url("8chan:/v/catalog", None, false)
        .expect("8chan /v/catalog");
    let (title_moe, route_moe) = match nav_moe {
        NavAction::OpenNew { title, route } => (title, route),
        other => panic!("unexpected nav: {other:?}"),
    };
    assert_eq!(
        title_moe, "[8chan.moe] /v/ - Catalog",
        "non-default site tab must carry [<site>] prefix"
    );
    assert!(
        !core.routes_match(&route_4chan, &route_moe),
        "4chan /v/catalog and 8chan.moe /v/catalog must NEVER collide in routes_match"
    );

    let meta_4chan = core.route_meta(&route_4chan);
    let meta_moe = core.route_meta(&route_moe);
    assert_eq!(
        meta_4chan.canonical_uri.as_deref(),
        Some("https://boards.4chan.org/v/catalog")
    );
    assert_eq!(
        meta_moe.canonical_uri.as_deref(),
        Some("https://8chan.moe/v/catalog.html")
    );

    // Changing default_site to 8chan.moe MUST still roundtrip both canonical_uris to their original sites!
    core.settings.site_registry.set_default_site(&SiteId::eight_chan_moe());
    let (re_4chan, _) = core
        .parse_url(meta_4chan.canonical_uri.as_deref().unwrap(), None, false)
        .expect("re-parse 4chan canonical uri");
    let (re_title_4chan, re_route_4chan) = match re_4chan {
        NavAction::OpenNew { title, route } => (title, route),
        other => panic!("unexpected nav: {other:?}"),
    };
    assert!(core.routes_match(&route_4chan, &re_route_4chan));
    assert_eq!(
        re_title_4chan, "[4chan] /v/ - Catalog",
        "4chan becomes prefixed when 8chan.moe is default_site"
    );
}

#[test]
fn test_multi_site_archive_store_sqlite_partitioning_multi_attachments_and_media_ref() {
    use scry_core::TestSandbox;
    use scry_plugin_chan::model::api::post::{MediaRef, Post, PostAttachment, Thread};
    use scry_plugin_chan::model::archive_store::{
        ArchiveStore, VALID_1X1_JPEG, VALID_1X1_PNG, VALID_1X1_WEBP,
    };
    use scry_plugin_chan::model::db::ArchiveDatabase;
    use scry_plugin_chan::model::repository::ChanRepository;

    let sandbox = TestSandbox::new("multi_site_archive_and_media_ref");
    let storage_dir = sandbox.join("archives");

    let store_4chan = ArchiveStore::with_site(&storage_dir, SiteId::four_chan());
    let store_moe = ArchiveStore::with_site(&storage_dir, SiteId::eight_chan_moe());

    // 1. Identical (/v/, #100) on 4chan vs 8chan.moe MUST partition on disk and in SQLite!
    let t_4chan = Thread::new(vec![Post {
        no: 100,
        resto: 0,
        time: 1_710_000_000,
        name: "Anonymous".to_string(),
        sub: Some("4chan /v/ #100".to_string()),
        com: Some("4chan thread".to_string()),
        tim: Some(1_710_000_000_111),
        ext: Some(".jpg".to_string()),
        filename: Some("vidya4".to_string()),
        fsize: Some(1024),
        w: Some(100),
        h: Some(100),
        ..Default::default()
    }]);

    let sha_a = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    let sha_b = "4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8a";
    let sha_c = "ef2d127de37b942baad06145e54b0c619a1f22327b2ebbcfbec78f5564afe39d";

    let moe_id = SiteId::eight_chan_moe();
    let att_png = PostAttachment::from_lynxchan_sha256(
        scry_plugin_chan::model::api::LynxChanAttachmentSpec {
            site_id: &moe_id,
            board: "v",
            thread_no: 100,
            post_time: 1_710_000_000,
            index: 0,
            sha256: sha_a,
            filename: "panel1",
            ext: ".png",
            mime: Some("image/png".to_string()),
            fsize: 2048,
            w: Some(800),
            h: Some(600),
            tn_w: Some(200),
            tn_h: Some(150),
            spoiler: false,
            remote_url: format!("/.media/{sha_a}.png"),
            remote_thumb_url: format!("/.media/t_{sha_a}"),
        },
    );
    let att_bmp = PostAttachment::from_lynxchan_sha256(
        scry_plugin_chan::model::api::LynxChanAttachmentSpec {
            site_id: &moe_id,
            board: "v",
            thread_no: 100,
            post_time: 1_710_000_000,
            index: 1,
            sha256: sha_b,
            filename: "retro",
            ext: ".bmp",
            mime: Some("image/bmp".to_string()),
            fsize: 4096,
            w: Some(320),
            h: Some(240),
            tn_w: Some(160),
            tn_h: Some(120),
            spoiler: false,
            remote_url: format!("/.media/{sha_b}.bmp"),
            remote_thumb_url: format!("/.media/t_{sha_b}"),
        },
    );
    let att_ogg = PostAttachment::from_lynxchan_sha256(
        scry_plugin_chan::model::api::LynxChanAttachmentSpec {
            site_id: &moe_id,
            board: "v",
            thread_no: 100,
            post_time: 1_710_000_000,
            index: 2,
            sha256: sha_c,
            filename: "bgm",
            ext: ".ogg",
            mime: Some("audio/ogg".to_string()),
            fsize: 8192,
            w: None,
            h: None,
            tn_w: Some(128),
            tn_h: Some(128),
            spoiler: false,
            remote_url: format!("/.media/{sha_c}.ogg"),
            remote_thumb_url: "/.static/audioThumb.png".to_string(),
        },
    );

    let mut op_moe = Post {
        no: 100,
        resto: 0,
        time: 1_710_000_000,
        name: "Anonymous".to_string(),
        sub: Some("8chan.moe /v/ #100 Multi-File".to_string()),
        com: Some("Three attachments!".to_string()),
        attachments: vec![att_png.clone(), att_bmp.clone(), att_ogg.clone()],
        ..Default::default()
    };
    op_moe.sync_legacy_fields_from_primary_attachment();
    let t_moe = Thread::new(vec![op_moe.clone()]);

    let saved_4chan = store_4chan.save_thread("v", 100, &t_4chan).expect("save 4chan");
    let saved_moe = store_moe.save_thread("v", 100, &t_moe).expect("save moe");
    let ym = ArchiveStore::year_month_from_timestamp(1_710_000_000);
    assert_eq!(
        saved_4chan,
        storage_dir.join("4chan").join("v").join(&ym).join("100").join("thread.json")
    );
    assert_eq!(
        saved_moe,
        storage_dir.join("8chan.moe").join("v").join(&ym).join("100").join("thread.json")
    );

    // Verify user_posts, post_index, and http_validators partition by site!
    store_4chan.record_user_post("v", 100, 100, "pw4");
    store_moe.record_user_post("v", 100, 100, "pw8");
    assert_eq!(
        store_4chan.get_user_posts_for_thread("v", 100).get(&100).map(String::as_str),
        Some("pw4")
    );
    assert_eq!(
        store_moe.get_user_posts_for_thread("v", 100).get(&100).map(String::as_str),
        Some("pw8")
    );

    store_moe.save_http_validator("https://8chan.moe/v/res/100.json", "Wed, 21 Oct 2015 07:28:00 GMT");
    assert_eq!(
        store_moe
            .load_http_validator("https://8chan.moe/v/res/100.json")
            .as_deref(),
        Some("Wed, 21 Oct 2015 07:28:00 GMT")
    );
    assert_eq!(
        store_4chan.load_http_validator("https://8chan.moe/v/res/100.json"),
        None,
        "http_validators must be partitioned by site"
    );

    // 2. Magic-byte validation for BMP, OGG, and extensionless t_{sha256} sniffed thumbnails + FullMediaArchive across ALL attachments
    let valid_bmp = b"BM\x36\x00\x00\x00\x00\x00\x00\x00\x36\x00\x00\x00\x28\x00";
    let valid_ogg = b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00";
    assert!(ArchiveStore::check_magic_bytes_slice(valid_bmp));
    assert!(ArchiveStore::check_magic_bytes_slice(valid_ogg));
    assert!(!ArchiveStore::check_magic_bytes_slice(b"fake_img"));

    let moe_tdir = store_moe.resolve_thread_dir("v", 1_710_000_000, 100);
    let sniffed_thumb_a = store_moe
        .write_sniffed_thumbnail(&moe_tdir.join("thumbnails"), &format!("t_{sha_a}"), VALID_1X1_WEBP)
        .expect("write sniffed webp thumb");
    assert!(sniffed_thumb_a.ends_with(format!("thumbnails/t_{sha_a}.webp")));
    let _ = store_moe
        .write_sniffed_thumbnail(&moe_tdir.join("thumbnails"), &format!("t_{sha_b}"), VALID_1X1_JPEG)
        .expect("write sniffed jpeg thumb");

    // Write ONLY attachment 0 original: FullMediaArchive MUST still be false because attachments[1..=2] are missing!
    store_moe
        .write_media_file(&moe_tdir.join(format!("{sha_a}.png")), VALID_1X1_PNG)
        .expect("write att 0");
    store_moe.sync_thread_in_db("v", 100);
    {
        let db = ArchiveDatabase::open_or_create(&storage_dir).expect("db");
        let rec_partial = db
            .get_thread_for_site("8chan.moe", "v", 100)
            .expect("query")
            .expect("rec");
        assert!(rec_partial.has_original_media);
        assert!(
            !rec_partial.is_fully_archived,
            "is_fully_archived must require ALL PostAttachments on multi-file posts"
        );
    }

    // Write attachments 1 (.bmp) and 2 (.ogg): NOW is_fully_archived MUST become true!
    store_moe
        .write_media_file(&moe_tdir.join(format!("{sha_b}.bmp")), valid_bmp)
        .expect("write att 1 bmp");
    store_moe
        .write_media_file(&moe_tdir.join(format!("{sha_c}.ogg")), valid_ogg)
        .expect("write att 2 ogg");
    store_moe.sync_thread_in_db("v", 100);
    {
        let mut db = ArchiveDatabase::open_or_create(&storage_dir).expect("db");
        let rec_full = db
            .get_thread_for_site("8chan.moe", "v", 100)
            .expect("query")
            .expect("rec");
        assert!(rec_full.is_fully_archived);

        // Clean rebuild rescan discovers BOTH 4chan and 8chan.moe threads without collision!
        let report = db.rescan_archive(&storage_dir, true).expect("rescan");
        assert_eq!(report.threads_found, 2);
        assert!(db.get_thread_for_site("4chan", "v", 100).unwrap().is_some());
        assert!(db.get_thread_for_site("8chan.moe", "v", 100).unwrap().is_some());
    }

    // 3. Self-describing MediaRef + repo.peek_media(is_private, &media_ref) across sites
    let mut settings = AppSettings {
        storage_directory: storage_dir.clone(),
        ..Default::default()
    };
    settings.site_registry.set_default_site(&SiteId::eight_chan_moe());
    let repo = ChanRepository::from_settings(
        &settings,
        scry_runtime::SharedCookieStore::default(),
        true,
    );
    repo.maintenance()
        .for_site(&SiteId::eight_chan_moe())
        .warm_thread_media("v", 100, &t_moe);

    assert_eq!(
        repo.peek_media(false, &att_png.thumb),
        Some(scry_core::MediaKey::Disk(sniffed_thumb_a))
    );
    assert_eq!(
        repo.peek_media(false, &att_bmp.original),
        Some(scry_core::MediaKey::Disk(moe_tdir.join(format!("{sha_b}.bmp"))))
    );
    let flag_ref = MediaRef::flag(Some(SiteId::eight_chan_moe()), "/.static/flags/us.png");
    assert_eq!(repo.peek_media(false, &flag_ref), None);
}

#[tokio::test]
async fn test_lynxchan_read_adapter_powblock_200_exact_ims_304_archives_js_and_private_isolation() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use scry_core::TestSandbox;
    use scry_plugin_chan::model::api::external_archive::{
        ExternalArchiveKind, ExternalArchiveProvider,
    };
    use scry_plugin_chan::model::api::post::{MediaRef, QuoteTarget, ResolvedQuote};
    use scry_plugin_chan::model::api::{RateLimitConfig, RequestPriority};
    use scry_plugin_chan::model::archive_store::{VALID_1X1_PNG, VALID_1X1_WEBP};
    use scry_plugin_chan::model::cookie_store::ChanCookieStore;
    use scry_plugin_chan::model::repository::ChanRepository;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[derive(Default)]
    struct MoeServerState {
        require_powblock: bool,
        requests: Vec<(String, Option<String>, Option<String>)>, // (path_query, ims, cookie)
        not_modified_hits: usize,
    }

    let sha1 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    let sha2 = "4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8a";
    let exact_server_lm = "Wed, 21 Oct 2015 07:28:00 GMT";

    let moe_state = Arc::new(Mutex::new(MoeServerState {
        require_powblock: true,
        ..Default::default()
    }));
    let foolfuuka_hits = Arc::new(AtomicBool::new(false));

    // Spawn loopback FoolFuuka archive server (must receive ZERO requests for 8chan.moe!)
    let ff_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ff_addr = ff_listener.local_addr().unwrap();
    let ff_hits_clone = Arc::clone(&foolfuuka_hits);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = ff_listener.accept().await {
            ff_hits_clone.store(true, Ordering::SeqCst);
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .await;
        }
    });

    // Spawn loopback 8chan.moe (LynxChan 2.10) server
    let moe_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let moe_addr = moe_listener.local_addr().unwrap();
    let moe_state_clone = Arc::clone(&moe_state);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = moe_listener.accept().await {
            let mut buf = Vec::with_capacity(2048);
            let mut chunk = [0u8; 512];
            loop {
                match stream.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let head = String::from_utf8_lossy(&buf);
            let mut lines = head.lines();
            let req_line = lines.next().unwrap_or("");
            let path = req_line.split_whitespace().nth(1).unwrap_or("/").to_string();
            let mut ims: Option<String> = None;
            let mut cookie: Option<String> = None;
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("if-modified-since") {
                        ims = Some(v.trim().to_string());
                    } else if k.trim().eq_ignore_ascii_case("cookie") {
                        cookie = Some(v.trim().to_string());
                    }
                }
            }

            let need_pow = {
                let mut g = moe_state_clone.lock().unwrap();
                g.requests.push((path.clone(), ims.clone(), cookie.clone()));
                g.require_powblock
                    && !cookie
                        .as_deref()
                        .unwrap_or("")
                        .contains("powblock=cleared_ok")
            };

            if need_pow {
                let html = "<!DOCTYPE html><html><head><title>POWBlock Check…</title></head><body><iframe src=\"/.NULL/POW\"></iframe></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nX-PoWBlock-Status: required\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                continue;
            }

            // Strict LynxChan `===` exact-string If-Modified-Since check!
            if ims.as_deref() == Some(exact_server_lm) {
                moe_state_clone.lock().unwrap().not_modified_hits += 1;
                let _ = stream
                    .write_all(b"HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n")
                    .await;
                continue;
            }

            let send_json = |body: &str| {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nLast-Modified: {exact_server_lm}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            };
            let send_bytes = |ct: &str, bytes: &[u8]| {
                let mut r = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                )
                .into_bytes();
                r.extend_from_slice(bytes);
                r
            };

            let raw_bytes = match path.as_str() {
                "/v/res/500.json" => {
                    let body = format!(
                        r#"{{
                            "boardName": "Video Games",
                            "threadId": 500,
                            "subject": "LynxChan &amp; Aleph General",
                            "name": "Anon#trip",
                            "signedRole": "Board volunteer",
                            "flag": "/.static/flags/jp.png",
                            "flagName": "Japan",
                            "flagCode": "-jp",
                            "creation": "2024-03-09T16:00:00.123Z",
                            "pinned": true,
                            "locked": false,
                            "autoSage": true,
                            "cyclic": true,
                            "archived": false,
                            "message": ">>>/tech/780 E = mc^2 https://en.wikipedia.org/wiki/Murphy's_law",
                            "markdown": "<a class=\"quoteLink\" href=\"/tech/res/777.html#780\">&gt;&gt;&gt;/tech/780</a>\nFormula: <span class=\"katex\"><span class=\"katex-mathml\"><math><semantics><mrow><mi>E</mi><mo>=</mo><mi>m</mi><msup><mi>c</mi><mn>2</mn></msup></mrow><annotation encoding=\"application/x-tex\">E = mc^2</annotation></semantics></math></span><span class=\"katex-html\" aria-hidden=\"true\"><span>E=mc2</span></span></span>\nLink: <a target=\"_blank\" href=\"https://en.wikipedia.org/wiki/Murphy&#8216;s_law\">https://en.wikipedia.org/wiki/Murphy&#8216;s_law</a>",
                            "files": [
                                {{
                                    "originalName": "cover.webp",
                                    "path": "/.media/{sha1}.webp",
                                    "thumb": "/.media/t_{sha1}",
                                    "mime": "image/webp",
                                    "size": 12345,
                                    "width": 1000,
                                    "height": 500
                                }},
                                {{
                                    "originalName": "secret.png",
                                    "path": "/.media/{sha2}.png",
                                    "thumb": "/spoiler.png",
                                    "mime": "image/png",
                                    "size": 5432,
                                    "width": 400,
                                    "height": 400
                                }}
                            ],
                            "posts": [
                                {{
                                    "postId": 505,
                                    "name": "Dev##secure",
                                    "id": "a1b2c3",
                                    "creation": "2024-03-09T16:01:00.000Z",
                                    "message": ">>500 Nice OP!",
                                    "markdown": "<a class=\"quoteLink\" href=\"/v/res/500.html#500\">&gt;&gt;500</a>\n<span class=\"greenText\">&gt;greentext</span>",
                                    "files": []
                                }}
                            ]
                        }}"#
                    );
                    send_json(&body).into_bytes()
                }
                "/v/1.json" => {
                    let body = format!(
                        r#"{{
                            "pageCount": 3,
                            "boardName": "Video Games",
                            "threads": [
                                {{
                                    "threadId": 500,
                                    "subject": "LynxChan &amp; Aleph General",
                                    "name": "Anon#trip",
                                    "creation": "2024-03-09T16:00:00.123Z",
                                    "omittedPosts": 4,
                                    "omittedFiles": 1,
                                    "message": "Index OP",
                                    "markdown": "Index OP",
                                    "files": [
                                        {{
                                            "originalName": "cover.webp",
                                            "path": "/.media/{sha1}.webp",
                                            "thumb": "/.media/t_{sha1}",
                                            "mime": "image/webp",
                                            "size": 12345,
                                            "width": 1000,
                                            "height": 500
                                        }}
                                    ],
                                    "posts": []
                                }}
                            ]
                        }}"#
                    );
                    send_json(&body).into_bytes()
                }
                "/v/catalog.json" => {
                    let body = format!(
                        r#"[
                            {{
                                "threadId": 500,
                                "page": 1,
                                "postCount": 12,
                                "fileCount": 4,
                                "subject": "LynxChan Catalog Thread",
                                "message": "Catalog teaser",
                                "markdown": "Catalog teaser",
                                "thumb": "/.media/t_{sha1}",
                                "mime": "image/webp",
                                "locked": false,
                                "pinned": true,
                                "cyclic": true,
                                "autoSage": false,
                                "lastBump": "2024-03-09T16:05:00.000Z"
                            }}
                        ]"#
                    );
                    send_json(&body).into_bytes()
                }
                "/webring.json" => {
                    let body = r#"{
                        "name": "8chan",
                        "boards": [
                            { "uri": "v", "title": "Video Games", "subtitle": "Vidya", "sfw": true },
                            { "uri": "christianity_general_01", "title": "Christianity", "subtitle": "Faith", "sfw": true }
                        ]
                    }"#;
                    send_json(body).into_bytes()
                }
                "/archives.js?json=1&boards=v" => {
                    let body = r#"{
                        "status": "ok",
                        "data": {
                            "pages": 1,
                            "threads": [
                                {
                                    "boardUri": "v",
                                    "threadId": 9998,
                                    "subject": "Archived LynxChan Thread",
                                    "message": "Recovered summary from archives.js",
                                    "creation": "2024-03-09T16:00:00.000Z"
                                }
                            ]
                        }
                    }"#;
                    send_json(body).into_bytes()
                }
                p if p == format!("/.media/t_{sha1}") => send_bytes("image/webp", VALID_1X1_WEBP),
                "/spoiler.png" => send_bytes("image/png", VALID_1X1_PNG),
                "/.static/flags/jp.png" => send_bytes("image/png", VALID_1X1_PNG),
                _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_vec(),
            };
            let _ = stream.write_all(&raw_bytes).await;
        }
    });

    let sandbox = TestSandbox::new("lynxchan_read_pow_ims_archives");
    let storage_dir = sandbox.join("storage");
    let moe_base = format!("http://{moe_addr}");
    let moe_host_key = scry_core::normalize_cookie_domain(&moe_base);

    let mut settings = AppSettings {
        storage_directory: storage_dir.clone(),
        ..Default::default()
    };
    let custom_moe = ChanSite {
        id: SiteId::eight_chan_moe(),
        name: "8chan.moe".to_string(),
        dialect: ChanDialect::LynxChan,
        api_base: moe_base.clone(),
        image_base: moe_base.clone(),
        static_base: moe_base.clone(),
        sys_base: moe_base.clone(),
    };
    settings.site_registry.upsert_site(custom_moe);
    settings.site_registry.set_default_site(&SiteId::eight_chan_moe());

    let ff_provider = ExternalArchiveProvider {
        id: "loopback_ff".to_string(),
        name: "Loopback FoolFuuka".to_string(),
        domain: format!("127.0.0.1:{}", ff_addr.port()),
        base_url: format!("http://{ff_addr}"),
        kind: ExternalArchiveKind::FoolFuuka,
        enabled: true,
        boards: vec!["v".to_string()],
        files: vec!["v".to_string()],
        min_interval_ms_override: Some(1),
    };
    settings.external_archives = vec![ff_provider.clone()];

    let cookies = ChanCookieStore::in_memory();
    cookies.sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
    cookies
        .shared()
        .set_use_account_cookies_in_private_tabs(false);

    let repo = ChanRepository::from_settings(&settings, cookies.shared().clone(), false);
    repo.set_external_archives(vec![ff_provider]);
    repo.apply_rate_limits(RateLimitConfig {
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 1,
        chan_media_max_concurrent: 8,
        archive_api_min_interval_ms: 1,
        archive_media_max_concurrent: 4,
        archive_interval_overrides_ms: std::collections::HashMap::new(),
    });

    // 1. Unauthenticated HTTP 200 + `X-PoWBlock-Status: required` MUST surface anti-bot clearance banner!
    let pow_err = repo
        .scoped_for_site(&SiteId::eight_chan_moe(), false)
        .fetch_thread_prepared("v", 500, None, RequestPriority::Interactive)
        .await
        .expect_err("POWBlock HTTP 200 HTML must not parse as JSON or silently fallback");
    assert!(
        pow_err.error.is_cloudflare_challenge(),
        "Expected anti-bot clearance challenge, got: {:?}",
        pow_err.error
    );

    // 2. Import powblock clearance (`Access`) + login (`Account`) cookies; test PrivateTab zero-disk isolation
    cookies.import_for_domain(
        "Cookie: powblock=cleared_ok; login=staff_secret",
        Some(&moe_host_key),
    );
    let priv_prep = repo
        .scoped_for_site(&SiteId::eight_chan_moe(), true)
        .fetch_thread_prepared("v", 500, None, RequestPriority::Interactive)
        .await
        .expect("PrivateTab with powblock clearance cookie must load LynxChan thread");
    assert_eq!(priv_prep.thread.posts.len(), 2);
    {
        let g = moe_state.lock().unwrap();
        let last_cookie = g.requests.last().and_then(|(_, _, c)| c.clone()).unwrap_or_default();
        assert!(last_cookie.contains("powblock=cleared_ok"));
        assert!(
            !last_cookie.contains("login=staff_secret"),
            "Account cookie `login` must be withheld in PrivateTab!"
        );
    }
    for _ in 0..50 {
        let op = &priv_prep.thread.posts[0];
        if repo.peek_media(true, &op.attachments[0].thumb).is_some()
            && repo.peek_media(true, &op.flag_ref().unwrap()).is_some()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(
        repo.peek_media(true, &priv_prep.thread.posts[0].attachments[0].thumb)
            .is_some_and(|k| k.is_ephemeral()),
        "Extensionless /.media/t_{{sha256}} WebP thumb must sniff & cache in PrivateTab RAM"
    );
    assert!(
        !storage_dir.exists(),
        "PrivateTab on 8chan.moe must write ZERO files/folders/DBs to storage_dir"
    );

    // 3. Public scope: normalize OP-at-root thread, Name#trip / ##securetrip, signedRole, flags, quotes, KaTeX, URL '
    let pub_scope = repo.scoped_for_site(&SiteId::eight_chan_moe(), false);
    let pub_prep = pub_scope
        .fetch_thread_prepared("v", 500, None, RequestPriority::Interactive)
        .await
        .expect("public LynxChan thread fetch");
    let op = &pub_prep.thread.posts[0];
    let rep = &pub_prep.thread.posts[1];
    assert_eq!(op.no, 500);
    assert_eq!(op.resto, 0);
    assert_eq!(op.time, 1_710_000_000);
    assert_eq!(op.name, "Anon");
    assert_eq!(op.trip.as_deref(), Some("!trip"));
    assert_eq!(op.capcode.as_deref(), Some("Board volunteer"));
    assert_eq!(op.sticky, Some(1));
    assert_eq!(op.bumplimit, Some(1));
    assert_eq!(op.flag_url_override.as_deref(), Some("/.static/flags/jp.png"));
    assert_eq!(op.country_name.as_deref(), Some("Japan"));
    assert_eq!(op.attachments.len(), 2);
    assert_eq!(op.attachments[0].ext, ".webp");
    assert_eq!(op.attachments[0].tn_w, Some(220));
    assert_eq!(op.attachments[0].tn_h, Some(110));
    assert!(op.attachments[1].spoiler);

    assert_eq!(rep.no, 505);
    assert_eq!(rep.resto, 500);
    assert_eq!(rep.name, "Dev");
    assert_eq!(rep.trip.as_deref(), Some("!!secure"));

    // Zero-probe quote resolution from `/tech/res/777.html#780`
    let resolved_q = op.resolve_quote_target(
        "v",
        500,
        |n| n == 500 || n == 505,
        &QuoteTarget::CrossThread {
            board_code: "tech".to_string(),
            thread_no: 780,
            post_no: None,
        },
    );
    assert_eq!(
        resolved_q,
        ResolvedQuote::CrossThread {
            board_code: "tech".to_string(),
            thread_no: Some(777),
            post_key: 780,
        }
    );

    // KaTeX duplicate MathML/aria-hidden stripped + `&#8216;` URL apostrophe restored to ASCII `'`
    let cleaned_com = op.clean_comment();
    assert_eq!(
        cleaned_com.matches("mc").count(),
        1,
        "KaTeX formula must render once (no duplicate aria-hidden / MathML triple render): {cleaned_com}"
    );
    assert!(
        cleaned_com.contains("https://en.wikipedia.org/wiki/Murphy's_law"),
        "URL `&#8216;` must un-mangle to ASCII `'`: {cleaned_com}"
    );

    // Wait for background sniffed WebP thumbnail & PNG flag on disk
    for _ in 0..50 {
        let _ = repo.take_media_updated();
        pub_scope
            .prepare_thread_result_blocking("v", 500, Ok(pub_prep.thread.clone()))
            .ok();
        if repo.peek_media(false, &op.attachments[0].thumb).is_some()
            && repo
                .peek_media(
                    false,
                    &MediaRef::flag(Some(SiteId::eight_chan_moe()), "/.static/flags/jp.png"),
                )
                .is_some()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let disk_thumb = repo
        .peek_media(false, &op.attachments[0].thumb)
        .expect("public sniffed webp thumb");
    assert!(
        disk_thumb
            .as_disk_path()
            .unwrap()
            .to_string_lossy()
            .ends_with(&format!("8chan.moe/v/2024-03/500/thumbnails/t_{sha1}.webp"))
    );

    // 4. Exact-string `If-Modified-Since` -> `304 Not Modified` on subsequent thread, board, and catalog polls!
    let _ = pub_scope.fetch_board_prepared("v", 1).await.expect("board p1");
    let cat_1 = pub_scope.fetch_catalog_prepared("v").await.expect("catalog");
    assert_eq!(cat_1.threads.len(), 1);
    assert_eq!(cat_1.threads[0].no, 500);

    let hits_before = moe_state.lock().unwrap().not_modified_hits;
    let repoll_t = pub_scope
        .fetch_thread_prepared("v", 500, None, RequestPriority::Interactive)
        .await
        .expect("304 thread repoll");
    assert_eq!(repoll_t.thread.posts.len(), 2);
    let _ = pub_scope.fetch_board_prepared("v", 1).await.expect("304 board repoll");
    let _ = pub_scope.fetch_catalog_prepared("v").await.expect("304 catalog repoll");
    let hits_after = moe_state.lock().unwrap().not_modified_hits;
    assert!(
        hits_after >= hits_before + 3,
        "Expected >= 3 exact-string If-Modified-Since 304 hits, got before={hits_before} after={hits_after}"
    );

    // 5. Boards directory (`/webring.json`) & 404 consulting `/archives.js?json=1` with ZERO FoolFuuka leakage!
    let boards = repo
        .for_site(&SiteId::eight_chan_moe())
        .fetch_boards()
        .await
        .expect("fetch /webring.json boards");
    assert!(boards.find_board("christianity_general_01").is_some());

    // Thread #9998 404s on `/v/res/9998.json` -> consults `/archives.js?json=1&boards=v`!
    let arch_9998 = pub_scope
        .fetch_thread_prepared("v", 9998, None, RequestPriority::Interactive)
        .await
        .expect("thread 9998 recovered via /archives.js?json=1");
    assert_eq!(arch_9998.thread.posts[0].no, 9998);
    assert_eq!(arch_9998.thread.posts[0].archived, Some(1));

    // Thread #9999 404s on both `/v/res/9999.json` and `/archives.js` -> clean NotFound, ZERO FoolFuuka hits!
    let miss_9999 = pub_scope
        .fetch_thread_prepared("v", 9999, None, RequestPriority::Interactive)
        .await
        .expect_err("9999 must 404");
    assert!(miss_9999.error.is_not_found());
    assert!(
        !foolfuuka_hits.load(Ordering::SeqCst),
        "8chan.moe 404s must NEVER leak requests to 4chan FoolFuuka ExternalArchives!"
    );
    assert!(
        moe_state
            .lock()
            .unwrap()
            .requests
            .iter()
            .any(|(p, _, _)| p.starts_with("/archives.js?json=1&boards=v")),
        "8chan.moe 404 must consult /archives.js?json=1"
    );
}

#[tokio::test]
async fn test_multiboard_4chan_and_8chan_moe_progressive_fanout_sorting_pills_and_open_thread() {
    use scry_core::{PluginTabStore, ShellTabKind, TabTree, WindowGeometry};
    use scry_plugin_chan::core::geometry::origin_board_badge;
    use scry_plugin_chan::core::Message;
    use scry_plugin_chan::model::api::RateLimitConfig;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::cookie_store::ChanCookieStore;
    use scry_plugin_chan::model::repository::ChanRepository;
    use scry_plugin_chan::model::session::{CatalogSort, TabSession};
    use scry_plugin_chan::model::tab::{ChanRoute, TabKind};
    use scry_plugin_chan::CHAN_PLUGIN_ID;
    use scry_runtime::{
        MediaStore, PluginRoute, PluginStateRef, PluginTopology, PluginUpdateContext,
        RuntimeWindowId, ShellWorkspace,
    };
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let sandbox = scry_core::TestSandbox::new("ms04_multiboard_4chan_and_8chan");
    let storage_dir = sandbox.path().join("storage");

    // 1. Origin board pill helper & multiboard detection
    assert!(BoardSpec::is_multiboard_code("g+v"));
    assert!(BoardSpec::is_multiboard_code("/v+tech/"));
    assert!(BoardSpec::is_multiboard_code("overboard"));
    assert!(BoardSpec::is_multiboard_code("sfw"));
    assert!(!BoardSpec::is_multiboard_code("g"));
    assert!(!BoardSpec::is_multiboard_code("christianity_general_01"));
    assert_eq!(origin_board_badge("tech", 1.0).label.as_ref(), "/tech/");

    // 2. Loopback 4chan server serving /g/catalog.json and /v/catalog.json with last_replies
    let four_hits = Arc::new(Mutex::new(Vec::<(String, Option<String>)>::new()));
    let four_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind 4chan");
    let four_addr = four_listener.local_addr().expect("addr");
    let four_hits_srv = Arc::clone(&four_hits);
    tokio::spawn(async move {
        let g_cat = serde_json::json!([{
            "page": 1,
            "threads": [{
                "no": 1001,
                "resto": 0,
                "time": 1_700_000_500_u64,
                "last_modified": 1_700_001_000_u64,
                "name": "Anonymous",
                "sub": "Gentoo General",
                "com": "Compile everything",
                "replies": 12,
                "images": 9,
                "omitted_posts": 11,
                "omitted_images": 8,
                "last_replies": [{
                    "no": 1009,
                    "resto": 1001,
                    "time": 1_700_000_900_u64,
                    "name": "Anonymous",
                    "com": "emerge -avuDN @world"
                }]
            }]
        }])
        .to_string();

        let v_cat = serde_json::json!([{
            "page": 1,
            "threads": [{
                "no": 2002,
                "resto": 0,
                "time": 1_700_000_100_u64,
                "last_modified": 1_700_002_000_u64,
                "name": "Anonymous",
                "sub": "Retro Vidya",
                "com": "CRT appreciation",
                "replies": 45,
                "images": 3,
                "omitted_posts": 44,
                "omitted_images": 2,
                "last_replies": [{
                    "no": 2050,
                    "resto": 2002,
                    "time": 1_700_001_990_u64,
                    "name": "Anonymous",
                    "com": "Trinitron gang"
                }]
            }]
        }])
        .to_string();

        let lm = "Wed, 21 Oct 2026 07:28:00 GMT";
        loop {
            let Ok((mut stream, _)) = four_listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&four_hits_srv);
            let g_cat_c = g_cat.clone();
            let v_cat_c = v_cat.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let path = first.split_whitespace().nth(1).unwrap_or("/");
                let mut ims = None;
                for line in req.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("if-modified-since")
                    {
                        ims = Some(v.trim().to_string());
                    }
                }
                hits.lock().unwrap().push((path.to_string(), ims.clone()));
                if ims.as_deref() == Some(lm) {
                    let resp = format!(
                        "HTTP/1.1 304 Not Modified\r\nLast-Modified: {lm}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    return;
                }
                let body_opt = match path {
                    "/g/catalog.json" => Some(g_cat_c),
                    "/v/catalog.json" => Some(v_cat_c),
                    _ => None,
                };
                if let Some(body) = body_opt {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nLast-Modified: {lm}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(body.as_bytes()).await;
                } else {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            });
        }
    });

    // 3. Loopback 8chan.moe server serving /v+tech/1.json, /overboard/1.json, /sfw/1.json, /v/catalog.json, /tech/catalog.json
    let moe_hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let moe_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind 8chan");
    let moe_addr = moe_listener.local_addr().expect("addr");
    let moe_hits_srv = Arc::clone(&moe_hits);
    tokio::spawn(async move {
        let multi_idx = serde_json::json!({
            "threads": [
                {
                    "boardUri": "tech",
                    "threadId": 880,
                    "subject": "Linux Kernel",
                    "markdown": "Rust in kernel",
                    "creation": "2024-03-10T00:00:00.000Z",
                    "omittedPosts": 4,
                    "posts": [{
                        "postId": 885,
                        "markdown": "Works cleanly",
                        "creation": "2024-03-10T00:05:00.000Z"
                    }]
                },
                {
                    "boardUri": "v",
                    "threadId": 410,
                    "subject": "Indie RPGs",
                    "markdown": "Turn-based tactics",
                    "creation": "2024-03-09T00:00:00.000Z",
                    "omittedPosts": 1,
                    "posts": []
                }
            ]
        })
        .to_string();

        let overboard_idx = serde_json::json!({
            "threads": [
                {
                    "boardUri": "tg",
                    "threadId": 910,
                    "subject": "Tabletop Overboard",
                    "markdown": "Roll 2d6",
                    "creation": "2024-03-11T00:00:00.000Z",
                    "omittedPosts": 19,
                    "posts": []
                },
                {
                    "boardUri": "tech",
                    "threadId": 880,
                    "subject": "Linux Kernel",
                    "markdown": "Rust in kernel",
                    "creation": "2024-03-10T00:00:00.000Z",
                    "omittedPosts": 4,
                    "posts": []
                }
            ]
        })
        .to_string();

        let sfw_idx = serde_json::json!({
            "threads": [{
                "boardUri": "a",
                "threadId": 305,
                "subject": "Seasonal Anime",
                "markdown": "SFW feed item",
                "creation": "2024-03-12T00:00:00.000Z",
                "omittedPosts": 2,
                "posts": []
            }]
        })
        .to_string();

        // LynxChan catalog.json lacks `creation` — only `lastBump` + `threadId`!
        let v_cat = serde_json::json!([{
            "boardUri": "v",
            "threadId": 410,
            "subject": "Indie RPGs",
            "markdown": "Turn-based tactics",
            "postCount": 30,
            "fileCount": 2,
            "lastBump": "2024-03-15T00:00:00.000Z"
        }])
        .to_string();

        let tech_cat = serde_json::json!([{
            "boardUri": "tech",
            "threadId": 880,
            "subject": "Linux Kernel",
            "markdown": "Rust in kernel",
            "postCount": 8,
            "fileCount": 14,
            "lastBump": "2024-03-14T00:00:00.000Z"
        }])
        .to_string();

        loop {
            let Ok((mut stream, _)) = moe_listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&moe_hits_srv);
            let multi_c = multi_idx.clone();
            let over_c = overboard_idx.clone();
            let sfw_c = sfw_idx.clone();
            let vc = v_cat.clone();
            let tc = tech_cat.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                hits.lock().unwrap().push(path.to_string());
                let body_opt = match path {
                    "/v+tech/1.json" => Some(multi_c),
                    "/overboard/1.json" => Some(over_c),
                    "/sfw/1.json" => Some(sfw_c),
                    "/v/catalog.json" => Some(vc),
                    "/tech/catalog.json" => Some(tc),
                    _ => None, // `/overboard/catalog.json` intentionally 404s to test fallback projection!
                };
                if let Some(body) = body_opt {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(body.as_bytes()).await;
                } else {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            });
        }
    });

    let mut settings = AppSettings {
        storage_directory: storage_dir.clone(),
        archive_override: scry_core::PluginArchiveOverride::custom(scry_core::ArchiveSettings {
            retention_policy: scry_core::RetentionPolicy::ArchiveEverything,
            ..Default::default()
        }),
        ..AppSettings::default()
    };
    let four_base = format!("http://{four_addr}");
    let moe_base = format!("http://{moe_addr}");
    settings
        .site_registry
        .sites
        .retain(|s| s.id != SiteId::four_chan() && s.id != SiteId::eight_chan_moe());
    settings.site_registry.sites.push(ChanSite {
        id: SiteId::four_chan(),
        name: "4chan".to_string(),
        dialect: ChanDialect::FourChan,
        api_base: four_base.clone(),
        image_base: four_base.clone(),
        static_base: four_base.clone(),
        sys_base: four_base,
    });
    settings.site_registry.sites.push(ChanSite {
        id: SiteId::eight_chan_moe(),
        name: "8chan.moe".to_string(),
        dialect: ChanDialect::LynxChan,
        api_base: moe_base.clone(),
        image_base: moe_base.clone(),
        static_base: moe_base.clone(),
        sys_base: moe_base,
    });

    let cookies = ChanCookieStore::in_memory();
    cookies.sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
    let repo = ChanRepository::from_settings(&settings, cookies.shared().clone(), false);
    repo.apply_rate_limits(RateLimitConfig {
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 1,
        chan_media_max_concurrent: 8,
        archive_api_min_interval_ms: 1,
        archive_media_max_concurrent: 4,
        archive_interval_overrides_ms: std::collections::HashMap::new(),
    });

    // A. 4chan progressive MultiBoard catalog fan-out + bump-sort merge + synthesized Board Index
    let mut progress_counts = Vec::new();
    let four_multi_cat = repo
        .scoped_for_site(&SiteId::four_chan(), false)
        .fetch_multiboard_catalog_progressive("g+v", |partial| {
            progress_counts.push(partial.threads.len());
        })
        .await
        .expect("4chan g+v progressive catalog");
    assert_eq!(
        progress_counts,
        vec![1, 2],
        "MultiBoard fan-out must emit progressive partial updates as each constituent board resolves"
    );
    // Bump-sorted: /v/#2002 (last_modified 2000) before /g/#1001 (last_modified 1000)
    assert_eq!(four_multi_cat.threads.len(), 2);
    assert_eq!(four_multi_cat.threads[0].no, 2002);
    assert_eq!(four_multi_cat.threads[0].effective_board("g+v"), "v");
    assert_eq!(four_multi_cat.threads[1].no, 1001);
    assert_eq!(four_multi_cat.threads[1].effective_board("g+v"), "g");

    // Synthesized Board Index for 4chan /g+v/ reuses cached catalog.json + conditional 304s and preserves last_replies
    let (phase_cached, cached_board_res) = repo
        .scoped_for_site(&SiteId::four_chan(), false)
        .load_board_cached_or_remote("g+v", 1, 0)
        .await;
    assert!(phase_cached.is_cached_disk());
    let synth_page = cached_board_res.expect("synthesized 4chan multiboard index").page;
    assert_eq!(synth_page.threads.len(), 2);
    assert_eq!(synth_page.threads[0].op().unwrap().no, 2002);
    assert_eq!(synth_page.threads[0].op().unwrap().effective_board("g+v"), "v");
    assert_eq!(synth_page.threads[0].replies()[0].no, 2050);
    assert_eq!(synth_page.threads[1].op().unwrap().no, 1001);
    assert_eq!(synth_page.threads[1].op().unwrap().effective_board("g+v"), "g");
    assert_eq!(synth_page.threads[1].replies()[0].no, 1009);

    // Remote catchup on /g+v/ hits conditional 304 on both /g/catalog.json and /v/catalog.json (ZERO index_page.json hits!)
    let _ = repo
        .scoped_for_site(&SiteId::four_chan(), false)
        .fetch_board_prepared("g+v", 1)
        .await
        .expect("4chan g+v remote catchup");
    {
        let h = four_hits.lock().unwrap();
        assert!(
            h.iter().all(|(p, _)| p == "/g/catalog.json" || p == "/v/catalog.json"),
            "4chan MultiBoard must share catalog.json pipeline without hitting /g+v/1.json: {h:?}"
        );
        assert!(
            h.iter().filter(|(_, ims)| ims.is_some()).count() >= 2,
            "Second MultiBoard fetch must send If-Modified-Since for constituent boards"
        );
    }

    // B. ChanCore + TabSession end-to-end: `s` CycleCatalogSort & `Enter` OpenSelected on MultiBoard
    let mut core = ChanCore::new();
    core.settings = settings.clone();
    core.rebuild_repo_storage();
    core.rebuild_repo_transport();

    let mut tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let mut media = MediaStore::new();
    let mut ws = ShellWorkspace::new();
    let mut init_tree = TabTree::new();

    // Open 4chan `/g+v/` Board Index tab and verify `Enter` opens `/v/thread/2002` (concrete single board!)
    let board_route = ChanRoute::Board {
        board_code: "g+v".to_string(),
        page: 1,
        site: "4chan".to_string(),
    };
    let board_pr =
        PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&board_route), &board_route)
            .expect("board PluginRoute");
    let board_tab_id = init_tree.add_tab(
        None,
        "/g+v/ - Board".to_string(),
        ShellTabKind::View(board_pr),
    );
    let cat_route = ChanRoute::Catalog {
        board_code: "v+tech".to_string(),
        site: "8chan.moe".to_string(),
    };
    let cat_pr = PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&cat_route), &cat_route)
        .expect("cat PluginRoute");
    let cat_tab_id = init_tree.add_tab(
        None,
        "[8chan.moe] /v+tech/ - Catalog".to_string(),
        ShellTabKind::View(cat_pr),
    );
    let _ = ws.open_window(
        RuntimeWindowId::unique(),
        init_tree,
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        false,
    );

    tabs.entry_or_default(board_tab_id, false)
        .set_board_data(Some(synth_page));
    let board_open_out = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(board_tab_id), &[]),
        },
        Message::CommandTriggered(ChanCommand::OpenSelected),
    );
    assert_eq!(board_open_out.nav_actions.len(), 1);
    match &board_open_out.nav_actions[0].1 {
        NavAction::FocusOrOpen { route, .. } => {
            assert_eq!(
                route,
                &ChanRoute::Thread {
                    board_code: "v".to_string(),
                    thread_no: 2002,
                    title: "/v/ - Retro Vidya".to_string(),
                    site: "4chan".to_string(),
                }
            );
        }
        other => panic!("Expected FocusOrOpen concrete /v/ thread, got {other:?}"),
    }

    let board_kind = TabKind::View(board_route);
    let resolved_board_open = tabs
        .get(board_tab_id)
        .unwrap()
        .resolve_open_thread_target(&board_kind, &[])
        .expect("resolve open thread on 4chan /g+v/ board index");
    assert_eq!(
        resolved_board_open.0, "v",
        "Opening thread #2002 from /g+v/ Board Index must resolve concrete board 'v', not 'g+v'"
    );
    assert_eq!(resolved_board_open.1, 2002);
    let (_, focused_tno, focused_board) = tabs
        .get(board_tab_id)
        .unwrap()
        .focused_post_with_context(&board_kind, &[])
        .expect("focused post context on /g+v/");
    assert_eq!((focused_tno, focused_board.as_str()), (2002, "v"));

    // C. 8chan.moe native MultiBoard Index (`/v+tech/`, `/overboard/`, `/sfw/`) & Catalog fan-out + `s` sort cycling
    let moe_scope = repo.scoped_for_site(&SiteId::eight_chan_moe(), false);
    let moe_multi_board = moe_scope
        .fetch_board_prepared("v+tech", 1)
        .await
        .expect("8chan.moe native /v+tech/1.json");
    assert_eq!(moe_multi_board.page.threads.len(), 2);
    assert_eq!(
        moe_multi_board.page.threads[0]
            .op()
            .unwrap()
            .effective_board("v+tech"),
        "tech"
    );
    assert_eq!(
        moe_multi_board.page.threads[1]
            .op()
            .unwrap()
            .effective_board("v+tech"),
        "v"
    );

    let moe_overboard = moe_scope
        .fetch_board_prepared("overboard", 1)
        .await
        .expect("8chan.moe /overboard/1.json");
    assert_eq!(moe_overboard.page.threads.len(), 2);
    assert_eq!(
        moe_overboard.page.threads[0]
            .op()
            .unwrap()
            .effective_board("overboard"),
        "tg"
    );

    let moe_sfw = moe_scope
        .fetch_board_prepared("sfw", 1)
        .await
        .expect("8chan.moe /sfw/1.json");
    assert_eq!(moe_sfw.page.threads.len(), 1);
    assert_eq!(
        moe_sfw.page.threads[0].op().unwrap().effective_board("sfw"),
        "a"
    );

    // `/overboard/catalog` falls back to projecting `/overboard/1.json` when `/overboard/catalog.json` 404s!
    let moe_overboard_cat = moe_scope
        .fetch_catalog_prepared("overboard")
        .await
        .expect("8chan.moe overboard catalog fallback");
    assert_eq!(moe_overboard_cat.threads.len(), 2);
    assert_eq!(moe_overboard_cat.threads[0].effective_board("overboard"), "tg");

    // `8chan.moe:/v+tech/catalog` fans out `/v/catalog.json` + `/tech/catalog.json`
    let moe_multi_cat = moe_scope
        .fetch_catalog_prepared("v+tech")
        .await
        .expect("8chan.moe v+tech catalog fanout");
    assert_eq!(moe_multi_cat.threads.len(), 2);
    // BumpOrder: /v/#410 (2024-03-15) before /tech/#880 (2024-03-14)
    assert_eq!(moe_multi_cat.threads[0].no, 410);
    assert_eq!(moe_multi_cat.threads[0].effective_board("v+tech"), "v");
    assert_eq!(moe_multi_cat.threads[1].no, 880);
    assert_eq!(moe_multi_cat.threads[1].effective_board("v+tech"), "tech");

    // Mount in ChanCore tab & cycle `s` (`ChanCommand::CycleCatalogSort`) + `Enter` (`ChanCommand::OpenSelected`)
    tabs.entry_or_default(cat_tab_id, false)
        .set_catalog_data(Some(moe_multi_cat.threads));

    // 1st `s`: BumpOrder -> Date (since LynxChan catalog lacks `creation`, `time_is_bump_fallback` sorts by newest threadId #880 -> #410!)
    let _ = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cat_tab_id), &[]),
        },
        Message::CommandTriggered(ChanCommand::CycleCatalogSort),
    );
    assert_eq!(tabs.get(cat_tab_id).unwrap().catalog_sort(), CatalogSort::Date);
    {
        let vis = tabs.get(cat_tab_id).unwrap().visible_catalog_threads("v+tech", &[]);
        assert_eq!(
            vis.iter().map(|t| t.no).collect::<Vec<_>>(),
            vec![880, 410],
            "LynxChan CatalogSort::Date must order by newest monotonic threadId when creation timestamp is absent"
        );
    }

    // 2nd `s`: Date -> Replies (/v/#410 has 30 replies vs /tech/#880 has 8 replies)
    let _ = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cat_tab_id), &[]),
        },
        Message::CommandTriggered(ChanCommand::CycleCatalogSort),
    );
    assert_eq!(tabs.get(cat_tab_id).unwrap().catalog_sort(), CatalogSort::Replies);
    {
        let vis = tabs.get(cat_tab_id).unwrap().visible_catalog_threads("v+tech", &[]);
        assert_eq!(vis.iter().map(|t| t.no).collect::<Vec<_>>(), vec![410, 880]);
    }

    // 3rd `s`: Replies -> Images (/tech/#880 has 14 images vs /v/#410 has 2 images)
    let _ = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cat_tab_id), &[]),
        },
        Message::CommandTriggered(ChanCommand::CycleCatalogSort),
    );
    assert_eq!(tabs.get(cat_tab_id).unwrap().catalog_sort(), CatalogSort::Images);
    {
        let vis = tabs.get(cat_tab_id).unwrap().visible_catalog_threads("v+tech", &[]);
        assert_eq!(vis.iter().map(|t| t.no).collect::<Vec<_>>(), vec![880, 410]);
    }

    // Pressing `Enter` (`ChanCommand::OpenSelected`) on focused #880 in `[8chan.moe] /v+tech/ - Catalog`
    // MUST emit `ChanRoute::Thread { board_code: "tech", thread_no: 880, site: "8chan.moe", .. }`!
    let open_out = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(cat_tab_id), &[]),
        },
        Message::CommandTriggered(ChanCommand::OpenSelected),
    );
    assert_eq!(open_out.nav_actions.len(), 1);
    match &open_out.nav_actions[0].1 {
        NavAction::FocusOrOpen { route, title, focus } => {
            assert!(*focus);
            assert_eq!(title, "[8chan.moe] /tech/ - Linux Kernel");
            assert_eq!(
                route,
                &ChanRoute::Thread {
                    board_code: "tech".to_string(),
                    thread_no: 880,
                    title: "/tech/ - Linux Kernel".to_string(),
                    site: "8chan.moe".to_string(),
                }
            );
        }
        other => panic!("Expected FocusOrOpen concrete single-board thread, got {other:?}"),
    }
}

#[test]
fn test_post_filters_multi_attachment_matching_and_sites_scoping() {
    use scry_plugin_chan::model::api::catalog::CatalogThread;
    use scry_plugin_chan::model::api::post::{MediaRef, Post, PostAttachment};
    use scry_plugin_chan::model::filter::{FilterField, parse_filter_line};
    use scry_plugin_chan::model::session::{TabSession, ThreadViewMode, is_post_visible};

    let make_att = |idx: usize, fname: &str, ext: &str, fsize: u64, w: u32, h: u32, sha: Option<&str>, md5: Option<&str>| {
        PostAttachment {
            index: idx,
            file_id: format!("fid_{idx}"),
            filename: fname.to_string(),
            ext: ext.to_string(),
            mime: None,
            fsize,
            w: Some(w),
            h: Some(h),
            tn_w: Some(200),
            tn_h: Some(150),
            md5: md5.map(str::to_string),
            sha256: sha.map(str::to_string),
            spoiler: false,
            remote_url: None,
            remote_thumb_url: None,
            is_archive_url: false,
            thumb: MediaRef::Empty,
            original: MediaRef::Empty,
        }
    };

    let mut moe_post = Post {
        no: 501,
        resto: 500,
        com: Some("Multi-attachment LynxChan reply".to_string()),
        site_id: Some(SiteId::eight_chan_moe()),
        origin_board: Some("tech".to_string()),
        attachments: vec![
            make_att(0, "benign_cover", ".png", 12_000, 640, 480, Some("aaaa1111"), None),
            make_att(
                1,
                "spam_banner_payload",
                ".webp",
                9_876_543,
                3840,
                2160,
                Some("deadbeefcafe9999"),
                Some("base64md5second=="),
            ),
        ],
        ..Default::default()
    };
    moe_post.sync_legacy_fields_from_primary_attachment();

    let mut four_post = moe_post.clone();
    four_post.site_id = Some(SiteId::four_chan());

    // 1. Multi-attachment matching on 2nd attachment (`attachments[1]`): filename, dimensions, filesize, sha256 & md5, plus General!
    let r_fname = parse_filter_line("/spam_banner_payload/i;", FilterField::Filename).unwrap();
    assert!(r_fname.matches(&moe_post, "tech"), "Must match 2nd attachment filename");

    let r_general = parse_filter_line("/spam_banner_payload/i;", FilterField::General).unwrap();
    assert!(r_general.matches(&moe_post, "tech"), "General filter must match 2nd attachment filename");

    let r_dim = parse_filter_line("/^3840x2160$/;", FilterField::Dimensions).unwrap();
    assert!(r_dim.matches(&moe_post, "tech"), "Must match 2nd attachment WxH dimensions");

    let r_fsize = parse_filter_line("/^9876543$/;", FilterField::Filesize).unwrap();
    assert!(r_fsize.matches(&moe_post, "tech"), "Must match 2nd attachment filesize");

    let r_sha = parse_filter_line("deadbeefcafe9999;", FilterField::MD5).unwrap();
    assert!(r_sha.matches(&moe_post, "tech"), "MD5/hash filter must match 2nd attachment sha256");

    let r_sha_type = parse_filter_line("/^deadbeefcafe9999$/; type:sha256;", FilterField::Comment).unwrap();
    assert!(r_sha_type.matches(&moe_post, "tech"), "type:sha256 alias must match attachment sha256");

    let r_md5 = parse_filter_line("base64md5second==;", FilterField::MD5).unwrap();
    assert!(r_md5.matches(&moe_post, "tech"), "Must match 2nd attachment md5");

    // 2. `sites:` scoping (`sites:8chan.moe;`, `sites:4chan;`, `sites:4chan,8chan.moe;`) + MultiBoard `origin_board`
    let moe_only_rule = parse_filter_line(
        "/Multi-attachment/i; sites:8chan.moe; boards:tech;",
        FilterField::Comment,
    )
    .unwrap();
    assert!(
        moe_only_rule.matches(&moe_post, "v+tech"),
        "Rule with sites:8chan.moe; boards:tech; must match 8chan.moe post via origin_board even on /v+tech/ MultiBoard!"
    );
    assert!(
        !moe_only_rule.matches(&four_post, "tech"),
        "Rule with sites:8chan.moe; must NOT match 4chan post!"
    );
    assert!(
        !is_post_visible(
            &moe_post,
            "overboard",
            ThreadViewMode::All,
            "",
            std::slice::from_ref(&moe_only_rule),
        ),
        "Hidden on 8chan.moe overboard"
    );
    assert!(
        is_post_visible(
            &four_post,
            "tech",
            ThreadViewMode::All,
            "",
            std::slice::from_ref(&moe_only_rule),
        ),
        "Remains visible on 4chan"
    );

    let four_only_rule = parse_filter_line("/Multi-attachment/i; sites:4chan;", FilterField::Comment).unwrap();
    assert!(four_only_rule.matches(&four_post, "tech"));
    assert!(!four_only_rule.matches(&moe_post, "tech"));

    let multi_site_rule =
        parse_filter_line("/Multi-attachment/i; sites:4chan,8chan;", FilterField::Comment).unwrap();
    assert!(multi_site_rule.matches(&four_post, "tech"));
    assert!(multi_site_rule.matches(&moe_post, "tech"));

    // 3. CatalogThread visibility respects `site_id` + `origin_board` on MultiBoard Catalog
    let mut session = TabSession::default();
    session.set_catalog_data(Some(vec![
        CatalogThread {
            no: 880,
            sub: Some("Filtered Tech Thread".to_string()),
            com: Some("Multi-attachment".to_string()),
            site_id: Some(SiteId::eight_chan_moe()),
            origin_board: Some("tech".to_string()),
            ..Default::default()
        },
        CatalogThread {
            no: 410,
            sub: Some("Visible Vidya Thread".to_string()),
            com: Some("Multi-attachment".to_string()),
            site_id: Some(SiteId::eight_chan_moe()),
            origin_board: Some("v".to_string()),
            ..Default::default()
        },
    ]));
    let vis = session.visible_catalog_threads("v+tech", &[moe_only_rule]);
    assert_eq!(
        vis.iter().map(|t| t.no).collect::<Vec<_>>(),
        vec![410],
        "CatalogThread on MultiBoard must filter using thread.site_id and thread.origin_board"
    );
}

#[test]
fn test_eight_chan_moe_never_falls_back_to_bundled_fixtures_and_surfaces_board_catalog_auth_recovery() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

    let sandbox = scry_core::TestSandbox::new("eight_chan_no_fixture_fallback");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback 8chan");
    let addr = listener.local_addr().expect("local_addr");
    let base_url = format!("http://{addr}");
    // Mode 0: HTML Terms of Service / disclaimer gate (`HTTP 200 text/html` without POWBlock title)
    // Mode 1: POWBlock (`HTTP 200` + `x-powblock-status: required`)
    // Mode 2: Live LynxChan JSON
    let server_mode = Arc::new(AtomicU8::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let mode_bg = Arc::clone(&server_mode);
    let stop_bg = Arc::clone(&stop);
    let server_thread = std::thread::spawn(move || {
        while let Ok((mut sock, _)) = listener.accept() {
            if stop_bg.load(Ordering::SeqCst) {
                break;
            }
            let _ = sock.set_read_timeout(Some(std::time::Duration::from_millis(500)));
            let mut buf = [0_u8; 4096];
            let n = sock.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            match mode_bg.load(Ordering::SeqCst) {
                0 => {
                    let html = "<!DOCTYPE html><html><head><title>Terms of Service</title></head><body>/.static/pages/disclaimer.html</body></html>";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    let _ = sock.write_all(resp.as_bytes());
                }
                1 => {
                    let html = "<!DOCTYPE html><html><head><title>POWBlock Check…</title></head><body>check</body></html>";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nx-powblock-status: required\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    let _ = sock.write_all(resp.as_bytes());
                }
                _ => {
                    let body = if path.ends_with("/catalog.json") {
                        r#"[{"threadId":7001,"boardUri":"t","subject":"Real 8chan Tech Thread","message":"Real catalog body","pinned":null,"locked":null,"cyclic":null,"autoSage":null,"postCount":4,"fileCount":1,"lastBump":"2026-11-29T06:00:00.000Z","files":null}]"#
                    } else if path.contains("/res/") {
                        r#"{"boardUri":"t","threadId":7001,"subject":"Real 8chan Tech Thread","message":"Real thread OP","markdown":"Real thread OP","creation":"2026-11-29T06:00:00.000Z","pinned":null,"locked":null,"cyclic":null,"autoSage":null,"files":null,"posts":[]}"#
                    } else {
                        r#"{"pageCount":1,"boardName":"Technology","threads":[{"boardUri":"t","threadId":7001,"subject":"Real 8chan Tech Thread","message":"Real index OP","markdown":"Real index OP","creation":"2026-11-29T06:00:00.000Z","pinned":null,"locked":null,"cyclic":null,"autoSage":null,"files":null,"posts":[]}]}"#
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes());
                }
            }
        }
    });

    let mut moe_site = ChanSite::eight_chan_moe();
    moe_site.api_base = base_url.clone();
    moe_site.image_base = base_url.clone();
    moe_site.static_base = base_url.clone();
    moe_site.sys_base = base_url.clone();

    let mut settings = AppSettings {
        storage_directory: sandbox.join("storage"),
        ..Default::default()
    };
    settings.site_registry.upsert_site(moe_site.clone());

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio rt");

    let repo = scry_plugin_chan::model::repository::ChanRepository::from_settings(
        &settings,
        scry_runtime::SharedCookieStore::in_memory(),
        false,
    );
    let scoped = repo.scoped_for_site(&SiteId::eight_chan_moe(), false);

    // 0. Bare `https://8chan.moe` / `8chan.moe` routes to 8chan.moe `/overboard/` (Page 1)
    assert_eq!(
        settings
            .site_registry
            .parse_target_url_with_post("https://8chan.moe", &settings.external_archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Overboard(OverboardKind::All),
                },
                page: 1,
            },
            None,
        ))
    );
    assert_eq!(
        settings
            .site_registry
            .parse_target_url_with_post("8chan.moe/", &settings.external_archives),
        Some((
            SiteParsedTarget::Board {
                target: BoardTarget {
                    site: SiteId::eight_chan_moe(),
                    spec: BoardSpec::Overboard(OverboardKind::All),
                },
                page: 1,
            },
            None,
        ))
    );

    // 1. HTML gate (`disclaimer.html`) or non-JSON response on 8chan.moe must NEVER return
    //    FIXTURE_INDEX_PAGE (#100000000 "Official Rust Desktop Client Development") or FIXTURE_THREAD!
    let (_, board_res_0) = rt.block_on(scoped.load_board_cached_or_remote("t", 1, 0));
    let board_err_0 = board_res_0.expect_err(
        "Non-fixture 8chan.moe board load on HTML disclaimer gate must NOT return bundled placeholder index!",
    );
    assert!(
        board_err_0.contains(&format!("{base_url}/t/")),
        "Challenge browser open URL must rewrite /t/1.json -> /t/, got: {board_err_0}"
    );
    let (_, thread_res_0) = rt.block_on(scoped.load_thread_cached_or_remote("t", 7001));
    let thread_err_0 = thread_res_0.expect_err(
        "Non-fixture 8chan.moe thread load on HTML disclaimer gate must NOT return bundled placeholder thread!",
    );
    assert!(
        thread_err_0
            .error
            .to_string()
            .contains(&format!("{base_url}/t/res/7001.html")),
        "Thread challenge browser open URL must rewrite /t/res/7001.json -> /t/res/7001.html, got: {:?}",
        thread_err_0.error
    );

    // 2. POWBlock (`HTTP 200` + `x-powblock-status: required`) on Board & Catalog routes in `ShellCore`
    //    must populate `cf_challenge` on `TabSession` so `AuthRecoveryBanner` is shown!
    server_mode.store(1, Ordering::SeqCst);
    let router = scry_runtime::RuntimeRouter::new().with_plugin(ChanCore::default());
    let (sbx, mut shell) =
        scry_runtime::ShellCore::sandboxed("eight_chan_powblock_board_banner", router);
    rt.block_on(shell.settle());
    {
        let chan_mut = shell
            .router_mut()
            .plugin_mut::<ChanCore>("chan")
            .expect("chan plugin mut");
        let prev = chan_mut.settings.clone();
        chan_mut.settings.storage_directory = sbx.join("storage");
        chan_mut.screenshot_prefs.screenshots_directory = sbx.join("screenshots");
        chan_mut.settings.site_registry.upsert_site(moe_site.clone());
        chan_mut.reconcile_settings_change(&prev, None, None);
    }

    let _ = shell.dispatch(scry_runtime::ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://8chan.moe/t/".to_string()),
    });
    rt.block_on(shell.settle());

    let win_id = shell.workspace().focused_id().expect("window");
    let board_tab = shell
        .workspace()
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("board tab");
    {
        let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
        let board_session = shell
            .router()
            .plugin_tabs::<ChanCore>("chan")
            .and_then(|t| t.get(board_tab))
            .unwrap_or(&chan_ref.default_state);
        let cf = board_session
            .auth_recovery()
            .expect("POWBlock on 8chan.moe BoardView must set AuthRecoveryState on TabSession!");
        assert_eq!(cf.kind, scry_core::AuthRecoveryKind::SiteChallenge);
        assert_eq!(cf.browser_url, format!("{base_url}/t/"));
        assert!(board_session.board_data().is_none());
    }

    let _ = shell.dispatch(scry_runtime::ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://8chan.moe/t/catalog.html".to_string()),
    });
    rt.block_on(shell.settle());
    let cat_tab = shell
        .workspace()
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("catalog tab");
    {
        let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
        let cat_session = shell
            .router()
            .plugin_tabs::<ChanCore>("chan")
            .and_then(|t| t.get(cat_tab))
            .unwrap_or(&chan_ref.default_state);
        let cf = cat_session
            .auth_recovery()
            .expect("POWBlock on 8chan.moe CatalogView must set AuthRecoveryState on TabSession!");
        assert_eq!(cf.kind, scry_core::AuthRecoveryKind::SiteChallenge);
        assert_eq!(cf.browser_url, format!("{base_url}/t/catalog.html"));
        assert!(cat_session.catalog_data().is_none());
    }

    // 3. Self-healing poisoned bundled fixture files on disk + null-boolean live LynxChan JSON
    let moe_store = scry_plugin_chan::model::archive_store::ArchiveStore::with_site(
        sbx.join("storage"),
        SiteId::eight_chan_moe(),
    );
    moe_store.save_cached_file(
        "t",
        "index_page_1.json",
        include_str!("fixtures/index_page.json"),
    );
    moe_store.save_thread_json("t", 7001, include_str!("fixtures/thread.json"));

    server_mode.store(2, Ordering::SeqCst);
    let _ = shell.dispatch(scry_runtime::ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: board_tab,
    });
    let _ = shell.dispatch(scry_runtime::ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            "chan",
            scry_plugin_chan::core::Message::PostStream(
                scry_plugin_chan::core::PostStreamMessage::CfRetry {
                    cross_child_key: None,
                },
            ),
        ),
    ));
    rt.block_on(shell.settle());
    {
        let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
        let board_session = shell
            .router()
            .plugin_tabs::<ChanCore>("chan")
            .and_then(|t| t.get(board_tab))
            .unwrap_or(&chan_ref.default_state);
        assert!(
            board_session.auth_recovery().is_none(),
            "Successful refresh must clear AuthRecoveryState on BoardView"
        );
        let page = board_session.board_data().expect("live 8chan index loaded");
        let op = page.threads[0].op().expect("op");
        assert_eq!(op.no, 7001);
        assert_eq!(op.sub.as_deref(), Some("Real 8chan Tech Thread"));
    }

    let _ = shell.dispatch(scry_runtime::ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("https://8chan.moe/t/res/7001.html".to_string()),
    });
    rt.block_on(shell.settle());
    let thread_tab = shell
        .workspace()
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("thread tab");
    {
        let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
        let thread_session = shell
            .router()
            .plugin_tabs::<ChanCore>("chan")
            .and_then(|t| t.get(thread_tab))
            .unwrap_or(&chan_ref.default_state);
        let td = thread_session
            .thread_data()
            .expect("live 8chan thread loaded over poisoned fixture");
        let op = td.op().expect("thread op");
        assert_eq!(op.no, 7001);
        assert_eq!(op.sub.as_deref(), Some("Real 8chan Tech Thread"));
    }

    stop.store(true, Ordering::SeqCst);
    let _ = std::net::TcpStream::connect(addr);
    let _ = server_thread.join();
}

#[test]
fn test_multiboard_catalog_first_visit_with_only_one_constituent_cached_refreshes_both_boards() {
    use scry_plugin_chan::core::ChanCore;
    use scry_runtime::{RuntimeRouter, ShellAction, ShellCore};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    listener.set_nonblocking(true).expect("nonblocking");
    let base_url = format!("http://{addr}");

    let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let hits_srv = Arc::clone(&hits);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);

    let out_cat = serde_json::json!([{
        "page": 1,
        "threads": [{
            "no": 1001,
            "now": "12/16/26(Wed)10:00:00",
            "name": "Anonymous",
            "sub": "Outdoors Thread",
            "com": "From /out/",
            "time": 1_700_001_000,
            "last_modified": 1_700_001_500,
            "replies": 5,
            "images": 1
        }]
    }])
    .to_string();
    let xs_cat = serde_json::json!([{
        "page": 1,
        "threads": [{
            "no": 2002,
            "now": "12/16/26(Wed)11:00:00",
            "name": "Anonymous",
            "sub": "Traditional Games Thread",
            "com": "From /xs/",
            "time": 1_700_002_000,
            "last_modified": 1_700_002_500,
            "replies": 12,
            "images": 3
        }]
    }])
    .to_string();

    let server_thread = std::thread::spawn(move || {
        while !stop_srv.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("")
                        .to_string();
                    hits_srv.lock().unwrap().push(path.clone());
                    let (status, body) = match path.as_str() {
                        "/out/catalog.json" => ("200 OK", out_cat.as_str()),
                        "/xs/catalog.json" => ("200 OK", xs_cat.as_str()),
                        _ => ("404 Not Found", "{}"),
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("rt");

    let mut four_chan_site = ChanSite::four_chan();
    four_chan_site.api_base = base_url.clone();
    four_chan_site.image_base = base_url.clone();
    four_chan_site.static_base = base_url.clone();
    four_chan_site.sys_base = base_url.clone();

    let router = RuntimeRouter::new().with_plugin(ChanCore::default());
    let (sbx, mut shell) = ShellCore::sandboxed("multiboard_partial_cache_first_visit", router);
    rt.block_on(shell.settle());
    {
        let chan_mut = shell
            .router_mut()
            .plugin_mut::<ChanCore>("chan")
            .expect("chan plugin mut");
        let prev = chan_mut.settings.clone();
        chan_mut.settings.storage_directory = sbx.join("storage");
        chan_mut.screenshot_prefs.screenshots_directory = sbx.join("screenshots");
        chan_mut
            .settings
            .site_registry
            .upsert_site(four_chan_site.clone());
        chan_mut.reconcile_settings_change(&prev, None, None);

        // Pre-cache ONLY `/out/catalog.json` on disk; `/xs/` has never been visited/cached!
        rt.block_on(
            chan_mut
                .repo
                .scoped_for_site(&SiteId::four_chan(), false)
                .fetch_catalog_prepared("out"),
        )
        .expect("seed /out/ catalog cache");
    }
    hits.lock().unwrap().clear();

    let win_id = shell.workspace().focused_id().expect("focused window");

    // First visit to `/out+xs/catalog`
    let _ = shell.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("/out+xs/catalog".to_string()),
    });
    rt.block_on(shell.settle());

    let active_tab = shell
        .workspace()
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("active tab");
    let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
    let sess = shell
        .router()
        .plugin_tabs::<ChanCore>("chan")
        .and_then(|t| t.get(active_tab))
        .unwrap_or(&chan_ref.default_state);
    let cat = sess.catalog_data().expect("catalog data must be loaded");
    let loaded_nos: Vec<u64> = cat.iter().map(|t| t.no).collect();
    let recorded_hits = hits.lock().unwrap().clone();

    assert!(
        recorded_hits.iter().any(|p| p == "/out/catalog.json")
            && recorded_hits.iter().any(|p| p == "/xs/catalog.json"),
        "First visit to /out+xs/catalog with only /out/ cached MUST refresh both constituent boards; hits={recorded_hits:?}, loaded_nos={loaded_nos:?}"
    );
    assert!(
        loaded_nos.contains(&1001) && loaded_nos.contains(&2002),
        "First visit to /out+xs/catalog must contain threads from BOTH /out/ (1001) and /xs/ (2002); got loaded_nos={loaded_nos:?}, hits={recorded_hits:?}"
    );

    // 2. Once BOTH constituent boards are cached and stale_after_mins == 0, visiting `/out+xs/`
    //    must stay offline-first (0 HTTP hits) and still show both boards.
    hits.lock().unwrap().clear();
    let _ = shell.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("/out+xs/".to_string()),
    });
    rt.block_on(shell.settle());
    let board_hits_cached = hits.lock().unwrap().clone();
    assert!(
        board_hits_cached.is_empty(),
        "When all constituent boards are cached and stale_after_mins == 0, /out+xs/ must stay offline-first; hits={board_hits_cached:?}"
    );

    // 3. Remove `/xs/catalog.json` so only `/out/` is cached, then verify Board Index `/out+xs/`
    //    also triggers remote catchup for BOTH constituent boards.
    let xs_cache_path = scry_plugin_chan::model::archive_store::ArchiveStore::with_site(
        sbx.join("storage"),
        SiteId::four_chan(),
    )
    .cached_file_path("xs", "catalog.json");
    assert!(xs_cache_path.exists(), "expected cached xs catalog at {xs_cache_path:?}");
    std::fs::remove_file(&xs_cache_path).expect("remove /xs/catalog.json");
    hits.lock().unwrap().clear();

    let (board_phase, board_res) = {
        let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
        rt.block_on(
            chan_ref
                .repo
                .scoped_for_site(&SiteId::four_chan(), false)
                .load_board_cached_or_remote("out+xs", 1, 0),
        )
    };
    assert!(
        matches!(
            board_phase,
            scry_plugin_chan::core::IngestionPhase::CachedDisk {
                needs_remote_catchup: true
            }
        ),
        "Board Index /out+xs/ with missing /xs/ cache must set needs_remote_catchup: true, got {board_phase:?}"
    );
    assert!(board_res.is_ok(), "Cached partial board index should still return immediately");

    // 4. Re-populate `/xs/catalog.json`, backdate ONLY `/xs/catalog.json` by 2 hours while `/out/`
    //    remains fresh, and confirm `stale_after_mins = 30` triggers catchup via `min_mtime`.
    {
        let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
        rt.block_on(
            chan_ref
                .repo
                .scoped_for_site(&SiteId::four_chan(), false)
                .fetch_catalog_prepared("xs"),
        )
        .expect("re-seed /xs/");
    }
    let two_hours_ago =
        std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
    std::fs::File::options()
        .write(true)
        .open(&xs_cache_path)
        .expect("open xs cache")
        .set_modified(two_hours_ago)
        .expect("backdate xs cache");
    let (stale_cat_phase, _) = {
        let chan_ref = shell.router().plugin::<ChanCore>("chan").expect("chan");
        rt.block_on(
            chan_ref
                .repo
                .scoped_for_site(&SiteId::four_chan(), false)
                .load_catalog_cached_or_remote("out+xs", 30),
        )
    };
    assert!(
        matches!(
            stale_cat_phase,
            scry_plugin_chan::core::IngestionPhase::CachedDisk {
                needs_remote_catchup: true
            }
        ),
        "Stale constituent board /xs/ must trigger needs_remote_catchup even when /out/ is fresh, got {stale_cat_phase:?}"
    );

    stop.store(true, Ordering::SeqCst);
    let _ = std::net::TcpStream::connect(addr);
    let _ = server_thread.join();
}



