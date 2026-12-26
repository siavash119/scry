
#[cfg(feature = "iced")]
mod common;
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
                ..Default::default()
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

#[cfg(any(feature = "iced", feature = "egui"))]
mod cross_thread_inline_ui {
#[cfg(feature = "iced")]
use super::common;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use scry_plugin_chan::model::api::{ChanSite, ExternalArchiveKind, ExternalArchiveProvider};
use scry_plugin_chan::model::archive_store::{VALID_1X1_JPEG, VALID_1X1_PNG};

struct CrossThreadUiRig {
    pub chan_base: String,
    pub archive_base: String,
    pub hold_fetches: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    chan_addr: std::net::SocketAddr,
    archive_addr: std::net::SocketAddr,
}

impl Drop for CrossThreadUiRig {
    fn drop(&mut self) {
        self.hold_fetches.store(false, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.chan_addr);
        let _ = std::net::TcpStream::connect(self.archive_addr);
    }
}

fn read_http_path(stream: &mut std::net::TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 512];
    loop {
        match stream.read(&mut chunk) {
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

fn spawn_cross_thread_ui_rig() -> CrossThreadUiRig {
    let stop = Arc::new(AtomicBool::new(false));
    let hold_fetches = Arc::new(AtomicBool::new(false));

    let chan_listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback chan");
    let chan_addr = chan_listener.local_addr().expect("chan addr");
    let chan_base = format!("http://{chan_addr}");
    {
        let stop = Arc::clone(&stop);
        let hold = Arc::clone(&hold_fetches);
        std::thread::spawn(move || {
            while let Ok((mut sock, _)) = chan_listener.accept() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let hold = Arc::clone(&hold);
                let stop_inner = Arc::clone(&stop);
                std::thread::spawn(move || {
                    let path = read_http_path(&mut sock);
                    if path != "/g/thread/100.json" {
                        while hold.load(Ordering::SeqCst) && !stop_inner.load(Ordering::SeqCst) {
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                    }
                    if path == "/g/thread/100.json" {
                        let body = r##"{"posts":[
                            {"no":100,"resto":0,"time":1710000000,"sub":"Main /g/100","com":"OP of /g/100"},
                            {"no":101,"resto":100,"time":1710000010,"com":"<a href=\"#p100\" class=\"quotelink\">&gt;&gt;100</a> <a href=\"/g/thread/200#p201\" class=\"quotelink\">&gt;&gt;201</a> <span class=\"deadlink\">&gt;&gt;&gt;/v/999</span> <span class=\"deadlink\">&gt;&gt;&gt;/v/404999</span>"}
                        ]}"##;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes());
                    } else if path == "/g/thread/200.json" {
                        let body = r##"{"posts":[
                            {"no":200,"resto":0,"time":1710000000,"sub":"Other /g/200","com":"OP of /g/200"},
                            {"no":201,"resto":200,"time":1710000020,"com":"&gt;&gt;200 live same-board cross reply body"}
                        ]}"##;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes());
                    } else if path.ends_with("s.jpg") {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            VALID_1X1_JPEG.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes());
                        let _ = sock.write_all(VALID_1X1_JPEG);
                    } else {
                        let _ = sock.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                });
            }
        });
    }

    let archive_listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback archive");
    let archive_addr = archive_listener.local_addr().expect("archive addr");
    let archive_base = format!("http://{archive_addr}");
    {
        let stop = Arc::clone(&stop);
        let hold = Arc::clone(&hold_fetches);
        let base = archive_base.clone();
        std::thread::spawn(move || {
            while let Ok((mut sock, _)) = archive_listener.accept() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let hold = Arc::clone(&hold);
                let stop_inner = Arc::clone(&stop);
                let base = base.clone();
                std::thread::spawn(move || {
                    let path = read_http_path(&mut sock);
                    while hold.load(Ordering::SeqCst) && !stop_inner.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    if path.starts_with("/_/api/chan/post/") && path.contains("num=999") {
                        let body = r#"{"num":"999","subnum":"0","thread_num":"888","op":"0","timestamp":"1710000030","name":"Anon","comment_processed":"&gt;&gt;888 recovered cross-board reply body"}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes());
                    } else if path.starts_with("/_/api/chan/thread/") && path.contains("num=888") {
                        let body = format!(
                            r#"{{
                                "888": {{
                                    "op": {{
                                        "num": "888",
                                        "subnum": "0",
                                        "thread_num": "888",
                                        "op": "1",
                                        "timestamp": "1710000000",
                                        "name": "Anonymous",
                                        "title": "Archived /v/888 Thread",
                                        "comment_processed": "Archived /v/888 OP body",
                                        "media": {{
                                            "spoiler": "0",
                                            "media_orig": "1710000000888.png",
                                            "media_filename": "v_op.png",
                                            "media_w": "320",
                                            "media_h": "240",
                                            "media_size": "1024",
                                            "preview_w": "120",
                                            "preview_h": "90",
                                            "thumb_link": "{base}/v/thumb/1710/1710000000888s.jpg",
                                            "media_link": "{base}/v/image/1710/1710000000888.png"
                                        }}
                                    }},
                                    "posts": {{
                                        "999": {{
                                            "num": "999",
                                            "subnum": "0",
                                            "thread_num": "888",
                                            "op": "0",
                                            "timestamp": "1710000030",
                                            "name": "Anon",
                                            "comment_processed": "&gt;&gt;888 recovered cross-board reply body",
                                            "media": {{
                                                "spoiler": "0",
                                                "media_orig": "1710000030999.png",
                                                "media_filename": "v_reply.png",
                                                "media_w": "400",
                                                "media_h": "300",
                                                "media_size": "2048",
                                                "preview_w": "120",
                                                "preview_h": "90",
                                                "thumb_link": "{base}/v/thumb/1710/1710000030999s.jpg",
                                                "media_link": "{base}/v/image/1710/1710000030999.png"
                                            }}
                                        }},
                                        "1002": {{
                                            "num": "1002",
                                            "subnum": "0",
                                            "thread_num": "888",
                                            "op": "0",
                                            "timestamp": "1710000040",
                                            "name": "Backlinker",
                                            "comment_processed": "&gt;&gt;999 backlink reply inside /v/888",
                                            "media": {{
                                                "spoiler": "0",
                                                "media_orig": "17100000401002.png",
                                                "media_filename": "purged_dmca.png",
                                                "media_w": "320",
                                                "media_h": "240",
                                                "media_size": "1024",
                                                "preview_w": "120",
                                                "preview_h": "90",
                                                "thumb_link": "{base}/v/thumb/1710/17100000401002s.jpg",
                                                "media_link": "{base}/v/missing_image/17100000401002.png"
                                            }}
                                        }}
                                    }}
                                }}
                            }}"#
                        );
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes());
                    } else if path.contains("/v/thumb/") {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            VALID_1X1_JPEG.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes());
                        let _ = sock.write_all(VALID_1X1_JPEG);
                    } else if path.contains("/v/image/") {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            VALID_1X1_PNG.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes());
                        let _ = sock.write_all(VALID_1X1_PNG);
                    } else if path.contains("/v/missing_image/") {
                        let _ = sock.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    } else {
                        let body = r#"{"error":"Not found."}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes());
                    }
                });
            }
        });
    }

    CrossThreadUiRig {
        chan_base,
        archive_base,
        hold_fetches,
        stop,
        chan_addr,
        archive_addr,
    }
}

fn loopback_b4k_provider(archive_base: &str) -> ExternalArchiveProvider {
    ExternalArchiveProvider {
        id: "b4k".to_string(),
        name: "arch.b4k.dev".to_string(),
        domain: "arch.b4k.dev".to_string(),
        base_url: archive_base.to_string(),
        kind: ExternalArchiveKind::FoolFuuka,
        enabled: true,
        boards: vec!["g".to_string(), "v".to_string()],
        files: vec!["g".to_string(), "v".to_string()],
        min_interval_ms_override: None,
    }
}

#[cfg(feature = "egui")]
#[test]
fn test_egui_cross_thread_inline_cards_loading_resolved_pill_recursive_qr_notfound_and_right_click() {
    use scry_core::{ShellTabKind, TabTree, TestSandbox};
    use scry_egui::{BrowserShell, PluginRoute, ShellProfile, ViewRouter};
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::model::api::post::{
        QuoteTarget, encode_cross_thread_child_key, parse_quote_target,
    };
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::tab::ChanRoute;
    use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin, Message};

    fn collect_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(text_shape) => {
                out.push(text_shape.galley.text().to_string());
            }
            egui::epaint::Shape::Vec(shapes) => {
                for s in shapes {
                    collect_shape_texts(s, out);
                }
            }
            _ => {}
        }
    }

    fn contains_rendered_substr(output: &egui::FullOutput, needle: &str) -> bool {
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect_shape_texts(&clipped.shape, &mut texts);
        }
        texts.iter().any(|t| t.contains(needle))
    }

    let rig = spawn_cross_thread_ui_rig();
    let sandbox = TestSandbox::new("egui_cross_thread_inline_cards");

    let profile =
        ShellProfile::sandboxed("scry-chan-egui-ct", "scry-chan", true, &sandbox).with_toolkit_id("egui");
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    let mut init_tree: TabTree<PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);

    let mut shell = BrowserShell::new_with_tree(profile, router, init_tree);
    {
        let chan = shell
            .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan plugin");
        chan.settings.enforce_rate_limits = false;
        chan.settings.set_default_site_config(ChanSite::custom(
            "loopback",
            &rig.chan_base,
            &rig.chan_base,
            &rig.chan_base,
        ));
        chan.settings.external_archives = vec![loopback_b4k_provider(&rig.archive_base)];
        chan.settings_state.sync_from_settings(&chan.settings);
        chan.rebuild_repo_transport();
        // Seed cross-board `(You)` collision: `/g/#999` is `(You)` (host board), `/v/#999` is NOT `(You)`,
        // while `/v/#1002` IS `(You)` on `/v/`!
        chan.repo
            .maintenance()
            .archive()
            .record_user_post("g", 900, 999, "pw");
        let _ = chan.repo.scoped(false).record_user_post_in_ram("g", 999, "pw");
        chan.repo
            .maintenance()
            .archive()
            .record_user_post("v", 888, 1002, "pw");
        let _ = chan.repo.scoped(false).record_user_post_in_ram("v", 1002, "pw");
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 960.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    shell.run_headless_frame(&ctx, frame_input());

    // Open /g/100 (fetches from loopback ChanSite)
    shell.submit_url("/g/100");
    let mut out = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..50 {
        if contains_rendered_substr(&out, "OP of /g/100") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        out = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(contains_rendered_substr(&out, "OP of /g/100"));

    let main_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("main tab id");

    // 1. Hold network fetches & left-click deadlink `>>>/v/999` on #101 -> Loading card renders!
    rig.hold_fetches.store(true, Ordering::SeqCst);
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![101],
            target: parse_quote_target(">>>/v/999").expect("parse >>>/v/999"),
        }),
    );
    let out_loading = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_loading, "↳ /v/#999 — Fetching thread…"),
        "Loading cross-thread card must render '↳ /v/#999 — Fetching thread…'"
    );

    // 2. Release hold -> transitions to Resolved inline PostCard with ↳ /v/#999, /v/#888 pill, body, and >>1002 backlink!
    rig.hold_fetches.store(false, Ordering::SeqCst);
    let mut out_resolved = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..80 {
        if contains_rendered_substr(&out_resolved, "recovered cross-board reply body") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out_resolved = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out_resolved, "↳ /v/#999"),
        "Resolved inline card must render ↳ /v/#999 header"
    );
    assert!(
        contains_rendered_substr(&out_resolved, "/v/#888"),
        "Resolved inline card must render clickable /v/#888 source thread pill"
    );
    assert!(
        contains_rendered_substr(&out_resolved, "recovered cross-board reply body"),
        "Resolved inline card must render target post body"
    );
    assert!(
        contains_rendered_substr(&out_resolved, ">>1002 (You)"),
        "Resolved inline /v/#999 card must render Replies: >>1002 (You) backlink from /v/ user_posts"
    );
    let has_exact_text = |output: &egui::FullOutput, exact: &str| -> bool {
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect_shape_texts(&clipped.shape, &mut texts);
        }
        texts.iter().any(|t| t == exact)
    };
    assert!(
        !has_exact_text(&out_resolved, "(You)"),
        "Host-board /g/#999 (You) must NEVER falsely mark cross-board inline /v/#999 card as (You)"
    );

    // 3. Focus #101 (idx 1), step `J` (`NavigateNextNested`) onto `[101, key_v_999]`, and press `c` (`TogglePostNesting`):
    //    recursively expands `>>888` OP and `>>1002` backlink inside the inline `/v/` card!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::PostFocused(1)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateNextNested),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::TogglePostNesting),
    );
    let mut out_recursive = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..5 {
        out_recursive = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out_recursive, "Archived /v/888 OP body")
            && contains_rendered_substr(&out_recursive, "backlink reply inside /v/888"),
        "Pressing `c` on focused inline cross-thread card must recursively expand its quotes & backlinks"
    );
    assert!(
        has_exact_text(&out_recursive, "(You)"),
        "True cross-board (You) post /v/#1002 must render (You) badge when expanded inline on /g/100"
    );

    // 3b. Expanding full media on inline cross-thread card `[101, key_v_999, key_v_1002]` whose `media_link`
    //     404s on the archive marks `archive_media_unavailable = true`, collapses expanded state, and renders
    //     `"[File unavailable on archive]"` on the compact inline card!
    let key_v_999_egui = encode_cross_thread_child_key("v", 999);
    let key_v_1002_egui = encode_cross_thread_child_key("v", 1002);
    let unavail_path = vec![101, key_v_999_egui, key_v_1002_egui];
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandMedia(unavail_path.clone())),
    );
    let mut out_unavail = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..60 {
        if contains_rendered_substr(&out_unavail, "[File unavailable on archive]") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out_unavail = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out_unavail, "[File unavailable on archive]"),
        "ChanEguiView compact inline cross-thread card must render [File unavailable on archive] after 404 media download"
    );
    let (is_still_exp, marked_unavail) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(main_tab_id))
        .map(|s| {
            let exp = s.media_expansion_mode_at_path(&unavail_path).is_expanded();
            let flag = s
                .cross_threads()
                .get(&("v".to_string(), 888))
                .and_then(|th| th.find_post(1002))
                .is_some_and(|p| p.archive_media_unavailable);
            (exp, flag)
        })
        .expect("tab session");
    assert!(
        marked_unavail && !is_still_exp,
        "Failed cross-thread media download must mark archive_media_unavailable=true and collapse nested path; got marked={marked_unavail}, expanded={is_still_exp}"
    );

    // 4. Quoting `#999` from inline `/v/#888` card while on `/g/100` inserts cross-board `>>>/v/999`!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuotePostInThread {
            board_code: "v".to_string(),
            thread_no: 888,
            post_no: 999,
        }),
    );
    let _ = shell.run_headless_frame(&ctx, frame_input());
    let draft_com = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(main_tab_id))
        .map(|s| s.draft().comment.clone())
        .expect("draft comment");
    assert!(
        draft_com.contains(">>>/v/999"),
        "Quoting cross-board inline post #999 into /g/100 Quick Reply must insert >>>/v/999, got {draft_com:?}"
    );

    // 5. Collapse #101 with `C` (`Shift+c`, root toggle), then press `C` again to bulk-expand all local & cross-thread quotes
    //    (including same-board `>>201` and missing `>>>/v/404999` Not-Found card), then dismiss Not-Found via `"✕"`!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::ToggleRootNesting),
    );
    let _ = shell.run_headless_frame(&ctx, frame_input());
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::ToggleRootNesting),
    );
    let mut out_bulk = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..80 {
        if contains_rendered_substr(&out_bulk, "live same-board cross reply body")
            && contains_rendered_substr(
                &out_bulk,
                "↳ /v/#404999 — Not found on remote site or external archives",
            )
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out_bulk = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out_bulk, "↳ /g/#201")
            && contains_rendered_substr(&out_bulk, "/g/#200")
            && contains_rendered_substr(&out_bulk, "live same-board cross reply body"),
        "Same-board cross-thread >>201 must render inline with ↳ /g/#201 and /g/#200 pill"
    );
    assert!(
        contains_rendered_substr(
            &out_bulk,
            "↳ /v/#404999 — Not found on remote site or external archives"
        ),
        "Missing cross-thread quote must render dismissible Not-Found card"
    );

    let key_v_404999 = encode_cross_thread_child_key("v", 404999);
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![101],
            target: QuoteTarget::Local(key_v_404999),
        }),
    );
    let out_dismissed = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        !contains_rendered_substr(
            &out_dismissed,
            "↳ /v/#404999 — Not found on remote site or external archives"
        ),
        "Clicking ✕ on Not-Found card must dismiss it"
    );

    // 6. Right-clicking same-board cross-thread `>>201` on #101 (`QuoteRightClickedAt`) opens `/g/200` tab scrolled to #201!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuoteRightClickedAt {
            path: vec![101],
            target: QuoteTarget::Local(201),
        }),
    );
    let _ = shell.run_headless_frame(&ctx, frame_input());
    let opened_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("opened tab id");
    assert_ne!(opened_tab_id, main_tab_id);
    let opened_route = shell
        .focused_tree()
        .and_then(|t| t.nodes.get(&opened_tab_id))
        .and_then(|n| n.kind.as_view())
        .and_then(|pr| pr.typed::<ChanRoute>())
        .expect("opened ChanRoute");
    assert!(
        matches!(opened_route, ChanRoute::Thread { board_code, thread_no: 200, .. } if board_code == "g"),
        "Right-clicking >>201 cross-thread quote must open /g/200 tab, got {opened_route:?}"
    );
}

#[cfg(feature = "iced")]
#[tokio::test]
async fn test_iced_cross_thread_inline_cards_loading_resolved_pill_recursive_qr_notfound_and_right_click() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_iced::scroll_ops::find_bounds;
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::core::tasks::resolve_and_fetch_cross_quote;
    use scry_plugin_chan::gui::components::thread_view::post_path_card_id;
    use scry_plugin_chan::model::api::{RequestPriority, Thread};
    use scry_plugin_chan::model::api::post::{
        QuoteTarget, encode_cross_thread_child_key, parse_quote_target,
    };
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::CrossQuoteState;
    use scry_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt, TabKind};
    use scry_plugin_chan::Message;

    async fn resolve_pending_cross_quotes(app: &mut common::TestApp, tab_id: u64) {
        let pending: Vec<(u64, String, Option<u64>, u64)> = app
            .tab(tab_id)
            .cross_quote_states()
            .iter()
            .filter_map(|(&ck, st)| match st {
                CrossQuoteState::Loading {
                    board_code,
                    thread_no,
                    post_key,
                } => Some((ck, board_code.clone(), *thread_no, *post_key)),
                _ => None,
            })
            .collect();
        let scoped = app.chan().repo.scoped(app.is_tab_private(tab_id));
        for (ck, b, t_opt, pk) in pending {
            let msgs = resolve_and_fetch_cross_quote(
                scoped.clone(),
                tab_id,
                ck,
                b,
                t_opt,
                pk,
                None,
                false,
                RequestPriority::Interactive,
            )
            .collect_all()
            .await;
            for m in msgs {
                let _ = app.send(m);
            }
        }
    }

    let rig = spawn_cross_thread_ui_rig();
    let mut app = common::create_test_app();
    let _ = app.set_focused_sidebar_visible(false);

    {
        let chan = app.chan_mut();
        chan.settings.enforce_rate_limits = false;
        chan.settings.set_default_site_config(ChanSite::custom(
            "loopback",
            &rig.chan_base,
            &rig.chan_base,
            &rig.chan_base,
        ));
        chan.settings.external_archives = vec![loopback_b4k_provider(&rig.archive_base)];
        chan.settings_state.sync_from_settings(&chan.settings);
        chan.rebuild_repo_transport();
        chan.repo
            .maintenance()
            .archive()
            .record_user_post("g", 900, 999, "pw");
        let _ = chan.repo.scoped(false).record_user_post_in_ram("g", 999, "pw");
        chan.repo
            .maintenance()
            .archive()
            .record_user_post("v", 888, 1002, "pw");
        let _ = chan.repo.scoped(false).record_user_post_in_ram("v", 1002, "pw");
    }

    let tab_id = app.add_tab(
        None,
        "/g/ - #100",
        TabKind::thread("g", 100, "Main /g/100", "loopback"),
    );
    let _ = app.select_tab(tab_id);

    let t100: Thread = serde_json::from_str(
        r##"{"posts":[
            {"no":100,"resto":0,"time":1710000000,"sub":"Main /g/100","com":"OP of /g/100"},
            {"no":101,"resto":100,"time":1710000010,"com":"<a href=\"#p100\" class=\"quotelink\">&gt;&gt;100</a> <a href=\"/g/thread/200#p201\" class=\"quotelink\">&gt;&gt;201</a> <span class=\"deadlink\">&gt;&gt;&gt;/v/999</span> <span class=\"deadlink\">&gt;&gt;&gt;/v/404999</span>"}
        ]}"##,
    )
    .expect("parse t100");
    let _ = app.send_thread_loaded(tab_id, Ok(t100));
    {
        let st = app.tab_mut(tab_id);
        st.set_viewport_size(1280.0, 960.0);
    }

    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("tiny-skia headless renderer");
    let win_size = Size::new(1280.0, 960.0);
    let viewport = Rectangle::with_size(win_size);

    let nested_card_mounted = |app: &common::TestApp, path: &[u64]| -> bool {
        let mut root = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        let tree_size = tree.size;
        let mut finder = find_bounds(post_path_card_id(path));
        root.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut finder),
        );
        matches!(
            finder.finish(),
            iced::advanced::widget::operation::Outcome::Some(Some(_))
        )
    };

    // 1. Left-click deadlink `>>>/v/999`: immediately mounts Loading card at `[101, key_v_999]`,
    //    then when async task completes, transitions to Resolved inline PostCard!
    let key_v_999 = encode_cross_thread_child_key("v", 999);
    let _ = app.send(Message::PostStream(PostStreamMessage::QuoteLeftClicked {
        path: vec![101],
        target: parse_quote_target(">>>/v/999").expect("parse >>>/v/999"),
    }));
    assert!(
        matches!(
            app.tab(tab_id).cross_quote_states().get(&key_v_999),
            Some(CrossQuoteState::Loading { .. })
        ),
        "CrossQuoteState must start in Loading"
    );
    assert!(
        nested_card_mounted(&app, &[101, key_v_999]),
        "ChanIcedView must mount Loading card widget with post_path_card_id(&[101, key_v_999])"
    );

    resolve_pending_cross_quotes(&mut app, tab_id).await;
    assert_eq!(
        app.tab(tab_id).cross_quote_states().get(&key_v_999),
        Some(&CrossQuoteState::Resolved {
            board_code: "v".to_string(),
            thread_no: 888,
            post_key: 999,
        })
    );
    assert!(
        nested_card_mounted(&app, &[101, key_v_999]),
        "ChanIcedView must mount Resolved inline PostCard at &[101, key_v_999]"
    );

    let iced_has_exact_text = |app: &common::TestApp, exact: &str| -> bool {
        struct ExactTextOp {
            exact: String,
            found: bool,
        }
        impl Operation<bool> for ExactTextOp {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<bool>)) {
                operate(self);
            }
            fn text(
                &mut self,
                _id: Option<&iced::widget::Id>,
                _bounds: Rectangle,
                text: &mut dyn iced::advanced::widget::operation::Text,
            ) {
                if *text.text() == self.exact {
                    self.found = true;
                }
            }
            fn finish(&self) -> iced::advanced::widget::operation::Outcome<bool> {
                iced::advanced::widget::operation::Outcome::Some(self.found)
            }
        }
        let mut root = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        let sz = tree.size;
        let mut op = ExactTextOp {
            exact: exact.to_string(),
            found: false,
        };
        root.operate(
            &mut tree,
            Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        matches!(
            op.finish(),
            iced::advanced::widget::operation::Outcome::Some(true)
        )
    };
    assert!(
        !iced_has_exact_text(&app, "(You)"),
        "ChanIcedView: host-board /g/#999 (You) must NEVER falsely mark cross-board /v/#999 as (You)"
    );
    assert!(
        iced_has_exact_text(&app, ">>1002 (You)"),
        "ChanIcedView: inline /v/#999 must highlight >>1002 (You) backlink from /v/ user_posts"
    );

    // 2. Focus #101 (idx 1), step `J` onto `[101, key_v_999]`, and press `c` (`TogglePostNesting`):
    //    mounts deeper recursive cross-board cards `[101, key_v_999, key_v_888]` and `[101, key_v_999, key_v_1002]`!
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(1)));
    let _ = app.cmd(ChanCommand::NavigateNextNested);
    assert_eq!(
        app.tab(tab_id).focused_nested_path(),
        Some(&[101, key_v_999][..])
    );
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    resolve_pending_cross_quotes(&mut app, tab_id).await;

    let key_v_888 = encode_cross_thread_child_key("v", 888);
    let key_v_1002 = encode_cross_thread_child_key("v", 1002);
    assert!(
        nested_card_mounted(&app, &[101, key_v_999, key_v_888])
            && nested_card_mounted(&app, &[101, key_v_999, key_v_1002]),
        "ChanIcedView must mount recursive cross-thread child PostCards under &[101, key_v_999]"
    );
    assert!(
        iced_has_exact_text(&app, "(You)"),
        "ChanIcedView: true cross-board (You) post /v/#1002 must render (You) badge when expanded inline"
    );

    // 2b. Expanding full media on inline cross-thread card `[101, key_v_999, key_v_1002]` whose `media_link`
    //     404s marks `archive_media_unavailable = true`, collapses nested media path, and renders
    //     `"[File unavailable on archive]"` in ChanIcedView!
    let iced_unavail_path = vec![101, key_v_999, key_v_1002];
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        iced_unavail_path.clone(),
    )));
    let p_1002 = app
        .tab(tab_id)
        .cross_threads()
        .get(&("v".to_string(), 888))
        .and_then(|th| th.find_post(1002))
        .cloned()
        .expect("post 1002 in cross_threads");
    let (dl_pno, dl_res) = app
        .chan()
        .repo
        .scoped(false)
        .download_thread_post_original("v".to_string(), 888, 1_710_000_000, p_1002)
        .await;
    assert!(dl_res.is_err(), "expected 404 media_link download to fail");
    let _ = app.send(Message::OriginalMediaDownloaded {
        tab_id,
        post_no: dl_pno,
        result: dl_res,
    });
    assert!(
        !app.tab(tab_id)
            .media_expansion_mode_at_path(&iced_unavail_path)
            .is_expanded(),
        "ChanIcedView must collapse nested cross-thread media path on download failure"
    );
    assert!(
        app.tab(tab_id)
            .cross_threads()
            .get(&("v".to_string(), 888))
            .and_then(|th| th.find_post(1002))
            .is_some_and(|p| p.archive_media_unavailable),
        "Cross-thread post 1002 must be marked archive_media_unavailable=true"
    );
    let iced_contains_text = |app: &common::TestApp, needle: &str| -> bool {
        struct TextSearchOp {
            needle: String,
            found: bool,
        }
        impl Operation<bool> for TextSearchOp {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<bool>)) {
                operate(self);
            }
            fn text(
                &mut self,
                _id: Option<&iced::widget::Id>,
                _bounds: Rectangle,
                text: &mut dyn iced::advanced::widget::operation::Text,
            ) {
                if text.text().contains(&self.needle) {
                    self.found = true;
                }
            }
            fn finish(&self) -> iced::advanced::widget::operation::Outcome<bool> {
                iced::advanced::widget::operation::Outcome::Some(self.found)
            }
        }
        let mut root = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        let sz = tree.size;
        let mut op = TextSearchOp {
            needle: needle.to_string(),
            found: false,
        };
        root.operate(
            &mut tree,
            Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        matches!(
            op.finish(),
            iced::advanced::widget::operation::Outcome::Some(true)
        )
    };
    assert!(
        iced_contains_text(&app, "[File unavailable on archive]"),
        "ChanIcedView compact inline cross-thread card must render [File unavailable on archive]"
    );

    // 3. Quoting `#999` from inline `/v/#888` card inserts `>>>/v/999` into `/g/100` Quick Reply!
    let _ = app.send(Message::PostStream(PostStreamMessage::QuotePostInThread {
        board_code: "v".to_string(),
        thread_no: 888,
        post_no: 999,
    }));
    assert!(
        app.tab(tab_id).draft().comment.contains(">>>/v/999"),
        "Quoting cross-board post #999 must insert >>>/v/999"
    );

    // 4. Bulk `C` (`ToggleRootNesting`, root toggle) mounts Not-Found card at `[101, key_v_404999]` and `"✕"` dismisses it!
    let _ = app.cmd(ChanCommand::ToggleRootNesting);
    let _ = app.cmd(ChanCommand::ToggleRootNesting);
    resolve_pending_cross_quotes(&mut app, tab_id).await;

    let key_v_404999 = encode_cross_thread_child_key("v", 404999);
    assert!(
        nested_card_mounted(&app, &[101, key_v_404999]),
        "ChanIcedView must mount Not-Found card at &[101, key_v_404999]"
    );
    let _ = app.send(Message::PostStream(PostStreamMessage::QuoteLeftClicked {
        path: vec![101],
        target: QuoteTarget::Local(key_v_404999),
    }));
    assert!(
        !nested_card_mounted(&app, &[101, key_v_404999]),
        "Clicking ✕ on Not-Found card must unmount it in ChanIcedView"
    );

    // 5. Right-click same-board cross-thread `>>201` on #101 (`QuoteRightClickedAt`) opens `/g/200` tab scrolled to #201!
    let _ = app.send(Message::PostStream(
        PostStreamMessage::QuoteRightClickedAt {
            path: vec![101],
            target: QuoteTarget::Local(201),
        },
    ));
    app.settle_tasks_async().await;

    let active_id = app.tree().get_active_tab().expect("active tab").id;
    assert_ne!(active_id, tab_id);
    assert!(
        matches!(app.active_chan_route(), Some(ChanRoute::Thread { ref board_code, thread_no: 200, .. }) if board_code == "g")
    );
    // Because /g/200 was already archived during bulk `c`, TabActivated loaded it from ArchiveStore
    // and immediately resolved target post #201 (index 1)!
    assert_eq!(app.tab(active_id).focused_idx(), 1);
    assert_eq!(
        app.tab(active_id)
            .thread_data()
            .and_then(|t| t.posts.get(app.tab(active_id).focused_idx()))
            .map(|p| p.no),
        Some(201)
    );
}

}
