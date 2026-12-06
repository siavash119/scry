use scry_plugin_chan::model::api::external_archive::parse_foolfuuka_thread_response;
use scry_plugin_chan::model::api::post::{
    Post, QuoteLinkTarget, QuoteTarget, ResolvedQuote, extract_html_quote_targets,
    parse_quote_target,
};
use scry_plugin_chan::model::api::parse_thread;

#[test]
fn test_html_quote_href_targets_preserved_across_4chan_foolfuuka_and_legacy_json() {
    let raw_4chan_json = r##"{
        "posts": [
            {
                "no": 100,
                "resto": 0,
                "time": 1710000000,
                "com": "Thread OP"
            },
            {
                "no": 101,
                "resto": 100,
                "time": 1710000010,
                "com": "<a href=\"#p100\" class=\"quotelink\">&gt;&gt;100</a> local, <a href=\"/g/thread/200#p205\" class=\"quotelink\">&gt;&gt;205</a> same-board cross-thread, <span class=\"deadlink\">&gt;&gt;333</span> dead same-board, <a href=\"//boards.4chan.org/v/thread/888#p999\" class=\"quotelink\">&gt;&gt;&gt;/v/999</a> live cross-board reply, <span class=\"deadlink\">&gt;&gt;&gt;/v/777</span> dead cross-board, <a href=\"//boards.4channel.org/tv/\" class=\"quotelink\">&gt;&gt;&gt;/tv/</a> board link"
            }
        ]
    }"##;

    let thread = parse_thread(raw_4chan_json).expect("parse 4chan thread");
    let reply = &thread.posts[1];

    assert!(
        reply.quote_targets.contains(&QuoteLinkTarget {
            board_code: "g".to_string(),
            thread_no: 200,
            post_no: 205,
        }),
        "same-board cross-thread <a href> must be preserved in post.quote_targets: {:?}",
        reply.quote_targets
    );
    assert!(
        reply.quote_targets.contains(&QuoteLinkTarget {
            board_code: "v".to_string(),
            thread_no: 888,
            post_no: 999,
        }),
        "cross-board reply <a href> must be preserved in post.quote_targets: {:?}",
        reply.quote_targets
    );

    let has_local = |k: u64| thread.find_post(k).is_some();

    // 1. Local quote >>100 present in thread -> ResolvedQuote::Local(100)
    assert_eq!(
        reply.resolve_quote_target("g", 100, has_local, &QuoteTarget::Local(100)),
        ResolvedQuote::Local(100)
    );

    // 2. Same-board cross-thread >>205 with href="/g/thread/200#p205" -> CrossThread with known thread_no = Some(200)
    assert_eq!(
        reply.resolve_quote_target("g", 100, has_local, &QuoteTarget::Local(205)),
        ResolvedQuote::CrossThread {
            board_code: "g".to_string(),
            thread_no: Some(200),
            post_key: 205,
        }
    );

    // 3. Deadlink same-board >>333 absent from thread -> CrossThread with unknown thread_no = None
    assert_eq!(
        reply.resolve_quote_target("g", 100, has_local, &QuoteTarget::Local(333)),
        ResolvedQuote::CrossThread {
            board_code: "g".to_string(),
            thread_no: None,
            post_key: 333,
        }
    );

    // 4. Live cross-board >>>/v/999 with href="//boards.4chan.org/v/thread/888#p999" -> CrossThread with known thread_no = Some(888)
    let raw_v999 = parse_quote_target(">>>/v/999").expect("parse >>>/v/999");
    assert_eq!(
        reply.resolve_quote_target("g", 100, has_local, &raw_v999),
        ResolvedQuote::CrossThread {
            board_code: "v".to_string(),
            thread_no: Some(888),
            post_key: 999,
        }
    );

    // 5. Deadlink cross-board >>>/v/777 (no href) -> CrossThread with unknown thread_no = None
    let raw_v777 = parse_quote_target(">>>/v/777").expect("parse >>>/v/777");
    assert_eq!(
        reply.resolve_quote_target("g", 100, has_local, &raw_v777),
        ResolvedQuote::CrossThread {
            board_code: "v".to_string(),
            thread_no: None,
            post_key: 777,
        }
    );

    // 6. Bare board link >>>/tv/ stays CrossBoard("tv")
    let raw_tv = parse_quote_target(">>>/tv/").expect("parse >>>/tv/");
    assert_eq!(
        reply.resolve_quote_target("g", 100, has_local, &raw_tv),
        ResolvedQuote::CrossBoard("tv".to_string())
    );

    // 7. Extract all resolved quotes from post #101 in order
    let all_resolved = reply.extract_resolved_quotes("g", 100, has_local);
    assert_eq!(
        all_resolved,
        vec![
            ResolvedQuote::Local(100),
            ResolvedQuote::CrossThread {
                board_code: "g".to_string(),
                thread_no: Some(200),
                post_key: 205,
            },
            ResolvedQuote::CrossThread {
                board_code: "g".to_string(),
                thread_no: None,
                post_key: 333,
            },
            ResolvedQuote::CrossThread {
                board_code: "v".to_string(),
                thread_no: Some(888),
                post_key: 999,
            },
            ResolvedQuote::CrossThread {
                board_code: "v".to_string(),
                thread_no: None,
                post_key: 777,
            },
            ResolvedQuote::CrossBoard("tv".to_string()),
        ]
    );

    // 8. FoolFuuka normalized comment preserves cross-thread and cross-board href targets on Post!
    let foolfuuka_json = r##"{
        "500": {
            "op": {
                "num": "500",
                "subnum": "0",
                "thread_num": "500",
                "op": "1",
                "timestamp": "1710000000",
                "name": "Anonymous",
                "comment_processed": "OP"
            },
            "posts": {
                "501": {
                    "num": "501",
                    "subnum": "0",
                    "thread_num": "500",
                    "op": "0",
                    "timestamp": "1710000010",
                    "name": "Anonymous",
                    "comment_processed": "<a href=\"https://desuarchive.org/g/thread/600/#605\" class=\"backlink\">&gt;&gt;605</a> and <a href=\"https://desuarchive.org/a/thread/700/#q709\">&gt;&gt;&gt;/a/709</a>"
                }
            }
        }
    }"##;
    let ff_thread =
        parse_foolfuuka_thread_response(foolfuuka_json, "g", 500, "desuarchive.org", true)
            .expect("parse foolfuuka thread");
    let ff_reply = ff_thread.find_post(501).expect("post 501");
    assert!(ff_reply.quote_targets.contains(&QuoteLinkTarget {
        board_code: "g".to_string(),
        thread_no: 600,
        post_no: 605,
    }));
    assert!(ff_reply.quote_targets.contains(&QuoteLinkTarget {
        board_code: "a".to_string(),
        thread_no: 700,
        post_no: 709,
    }));

    // 9. Legacy thread.json without `quote_targets` deserializes cleanly and extracts hrefs from `com`
    let legacy_post: Post = serde_json::from_str(
        r#"{"no": 55, "resto": 50, "time": 1710000000, "com": "<a href=\"/g/thread/90#p95\">&gt;&gt;95</a>"}"#,
    )
    .expect("deserialize legacy post");
    assert_eq!(
        legacy_post.resolve_quote_target("g", 50, |_| false, &QuoteTarget::Local(95)),
        ResolvedQuote::CrossThread {
            board_code: "g".to_string(),
            thread_no: Some(90),
            post_key: 95,
        }
    );
    assert_eq!(
        extract_html_quote_targets(legacy_post.com.as_deref().unwrap_or("")),
        vec![QuoteLinkTarget {
            board_code: "g".to_string(),
            thread_no: 90,
            post_no: 95,
        }]
    );
}

#[tokio::test]
async fn test_sqlite_post_index_save_rescan_delete_and_three_step_thread_no_resolution() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use scry_core::TestSandbox;
    use scry_plugin_chan::cli::{CliArgs, CliCommand, run_cli_rescan_with_fallback};
    use scry_plugin_chan::model::api::{
        ChanSite, ExternalArchiveKind, ExternalArchiveProvider, RateLimitConfig, RequestPriority,
        Thread,
    };
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::repository::ChanRepository;
    use scry_plugin_chan::model::settings::AppSettings;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let sandbox = TestSandbox::new("sqlite_post_index_and_cascade");
    let storage_dir = sandbox.path().join("archives");
    let store = ArchiveStore::new(&storage_dir);

    // 1. save_thread populates post_index for OP and all replies
    let saved_thread = Thread::new(vec![
        Post {
            no: 2000,
            resto: 0,
            time: 1710000000,
            com: Some("Saved OP".to_string()),
            ..Default::default()
        },
        Post {
            no: 2042,
            resto: 2000,
            time: 1710000020,
            com: Some("Saved reply".to_string()),
            ..Default::default()
        },
    ]);
    store
        .save_thread("g", 2000, &saved_thread)
        .expect("save_thread");
    assert_eq!(store.lookup_thread_no_for_post("g", 2000), Some(2000));
    assert_eq!(store.lookup_thread_no_for_post("g", 2042), Some(2000));
    assert_eq!(store.lookup_thread_no_for_post("v", 2042), None);

    // delete_thread cleans post_index rows for that thread
    store.delete_thread("g", 2000);
    assert_eq!(store.lookup_thread_no_for_post("g", 2042), None);

    // 2. Pre-existing historical thread.json folder written directly on disk (before post_index)
    //    is indexed into post_index by CLI `rescan` and `rebuild-db`!
    let hist_dir = storage_dir.join("4chan").join("v").join("2024-03").join("888000");
    std::fs::create_dir_all(&hist_dir).expect("create historical thread dir");
    let hist_json = r#"{
        "posts": [
            {"no": 888000, "resto": 0, "time": 1710000000, "com": "Historical /v/ OP"},
            {"no": 888123, "resto": 888000, "time": 1710000030, "com": "Historical /v/ reply"}
        ]
    }"#;
    std::fs::write(hist_dir.join("thread.json"), hist_json).expect("write historical thread.json");
    assert_eq!(
        store.lookup_thread_no_for_post("v", 888123),
        None,
        "unscanned raw folder should not be in SQLite post_index yet"
    );

    let settings_for_cli = AppSettings {
        storage_directory: storage_dir.clone(),
        ..Default::default()
    };
    let report = run_cli_rescan_with_fallback(
        CliArgs {
            command: Some(CliCommand::Rescan { rebuild: true }),
            config_file: None,
            directory: None,
            private: false,
        },
        Some(settings_for_cli),
    )
    .expect("CLI rebuild-db");
    assert_eq!(report.threads_found, 1);
    assert_eq!(store.lookup_thread_no_for_post("v", 888000), Some(888000));
    assert_eq!(store.lookup_thread_no_for_post("v", 888123), Some(888000));

    // 3. Three-step cascade over loopback ChanSite + FoolFuuka ExternalArchive:
    //    - Indexed post (888123) resolves from post_index with ZERO HTTP calls;
    //    - Deadlink reply (999777) resolves via FoolFuuka `/_/api/chan/post/?board=v&num=999777` -> 999000;
    //    - Live OP (555000) not yet on FoolFuuka resolves via final live-ChanSite OP check!
    async fn read_path(sock: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::with_capacity(512);
        let mut chunk = [0_u8; 256];
        loop {
            match sock.read(&mut chunk).await {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 4096 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string()
    }

    let chan_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind chan");
    let chan_base = format!("http://{}", chan_listener.local_addr().expect("addr"));
    let chan_hits = Arc::new(AtomicUsize::new(0));
    let chan_hits_srv = Arc::clone(&chan_hits);
    let _chan_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = chan_listener.accept().await {
            let hits = Arc::clone(&chan_hits_srv);
            tokio::spawn(async move {
                let path = read_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                if path == "/v/thread/555000.json" {
                    let body = r#"{"posts":[{"no":555000,"resto":0,"time":1710000100,"com":"Live /v/ OP"}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else {
                    let _ = sock
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            });
        }
    });

    let arch_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind arch");
    let arch_base = format!("http://{}", arch_listener.local_addr().expect("addr"));
    let arch_hits = Arc::new(AtomicUsize::new(0));
    let arch_hits_srv = Arc::clone(&arch_hits);
    let _arch_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = arch_listener.accept().await {
            let hits = Arc::clone(&arch_hits_srv);
            tokio::spawn(async move {
                let path = read_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                if path.starts_with("/_/api/chan/post/") && path.contains("num=999777") {
                    let body = r#"{"num":"999777","subnum":"0","thread_num":"999000","op":"0","timestamp":"1710000050","name":"Anon","comment_processed":"Deadlink reply"}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else {
                    let body = r#"{"error":"Post not found."}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            });
        }
    });

    let repo = ChanRepository::with_rate_limits(
        ChanSite::custom("loopback", &chan_base, &chan_base, &chan_base),
        RateLimitConfig {
            enforce_rate_limits: false,
            ..Default::default()
        },
        &storage_dir,
    );
    repo.set_external_archives(vec![ExternalArchiveProvider {
        id: "b4k".to_string(),
        name: "arch.b4k.dev".to_string(),
        domain: "arch.b4k.dev".to_string(),
        base_url: arch_base,
        kind: ExternalArchiveKind::FoolFuuka,
        enabled: true,
        boards: vec!["v".to_string()],
        files: Vec::new(),
        min_interval_ms_override: None,
    }]);
    let scoped = repo.scoped(false);

    // Step A: post_index hit -> 0 network requests!
    let t_local = scoped
        .resolve_post_thread_no_checked("v", 888123, RequestPriority::Interactive)
        .await
        .expect("resolve from post_index");
    assert_eq!(t_local, 888000);
    assert_eq!(chan_hits.load(Ordering::SeqCst), 0);
    assert_eq!(arch_hits.load(Ordering::SeqCst), 0);

    // Step B: FoolFuuka `/_/api/chan/post/` hit -> 999000!
    let t_ff = scoped
        .resolve_post_thread_no_checked("v", 999777, RequestPriority::Interactive)
        .await
        .expect("resolve from FoolFuuka post endpoint");
    assert_eq!(t_ff, 999000);
    assert_eq!(arch_hits.load(Ordering::SeqCst), 1);

    // Step C: Unindexed deadlink missing from FoolFuuka returns NotFound with ZERO speculative ChanSite probes!
    let deadlink_res = scoped
        .resolve_post_thread_no_checked("v", 555000, RequestPriority::Interactive)
        .await;
    assert!(
        matches!(deadlink_res, Err(scry_plugin_chan::model::api::ApiError::NotFound(_))),
        "unindexed deadlink missing from ExternalArchive must return NotFound without probing ChanSite, got: {deadlink_res:?}"
    );
    assert_eq!(
        chan_hits.load(Ordering::SeqCst),
        0,
        "resolve_post_thread_no must NEVER send speculative GET /{{board}}/thread/{{raw_no}}.json probes to ChanSite"
    );
}

#[tokio::test]
async fn test_cross_thread_inline_fetch_stale_cache_refresh_bulk_c_negative_cache_and_private_isolation() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use scry_core::{
        NavAction, PluginTabStore, ShellTabKind, TabModifyOp, TestSandbox, WindowGeometry,
    };
    use scry_plugin_chan::CHAN_PLUGIN_ID;
    use scry_plugin_chan::core::{ChanCore, ChanTopology, Message, PostStreamMessage};
    use scry_plugin_chan::model::api::post::{encode_cross_thread_child_key, parse_quote_target};
    use scry_plugin_chan::model::api::{
        ChanSite, ExternalArchiveKind, ExternalArchiveProvider, Thread,
    };
    use scry_plugin_chan::model::archive_store::VALID_1X1_JPEG;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::CrossQuoteState;
    use scry_plugin_chan::model::settings::AppSettings;
    use scry_plugin_chan::model::tab::ChanRoute;
    use scry_runtime::{
        MediaStore, PluginCore, PluginRoute, PluginStateRef, PluginTask, PluginUpdateContext,
        RuntimeWindowId, ShellProfile, ShellWorkspace,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_req_path(sock: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::with_capacity(1024);
        let mut chunk = [0_u8; 512];
        loop {
            match sock.read(&mut chunk).await {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 8192 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string()
    }

    let t200_has_205 = Arc::new(AtomicBool::new(false));
    let chan_t200_hits = Arc::new(AtomicUsize::new(0));
    let arch_notfound_hits = Arc::new(AtomicUsize::new(0));

    let chan_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind chan");
    let chan_base = format!("http://{}", chan_listener.local_addr().expect("addr"));
    {
        let has_205 = Arc::clone(&t200_has_205);
        let hits_200 = Arc::clone(&chan_t200_hits);
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = chan_listener.accept().await {
                let has_205 = Arc::clone(&has_205);
                let hits_200 = Arc::clone(&hits_200);
                tokio::spawn(async move {
                    let path = read_req_path(&mut sock).await;
                    if path == "/g/thread/200.json" {
                        hits_200.fetch_add(1, Ordering::SeqCst);
                        let body = if has_205.load(Ordering::SeqCst) {
                            r#"{"posts":[
                                {"no":200,"resto":0,"time":1710000000,"sub":"T200 OP","com":"Thread 200 OP"},
                                {"no":201,"resto":200,"time":1710000010,"com":">>200 first reply in T200"},
                                {"no":205,"resto":200,"time":1710000050,"com":">>201 brand new reply in T200"}
                            ]}"#
                        } else {
                            r#"{"posts":[
                                {"no":200,"resto":0,"time":1710000000,"sub":"T200 OP","com":"Thread 200 OP"},
                                {"no":201,"resto":200,"time":1710000010,"com":">>200 first reply in T200"}
                            ]}"#
                        };
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else if path == "/a/thread/77700.json" {
                        let body = r#"{"posts":[
                            {"no":77700,"resto":0,"time":1710000000,"tim":1710000000111,"ext":".jpg","filename":"priv","w":100,"h":100,"tn_w":50,"tn_h":50,"com":"Private cross OP"},
                            {"no":77702,"resto":77700,"time":1710000020,"com":">>77700 private cross reply"}
                        ]}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else if path.ends_with("s.jpg") {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            VALID_1X1_JPEG.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        let _ = sock.write_all(VALID_1X1_JPEG).await;
                    } else {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    }
                });
            }
        });
    }

    let arch_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind arch");
    let arch_base = format!("http://{}", arch_listener.local_addr().expect("addr"));
    {
        let nf_hits = Arc::clone(&arch_notfound_hits);
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = arch_listener.accept().await {
                let nf_hits = Arc::clone(&nf_hits);
                tokio::spawn(async move {
                    let path = read_req_path(&mut sock).await;
                    if path.starts_with("/_/api/chan/post/") && path.contains("num=999") {
                        let body = r#"{"num":"999","subnum":"0","thread_num":"888","op":"0","timestamp":"1710000030","name":"Anon","comment_processed":"&gt;&gt;888 recovered deadlink reply"}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else if path.starts_with("/_/api/chan/thread/") && path.contains("num=888") {
                        let body = r#"{
                            "888": {
                                "op": {
                                    "num": "888",
                                    "subnum": "0",
                                    "thread_num": "888",
                                    "op": "1",
                                    "timestamp": "1710000000",
                                    "name": "Anonymous",
                                    "title": "Archived /v/ Thread",
                                    "comment_processed": "Archived /v/ OP"
                                },
                                "posts": {
                                    "999": {
                                        "num": "999",
                                        "subnum": "0",
                                        "thread_num": "888",
                                        "op": "0",
                                        "timestamp": "1710000030",
                                        "name": "Anon",
                                        "comment_processed": "&gt;&gt;888 recovered deadlink reply"
                                    },
                                    "1002": {
                                        "num": "1002",
                                        "subnum": "0",
                                        "thread_num": "888",
                                        "op": "0",
                                        "timestamp": "1710000040",
                                        "name": "Backlinker",
                                        "comment_processed": "&gt;&gt;999 reply inside archived thread"
                                    }
                                }
                            }
                        }"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else {
                        if path.contains("404999") {
                            nf_hits.fetch_add(1, Ordering::SeqCst);
                        }
                        let body = r#"{"error":"Not found."}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    }
                });
            }
        });
    }

    let sandbox = TestSandbox::new("cross_thread_core_slice3");
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", false, &sandbox);
    let pctx = profile.plugin_context(CHAN_PLUGIN_ID);
    let settings = AppSettings {
        enforce_rate_limits: true,
        chan_api_min_interval_ms: 20,
        archive_api_min_interval_ms: 20,
        storage_directory: sandbox.path().join("archives"),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
            ChanSite::custom("loopback", &chan_base, &chan_base, &chan_base),
        ),
        external_archives: vec![ExternalArchiveProvider {
            id: "b4k".to_string(),
            name: "arch.b4k.dev".to_string(),
            domain: "arch.b4k.dev".to_string(),
            base_url: arch_base,
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: vec!["g".to_string(), "v".to_string(), "a".to_string()],
            files: vec!["g".to_string(), "v".to_string(), "a".to_string()],
            min_interval_ms_override: None,
        }],
        archive_override: scry_core::PluginArchiveOverride::custom(scry_core::ArchiveSettings {
            retention_policy: scry_core::RetentionPolicy::ArchiveEverything,
            ..Default::default()
        }),
        ..Default::default()
    };

    let mut core = ChanCore::new_plugin();
    let mut tabs = PluginTabStore::new();
    let mut media = MediaStore::new();
    let _ = core.init(&pctx, settings, &mut tabs);

    let win_id = RuntimeWindowId::unique();
    let mut ws = ShellWorkspace::new();
    let mut tree = scry_core::TabTree::new();
    let pub_route = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 100,
        title: "Main".to_string(),
        site: "loopback".to_string(),
    };
    let pub_tab = tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        ShellTabKind::View(
            PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&pub_route), &pub_route)
                .expect("plugin route"),
        ),
    );
    let _ = ws.open_window(
        win_id,
        tree,
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        false,
    );

    // Helper that dispatches a Message into ChanCore and recursively awaits all spawned PluginTasks
    #[allow(clippy::too_many_arguments)]
    async fn run_core_msg(
        core: &mut ChanCore,
        tabs: &mut PluginTabStore<scry_plugin_chan::TabSession>,
        media: &mut MediaStore,
        ws: &ShellWorkspace,
        active_tab: u64,
        is_private: bool,
        win_id: RuntimeWindowId,
        msg: Message,
    ) -> Vec<(Option<u64>, NavAction<ChanRoute>)> {
        let mut queue = std::collections::VecDeque::from([msg]);
        let mut nav_actions = Vec::new();
        let panels = Vec::new();
        while let Some(next_msg) = queue.pop_front() {
            let ctx = PluginUpdateContext {
                active_tab: Some(active_tab),
                is_private,
                current_window: Some(win_id),
                modifiers: scry_core::KeyModifiers::EMPTY,
                window_size: scry_core::Size2D::new(1280.0, 840.0),
            };
            let out = core.update(
                ctx,
                PluginStateRef {
                    tabs,
                    media,
                    topology: ChanTopology::new(ws, CHAN_PLUGIN_ID, Some(active_tab), &panels),
                },
                next_msg,
            );
            nav_actions.extend(out.nav_actions);
            collect_task_messages(out.tasks, &mut queue).await;
        }
        nav_actions
    }

    async fn collect_task_messages(
        task: PluginTask<Message>,
        queue: &mut std::collections::VecDeque<Message>,
    ) {
        for next_msg in task.collect_all().await {
            queue.push_back(next_msg);
        }
    }

    // Seed thread /g/100 into pub_tab
    let t100: Thread = serde_json::from_str(
        r##"{
            "posts": [
                {"no": 100, "resto": 0, "time": 1710000000, "com": "OP of 100"},
                {
                    "no": 101,
                    "resto": 100,
                    "time": 1710000010,
                    "com": "<a href=\"#p100\" class=\"quotelink\">&gt;&gt;100</a> <a href=\"/g/thread/200#p201\" class=\"quotelink\">&gt;&gt;201</a> <span class=\"deadlink\">&gt;&gt;&gt;/v/999</span> <span class=\"deadlink\">&gt;&gt;&gt;/v/404999</span>"
                },
                {
                    "no": 102,
                    "resto": 100,
                    "time": 1710000060,
                    "com": "<a href=\"/g/thread/200#p205\" class=\"quotelink\">&gt;&gt;205</a>"
                }
            ]
        }"##,
    )
    .expect("parse t100");
    let t100_msg = Message::prepared_thread(&core.repo, false, pub_tab, "g", 100, false, Ok(t100));
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        pub_tab,
        false,
        win_id,
        t100_msg,
    )
    .await;

    // 1. Left-click same-board cross-thread >>201 on #101 -> expands inline & archives full /g/200!
    let key_g_201 = encode_cross_thread_child_key("g", 201);
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        pub_tab,
        false,
        win_id,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![101],
            target: scry_plugin_chan::model::api::post::QuoteTarget::Local(201),
        }),
    )
    .await;

    {
        let st = tabs.get(pub_tab).expect("pub_tab session");
        assert!(st.nested_quotes().contains(&(vec![101], key_g_201)));
        assert_eq!(
            st.cross_quote_states().get(&key_g_201),
            Some(&CrossQuoteState::Resolved {
                board_code: "g".to_string(),
                thread_no: 200,
                post_key: 201,
            })
        );
    }
    assert_eq!(
        core.repo.maintenance().archive().lookup_thread_no_for_post("g", 201),
        Some(200)
    );
    assert_eq!(chan_t200_hits.load(Ordering::SeqCst), 1);

    // 2. Stale-Cache Refresh: post #205 is now added to /g/200 on loopback ChanSite!
    //    Clicking >>205 on #102 detects #205 is absent from cached /g/200, re-fetches & merges /g/200, and resolves #205!
    t200_has_205.store(true, Ordering::SeqCst);
    let key_g_205 = encode_cross_thread_child_key("g", 205);
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        pub_tab,
        false,
        win_id,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![102],
            target: scry_plugin_chan::model::api::post::QuoteTarget::Local(205),
        }),
    )
    .await;

    assert_eq!(
        chan_t200_hits.load(Ordering::SeqCst),
        2,
        "stale cached thread missing target_post_no #205 must re-fetch from ChanSite"
    );
    {
        let st = tabs.get(pub_tab).expect("pub_tab session");
        assert_eq!(
            st.cross_quote_states().get(&key_g_205),
            Some(&CrossQuoteState::Resolved {
                board_code: "g".to_string(),
                thread_no: 200,
                post_key: 205,
            })
        );
        let (p205, t_no, b_code) = st
            .cross_post_by_child_key(key_g_205)
            .expect("resolved #205 post in session");
        assert_eq!(p205.no, 205);
        assert_eq!(t_no, 200);
        assert_eq!(b_code, "g");
    }
    assert_eq!(
        core.repo.maintenance().archive().lookup_thread_no_for_post("g", 205),
        Some(200)
    );

    // Unnest >>201 from #101 so we can test bulk `c` (`TogglePostNesting`) on #101 from clean state
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        pub_tab,
        false,
        win_id,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![101],
            target: scry_plugin_chan::model::api::post::QuoteTarget::Local(key_g_201),
        }),
    )
    .await;
    assert!(
        !tabs
            .get(pub_tab)
            .unwrap()
            .nested_quotes()
            .contains(&(vec![101], key_g_201))
    );

    // 3. Focus #101 (idx 1) and press `c` (`TogglePostNesting`):
    //    - Expands local >>100 AND all cross-thread quotes (`>>201`, deadlink `>>>/v/999`, missing `>>>/v/404999`)!
    tabs.get_mut(pub_tab).unwrap().focus_item(1);
    let key_v_999 = encode_cross_thread_child_key("v", 999);
    let key_v_404999 = encode_cross_thread_child_key("v", 404999);
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        pub_tab,
        false,
        win_id,
        Message::CommandTriggered(ChanCommand::TogglePostNesting),
    )
    .await;

    {
        let st = tabs.get(pub_tab).expect("pub_tab");
        assert!(st.nested_quotes().contains(&(vec![101], 100)), "local quote >>100 nested");
        assert!(st.nested_quotes().contains(&(vec![101], key_g_201)), "cross-thread >>201 nested");
        assert!(st.nested_quotes().contains(&(vec![101], key_v_999)), "cross-board >>>/v/999 nested");
        assert!(st.nested_quotes().contains(&(vec![101], key_v_404999)), "missing >>>/v/404999 nested");
        assert_eq!(
            st.cross_quote_states().get(&key_v_999),
            Some(&CrossQuoteState::Resolved {
                board_code: "v".to_string(),
                thread_no: 888,
                post_key: 999,
            }),
            "deadlink >>>/v/999 must resolve via FoolFuuka /_/api/chan/post/ and fetch /v/888"
        );
        // Backlinks map for /v/888 must include 1002 replying to 999!
        let rmap = st
            .cross_threads_replies()
            .get(&("v".to_string(), 888))
            .expect("backlinks for /v/888");
        assert_eq!(rmap.get(&999).map(Vec::as_slice), Some(&[1002][..]));
        assert_eq!(
            st.cross_quote_states().get(&key_v_404999),
            Some(&CrossQuoteState::NotFound {
                board_code: "v".to_string(),
                post_key: 404999,
            })
        );
    }
    assert_eq!(
        core.repo.maintenance().archive().lookup_thread_no_for_post("v", 999),
        Some(888),
        "full thread /v/888 must be archived into ArchiveStore + post_index"
    );

    // 4. Session Negative Cache: toggle `c` off and `c` on again -> 0 additional hits for missing 404999!
    let nf_hits_before = arch_notfound_hits.load(Ordering::SeqCst);
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        pub_tab,
        false,
        win_id,
        Message::CommandTriggered(ChanCommand::TogglePostNesting),
    )
    .await;
    assert!(
        tabs.get(pub_tab)
            .unwrap()
            .nested_quotes()
            .iter()
            .all(|(p, _)| p.first() != Some(&101)),
        "second `c` collapses all nested local and cross-thread children under #101"
    );
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        pub_tab,
        false,
        win_id,
        Message::CommandTriggered(ChanCommand::TogglePostNesting),
    )
    .await;
    assert_eq!(
        arch_notfound_hits.load(Ordering::SeqCst),
        nf_hits_before,
        "session negative cache must prevent re-querying missing post 404999 on repeated `c`"
    );
    assert_eq!(
        tabs.get(pub_tab)
            .unwrap()
            .cross_quote_states()
            .get(&key_v_404999),
        Some(&CrossQuoteState::NotFound {
            board_code: "v".to_string(),
            post_key: 404999,
        })
    );

    // 5. PrivateTab Zero-Disk Isolation: expanding cross-board `<a href="/a/thread/77700#p77702">&gt;&gt;&gt;/a/77702</a>`
    //    inside a PrivateTab keeps thread & thumbnails strictly in RAM!
    let priv_route = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 100,
        title: "Priv".to_string(),
        site: "loopback".to_string(),
    };
    let _ = ws.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #100 (Private)".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&priv_route), &priv_route)
                    .expect("priv plugin route"),
            ),
            force_private: true,
            select: true,
        },
    );
    let priv_tab = ws
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("priv_tab active");
    let priv_t100: Thread = serde_json::from_str(
        r##"{
            "posts": [
                {"no": 100, "resto": 0, "time": 1710000000, "com": "OP"},
                {"no": 105, "resto": 100, "time": 1710000020, "com": "<a href=\"/a/thread/77700#p77702\" class=\"quotelink\">&gt;&gt;&gt;/a/77702</a>"}
            ]
        }"##,
    )
    .expect("parse priv_t100");
    let priv_msg =
        Message::prepared_thread(&core.repo, true, priv_tab, "g", 100, false, Ok(priv_t100));
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        priv_tab,
        true,
        win_id,
        priv_msg,
    )
    .await;

    let raw_a_77702 = parse_quote_target(">>>/a/77702").expect("parse >>>/a/77702");
    let key_a_77702 = encode_cross_thread_child_key("a", 77702);
    let _ = run_core_msg(
        &mut core,
        &mut tabs,
        &mut media,
        &ws,
        priv_tab,
        true,
        win_id,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![105],
            target: raw_a_77702,
        }),
    )
    .await;

    assert_eq!(
        tabs.get(priv_tab)
            .unwrap()
            .cross_quote_states()
            .get(&key_a_77702),
        Some(&CrossQuoteState::Resolved {
            board_code: "a".to_string(),
            thread_no: 77700,
            post_key: 77702,
        })
    );
    assert!(
        core.repo.maintenance().archive().load_thread("a", 77700).is_none(),
        "PrivateTab cross-thread expansion must write zero files to ArchiveStore"
    );
    assert_eq!(
        core.repo.maintenance().archive().lookup_thread_no_for_post("a", 77702),
        None,
        "PrivateTab cross-thread expansion must write zero rows to SQLite post_index"
    );
    assert!(
        !core.has_public_cross_thread("a", 77700),
        "PrivateTab cross-thread fetch must not leak into public cross-thread RAM cache"
    );
}


