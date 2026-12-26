use std::sync::{Arc, Mutex};

use scry_core::MediaKey;
use scry_plugin_chan::cli::{CliArgs, CliCommand, CliExecutionOptions};
use scry_plugin_chan::model::api::endpoint::ChanSite;
use scry_plugin_chan::model::api::external_archive::{
    ExternalArchiveKind, ExternalArchiveProvider,
};
use scry_plugin_chan::model::api::post::{Post, encode_archive_subpost_key};
use scry_plugin_chan::model::api::RequestPriority;
use scry_plugin_chan::model::archive_store::{VALID_1X1_GIF, VALID_1X1_JPEG, VALID_1X1_PNG};
use scry_plugin_chan::model::cookie_store::ChanCookieStore;
use scry_plugin_chan::model::repository::{ChanRepository, CrossQuoteFetchOutcome};
use scry_plugin_chan::model::settings::{AppSettings, TestSandbox};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn read_http_head(stream: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 512];
    loop {
        match stream.read(&mut chunk).await {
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
    String::from_utf8_lossy(&buf).into_owned()
}

#[derive(Default)]
struct LoopbackState {
    thread_200_stage: u8,
    received_cookies: Vec<(String, Option<String>)>,
}

async fn spawn_repo_loopback(
    state: Arc<Mutex<LoopbackState>>,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base_url = format!("http://{}", listener.local_addr().expect("addr"));
    let handle = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let st = Arc::clone(&state);
            tokio::spawn(async move {
                let req = read_http_head(&mut sock).await;
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let cookie_hdr = req.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("cookie")
                        .then(|| v.trim().to_string())
                });
                let stage = {
                    let mut g = st.lock().expect("lock");
                    g.received_cookies.push((path.clone(), cookie_hdr));
                    g.thread_200_stage
                };

                if path.ends_with("s.jpg") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_JPEG.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(VALID_1X1_JPEG).await;
                    return;
                }
                if path.ends_with(".png") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_PNG.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(VALID_1X1_PNG).await;
                    return;
                }
                if path.ends_with(".gif") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_GIF.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(VALID_1X1_GIF).await;
                    return;
                }

                let json_opt: Option<String> = match path.as_str() {
                    "/g/thread/100.json" => Some(
                        r#"{"posts":[
                            {"no":100,"resto":0,"time":1710000000,"name":"Anonymous","sub":"Repo 100","com":"OP 100","country":"US","tim":1710000000111,"ext":".png","fsize":512,"w":64,"h":64,"tn_w":32,"tn_h":32},
                            {"no":101,"resto":100,"time":1710000010,"name":"Anonymous","com":"&gt;&gt;100 Reply 101"}
                        ]}"#
                        .to_string(),
                    ),
                    "/g/1.json" => Some(
                        r#"{"threads":[{"posts":[
                            {"no":100,"resto":0,"time":1710000000,"name":"Anonymous","sub":"Repo 100","com":"OP 100","tim":1710000000111,"ext":".png","fsize":512,"w":64,"h":64,"tn_w":32,"tn_h":32}
                        ]}]}"#
                        .to_string(),
                    ),
                    "/g/catalog.json" => Some(
                        r#"[{"page":1,"threads":[
                            {"no":100,"time":1710000000,"name":"Anonymous","sub":"Repo 100","com":"OP 100","tim":1710000000111,"ext":".png","replies":1,"images":1}
                        ]}]"#
                        .to_string(),
                    ),
                    "/g/thread/200.json" => match stage {
                        0 => Some(
                            r#"{"posts":[
                                {"no":200,"resto":0,"time":1710000200,"name":"Anonymous","sub":"Unified 200","com":"OP 200","tim":1710000200111,"ext":".png","fsize":512,"w":64,"h":64,"tn_w":32,"tn_h":32},
                                {"no":201,"resto":200,"time":1710000210,"name":"Anonymous","com":"Soon-to-be ghost 201"}
                            ]}"#
                            .to_string(),
                        ),
                        1 => Some(
                            r#"{"posts":[
                                {"no":200,"resto":0,"time":1710000200,"name":"Anonymous","sub":"Unified 200","com":"OP 200","tim":1710000200111,"ext":".png","fsize":512,"w":64,"h":64,"tn_w":32,"tn_h":32},
                                {"no":202,"resto":200,"time":1710000220,"name":"Anonymous","com":"Live reply 202"}
                            ]}"#
                            .to_string(),
                        ),
                        _ => None,
                    },
                    p if p.starts_with("/_/api/chan/post/") && p.contains("num=203") => Some(
                        r#"{"num":"203","subnum":"0","thread_num":"200","op":"0","timestamp":1710000230,"name":"Anonymous","comment_processed":"&gt;&gt;200 Tail 203"}"#
                            .to_string(),
                    ),
                    p if p.starts_with("/_/api/chan/thread/") && p.contains("num=200") => Some(
                        format!(
                            r#"{{"200":{{"op":{{"num":"200","subnum":"0","thread_num":"200","op":"1","timestamp":1710000200,"title":"Unified 200","name":"Anonymous","comment_processed":"OP 200","media":{{"media_orig":"1710000200111.png","preview_orig":"1710000200111s.jpg","media_link":"{base}/arch/1710000200111.png","thumb_link":"{base}/arch/1710000200111s.jpg","media_w":"64","media_h":"64","preview_w":"32","preview_h":"32","media_size":"512","media_filename":"op.png"}}}},"posts":{{"203":{{"num":"203","subnum":"0","thread_num":"200","op":"0","timestamp":1710000230,"name":"Anonymous","comment_processed":"&gt;&gt;200 Tail 203"}},"203,1":{{"num":"203","subnum":"1","thread_num":"200","op":"0","timestamp":1710000235,"name":"GhostPoster","comment_processed":"Archive subpost on 203"}}}}}}}}"#,
                            base = "http://127.0.0.1"
                        ),
                    ),
                    _ => None,
                };

                if let Some(body) = json_opt {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: srv_seen=1; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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
    (base_url, handle)
}

#[tokio::test]
async fn test_chan_repository_scoped_privacy_isolation_peek_media_and_cookie_policy() {
    let state = Arc::new(Mutex::new(LoopbackState::default()));
    let (base_url, _server) = spawn_repo_loopback(Arc::clone(&state)).await;
    let sandbox = TestSandbox::new("chan_repo_scoped_privacy");
    let storage_dir = sandbox.join("storage");
    let host_key = base_url.trim_start_matches("http://").to_string();

    let mut settings = AppSettings {
        storage_directory: storage_dir.clone(),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
            ChanSite::custom("loopback", &base_url, &base_url, &base_url),
        ),
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        archive_api_min_interval_ms: 0,
        ..Default::default()
    };
    settings.external_archives = vec![ExternalArchiveProvider {
        id: "loopback_arch".to_string(),
        name: "LoopbackArch".to_string(),
        kind: ExternalArchiveKind::FoolFuuka,
        domain: host_key.clone(),
        base_url: base_url.clone(),
        boards: vec!["g".to_string()],
        files: vec!["g".to_string()],
        enabled: true,
        min_interval_ms_override: Some(0),
    }];

    let cookies = ChanCookieStore::in_memory();
    cookies.sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
    cookies.import_for_domain("cf_clearance=cf_tok; 4chan_pass=acct_tok", Some(&host_key));

    let repo = ChanRepository::from_settings(&settings, cookies.shared().clone(), false);
    repo.set_use_account_cookies_in_private_tabs(false);

    let op_post = Post {
        no: 100,
        time: 1_710_000_000,
        tim: Some(1_710_000_000_111),
        ext: Some(".png".to_string()),
        country: Some("US".to_string()),
        ..Default::default()
    };

    // 1. Private scope (`repo.scoped(true)`): zero disk/SQLite writes, ephemeral media, AccessCookie policy
    let priv_scope = repo.scoped(true);
    let priv_prep = priv_scope
        .fetch_thread_prepared("g", 100, None, RequestPriority::Interactive)
        .await
        .expect("private thread fetch");
    assert!(priv_prep.thread.is_index_warmed());
    assert!(
        priv_prep.board_you_posts.is_none(),
        "Private scope must never query or return SQLite (You) posts"
    );
    let (_, orig_res) = priv_scope
        .download_thread_post_original("g".to_string(), 100, 1_710_000_000, op_post.clone())
        .await;
    let priv_orig_key = orig_res.expect("private original media");
    assert!(matches!(priv_orig_key, MediaKey::Ephemeral(_)));

    // Wait briefly for spawned private thumbnail + flag background tasks
    let us_flag_ref = scry_plugin_chan::model::api::post::MediaRef::flag(None, "US");
    for _ in 0..40 {
        if repo
            .peek_media(true, &op_post.thread_thumb_ref("g", 100))
            .is_some()
            && repo.peek_media(true, &us_flag_ref).is_some()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    assert!(matches!(
        repo.peek_media(true, &op_post.thread_thumb_ref("g", 100)),
        Some(MediaKey::Ephemeral(_))
    ));
    assert_eq!(
        repo.peek_media(true, &op_post.thread_original_ref("g", 100)),
        Some(priv_orig_key)
    );
    assert!(
        repo.peek_media(false, &op_post.thread_original_ref("g", 100))
            .is_none(),
        "Private ephemeral media must never be visible to public scope"
    );
    assert!(
        !storage_dir.exists(),
        "Private scope must write zero files, folders, or SQLite DBs to storage_directory"
    );
    assert!(
        !repo.has_public_cross_thread("g", 100),
        "Private scope must never populate shared public cross-thread cache"
    );

    // Check Cookie header sent in private scope: cf_clearance sent, 4chan_pass withheld!
    {
        let g = state.lock().expect("lock");
        let thread_cookie = g
            .received_cookies
            .iter()
            .find(|(p, _)| p == "/g/thread/100.json")
            .and_then(|(_, c)| c.clone())
            .unwrap_or_default();
        assert!(thread_cookie.contains("cf_clearance=cf_tok"));
        assert!(
            !thread_cookie.contains("4chan_pass=acct_tok"),
            "Account cookie must be withheld in PrivateTab when use_account_cookies_in_private_tabs is false"
        );
    }

    // 2. Public scope (`repo.scoped(false)`): persists to ArchiveStore, warms zero-syscall peek_media, tracks (You)
    let pub_scope = repo.scoped(false);
    let _ = pub_scope.record_user_post_in_ram("g", 100, "secret_pw");
    pub_scope
        .persist_user_post("g".to_string(), 100, 100, Some("secret_pw".to_string()))
        .await;
    let pub_prep = pub_scope
        .fetch_thread_prepared("g", 100, None, RequestPriority::Interactive)
        .await
        .expect("public thread fetch");
    assert!(pub_prep.thread.is_index_warmed());
    assert_eq!(
        pub_prep
            .board_you_posts
            .as_ref()
            .and_then(|m| m.get(&100))
            .map(String::as_str),
        Some("secret_pw")
    );
    assert!(repo.has_public_cross_thread("g", 100));
    assert_eq!(repo.lookup_public_post_thread_no("g", 101), Some(100));

    let (_, pub_orig_res) = pub_scope
        .download_thread_post_original("g".to_string(), 100, 1_710_000_000, op_post.clone())
        .await;
    let pub_orig_key = pub_orig_res.expect("public original media");
    let disk_path = pub_orig_key.as_disk_path().expect("disk MediaKey").to_path_buf();
    assert!(disk_path.exists());

    // Zero-syscall proof: remove `disk_path` directly via std::fs::remove_file without notifying ArchiveStore;
    // `repo.peek_media(false, ...)` MUST still return `Some(MediaKey::Disk(disk_path))` from in-memory cache!
    std::fs::remove_file(&disk_path).expect("unlink behind ArchiveStore back");
    assert_eq!(
        repo.peek_media(false, &op_post.thread_original_ref("g", 100)),
        Some(MediaKey::Disk(disk_path)),
        "peek_media must resolve strictly from in-memory validated cache with zero filesystem syscalls"
    );
}

#[tokio::test]
async fn test_chan_repository_unified_thread_and_cross_quote_pipeline_with_404_archive_and_maintenance()
 {
    let state = Arc::new(Mutex::new(LoopbackState::default()));
    let (base_url, _server) = spawn_repo_loopback(Arc::clone(&state)).await;
    let sandbox = TestSandbox::new("chan_repo_unified_404_and_maint");
    let storage_dir = sandbox.join("storage");
    let host_key = base_url.trim_start_matches("http://").to_string();

    let settings = AppSettings {
        storage_directory: storage_dir.clone(),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
            ChanSite::custom("loopback", &base_url, &base_url, &base_url),
        ),
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        archive_api_min_interval_ms: 0,
        external_archives: vec![ExternalArchiveProvider {
            id: "loopback_arch".to_string(),
            name: "LoopbackArch".to_string(),
            kind: ExternalArchiveKind::FoolFuuka,
            domain: host_key,
            base_url: base_url.clone(),
            boards: vec!["g".to_string()],
            files: vec!["g".to_string()],
            enabled: true,
            min_interval_ms_override: Some(0),
        }],
        archive_override: scry_core::PluginArchiveOverride {
            inherit_global: false,
            settings: scry_core::ArchiveSettings {
                retention_policy: scry_core::RetentionPolicy::ArchiveEverything,
                ..Default::default()
            },
        },
        ..Default::default()
    };

    let cookies = ChanCookieStore::in_memory();
    cookies.sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
    let repo = ChanRepository::from_settings(&settings, cookies.shared().clone(), false);
    let pub_scope = repo.scoped(false);

    // Stage 0: Initial live fetch of /g/200 (#200, #201)
    let t0 = pub_scope
        .fetch_thread_prepared("g", 200, None, RequestPriority::Interactive)
        .await
        .expect("stage 0 fetch");
    assert_eq!(t0.thread.posts.len(), 2);

    // Stage 1: #201 deleted on ChanSite, #202 added -> GhostPost #201 preserved!
    state.lock().expect("lock").thread_200_stage = 1;
    let t1 = pub_scope
        .fetch_thread_prepared("g", 200, Some(t0.thread), RequestPriority::Interactive)
        .await
        .expect("stage 1 fetch");
    assert_eq!(
        t1.thread.find_post(201).and_then(|p| p.deleted),
        Some(1),
        "Deleted post #201 must be preserved as a GhostPost"
    );
    assert!(t1.thread.find_post(202).is_some());

    // Stage 2: /g/200 404s on ChanSite while ExternalArchive has #203 + ArchiveSubpost 203,1!
    // Cross-quote fetch for unknown-thread post #203 resolves thread #200 via FoolFuuka post API,
    // runs unified warm-404 ExternalArchive merge, preserves GhostPost #201 + live #202 + #203 + subpost 203,1!
    state.lock().expect("lock").thread_200_stage = 2;
    let (_, outcome) = pub_scope
        .resolve_and_fetch_cross_quote_prepared(
            "g",
            None,
            203,
            None,
            true,
            RequestPriority::Interactive,
        )
        .await;
    match outcome {
        CrossQuoteFetchOutcome::Resolved {
            thread_no, thread, ..
        } => {
            assert_eq!(thread_no, 200);
            assert!(thread.is_index_warmed());
            assert!(thread.is_dead() && thread.external_archive_synced);
            assert_eq!(thread.find_post(201).and_then(|p| p.deleted), Some(1));
            assert!(thread.find_post(202).is_some());
            assert!(thread.find_post(203).is_some());
            assert!(thread.find_post(encode_archive_subpost_key(203, 1)).is_some());
        }
        other => panic!("expected Resolved cross-quote, got {other:?}"),
    }

    // CLI / MaintenanceRepo parity: download /g/100, rescan, rebuild-db, delete_thread
    let dl_summary = scry_plugin_chan::cli::run_cli_download_with_options(
        CliArgs {
            command: Some(CliCommand::Download {
                target: "/g/100".to_string(),
            }),
            config_file: None,
            directory: None,
            private: false,
        },
        Some(settings.clone()),
        &CliExecutionOptions {
            is_sandboxed: true,
            ..Default::default()
        },
    )
    .await
    .expect("CLI download via MaintenanceRepo");
    assert_eq!(dl_summary.thread_no, 100);
    assert_eq!(dl_summary.originals_downloaded, 1);

    let maint = repo.maintenance();
    let scan_report = maint.rescan_archive(true).expect("clean rebuild-db");
    assert_eq!(scan_report.threads_found, 2);

    maint.delete_thread("g", 200);
    assert!(
        !repo.has_public_cross_thread("g", 200),
        "MaintenanceRepo::delete_thread must also evict deleted thread from PublicRepoCaches"
    );
    let (remaining, _) = maint
        .list_indexed_threads(Some("g"), None, None)
        .expect("list after delete");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].thread_no, 100);
}

#[tokio::test]
async fn test_chan_core_two_phase_offthread_cached_disk_then_remote_synced_across_views() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use scry_core::{
        KeyModifiers, ShellSettings, ShellTabKind, Size2D, TabModifyOp, WindowGeometry,
    };
    use scry_plugin_chan::core::{CHAN_PLUGIN_ID, ChanCore};
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::tab::ChanRoute;
    use scry_runtime::{
        MediaStore, PluginUpdateContext, RuntimeRouter, RuntimeWindowId, ShellProfile,
        ShellWorkspace,
    };

    let gate_open = Arc::new(AtomicBool::new(false));
    let gate_notify = Arc::new(tokio::sync::Notify::new());
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base_url = format!("http://{}", listener.local_addr().expect("addr"));
    {
        let gate_open = Arc::clone(&gate_open);
        let gate_notify = Arc::clone(&gate_notify);
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let gate_open = Arc::clone(&gate_open);
                let gate_notify = Arc::clone(&gate_notify);
                tokio::spawn(async move {
                    let req = read_http_head(&mut sock).await;
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    while !gate_open.load(Ordering::Acquire) {
                        gate_notify.notified().await;
                    }
                    let body_opt = match path.as_str() {
                        "/g/thread/100.json" => Some(
                            r#"{"posts":[
                                {"no":100,"resto":0,"time":1710000000,"name":"Anonymous","sub":"Disk->Remote 100","com":"OP 100"},
                                {"no":101,"resto":100,"time":1710000010,"name":"Anonymous","com":"&gt;&gt;100 Remote reply 101"}
                            ]}"#,
                        ),
                        "/g/thread/200.json" => Some(
                            r#"{"posts":[
                                {"no":200,"resto":0,"time":1710000200,"name":"Anonymous","sub":"Child 200","com":"OP 200"},
                                {"no":201,"resto":200,"time":1710000210,"name":"Anonymous","com":"Remote child reply 201"}
                            ]}"#,
                        ),
                        "/g/1.json" => Some(
                            r#"{"threads":[
                                {"posts":[{"no":100,"resto":0,"time":1710000000,"name":"Anonymous","sub":"Disk->Remote 100","com":"OP 100"}]},
                                {"posts":[{"no":105,"resto":0,"time":1710000050,"name":"Anonymous","sub":"Remote 105","com":"OP 105"}]}
                            ]}"#,
                        ),
                        "/g/catalog.json" => Some(
                            r#"[{"page":1,"threads":[
                                {"no":100,"time":1710000000,"name":"Anonymous","sub":"Disk->Remote 100","com":"OP 100","replies":1,"images":0},
                                {"no":105,"time":1710000050,"name":"Anonymous","sub":"Remote 105","com":"OP 105","replies":0,"images":0}
                            ]}]"#,
                        ),
                        _ => None,
                    };
                    if let Some(body) = body_opt {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else {
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                    }
                });
            }
        });
    }

    let sandbox = TestSandbox::new("chan_core_two_phase_disk_then_remote");
    let profile = ShellProfile::sandboxed("scry-chan-test", "scry-chan", true, &sandbox);
    let shell_settings = ShellSettings::default();
    let chan_settings = AppSettings {
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
            ChanSite::custom("loopback", &base_url, &base_url, &base_url),
        ),
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        archive_api_min_interval_ms: 0,
        ..Default::default()
    };
    let mut router = RuntimeRouter::new().with_plugin(ChanCore::with_settings(chan_settings));
    let _ = router.init_all(&profile, &shell_settings);

    // Seed disk cache BEFORE opening any tabs while the remote HTTP gate is CLOSED!
    let storage_dir = router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .settings
        .storage_directory
        .clone();
    let seed_store = ArchiveStore::new(&storage_dir);
    seed_store
        .save_thread(
            "g",
            100,
            &Thread::new(vec![Post {
                no: 100,
                resto: 0,
                time: 1_710_000_000,
                name: "Anonymous".to_string(),
                sub: Some("Disk->Remote 100".to_string()),
                com: Some("OP 100".to_string()),
                ..Default::default()
            }]),
        )
        .expect("seed /g/100");
    seed_store
        .save_thread(
            "g",
            200,
            &Thread::new(vec![Post {
                no: 200,
                resto: 0,
                time: 1_710_000_200,
                name: "Anonymous".to_string(),
                sub: Some("Child 200".to_string()),
                com: Some("OP 200".to_string()),
                ..Default::default()
            }]),
        )
        .expect("seed /g/200");
    seed_store.record_user_post("g", 100, 100, "pw100");
    seed_store.save_cached_file(
        "g",
        "index_page_1.json",
        r#"{"threads":[{"posts":[{"no":100,"resto":0,"time":1710000000,"name":"Anonymous","sub":"Disk->Remote 100","com":"OP 100"}]}]}"#,
    );
    seed_store.save_cached_file(
        "g",
        "catalog.json",
        r#"[{"page":1,"threads":[{"no":100,"time":1710000000,"name":"Anonymous","sub":"Disk->Remote 100","com":"OP 100","replies":0,"images":0}]}]"#,
    );

    let win_id = RuntimeWindowId::unique();
    let mut workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let blank_tree = scry_core::TabTree::new();
    let _ = workspace.open_window(
        win_id,
        blank_tree,
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        true,
    );

    // 1. Thread `/g/100`: zero sync UI-thread disk read -> Phase 1 CachedDisk (with gate CLOSED!) -> Phase 2 RemoteSynced
    let t_route = router
        .encode_route::<ChanCore>(
            CHAN_PLUGIN_ID,
            &ChanRoute::Thread {
                board_code: "g".to_string(),
                thread_no: 100,
                title: String::new(),
                site: "loopback".to_string(),
            },
        )
        .expect("encode thread");
    let t_fx = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #100".to_string(),
            kind: ShellTabKind::View(t_route),
            force_private: false,
            select: true,
        },
    );
    let t_tid = t_fx.affected_tab.expect("t_tid");
    let mut t_outs = router.reconcile(
        &workspace,
        &t_fx,
        KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );
    assert_eq!(t_outs.len(), 1);
    let t_out = t_outs.pop().expect("t_out").1;

    // Immediately after synchronous `reconcile`, `thread_data()` MUST be `None` (zero UI-thread disk read!)
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(t_tid))
            .and_then(|s| s.thread_data())
            .is_none(),
        "switch_to_tab_kind must NOT read cached thread.json synchronously on the UI thread"
    );
    assert!(!t_out.tasks.is_empty());

    // Pump Phase 1 while remote HTTP gate is STILL CLOSED (proves Phase 1 never blocks on network!)
    let phase1_msgs = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        t_out.tasks.collect_all(),
    )
    .await
    .expect("Phase 1 CachedDisk must complete off-thread without waiting on remote HTTP gate");
    assert_eq!(phase1_msgs.len(), 1);

    let ctx_t = PluginUpdateContext {
        active_tab: Some(t_tid),
        is_private: false,
        current_window: Some(win_id),
        window_size: Size2D::new(1280.0, 840.0),
        modifiers: KeyModifiers::EMPTY,
        ..Default::default()
    };
    let mut phase2_tasks = Vec::new();
    for m in phase1_msgs {
        let o = router.update_plugin(&workspace, ctx_t, &mut media, m);
        if !o.tasks.is_empty() {
            phase2_tasks.push(o.tasks);
        }
    }
    {
        let st = router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(t_tid))
            .expect("st after phase 1");
        let td = st.thread_data().expect("hydrated from CachedDisk");
        assert_eq!(td.posts.len(), 1);
        assert!(td.is_index_warmed());
        assert!(st.is_you_post(100));
        assert!(
            router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan").is_refreshing,
            "is_refreshing must stay true while Phase 2 RemoteSynced catch-up is in flight"
        );
    }
    assert!(
        !phase2_tasks.is_empty(),
        "Phase 1 CachedDisk on live loopback site must chain Phase 2 RemoteSynced catch-up task"
    );

    // Open remote gate and run Phase 2 RemoteSynced catch-up!
    gate_open.store(true, Ordering::Release);
    gate_notify.notify_waiters();
    for p2 in phase2_tasks {
        for m in p2.collect_all().await {
            let _ = router.update_plugin(&workspace, ctx_t, &mut media, m);
        }
    }
    {
        let st = router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(t_tid))
            .expect("st after phase 2");
        let td = st.thread_data().expect("remote synced");
        assert_eq!(td.posts.len(), 2, "Phase 2 RemoteSynced must merge post #101");
        assert!(!router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan").is_refreshing);
    }

    // 2. Close gate again and verify Board, Catalog, and Container ALSO perform zero sync disk reads
    //    and hydrate Phase 1 CachedDisk while the remote HTTP gate is closed!
    gate_open.store(false, Ordering::Release);

    // Board `/g/`
    let b_route = router
        .encode_route::<ChanCore>(
            CHAN_PLUGIN_ID,
            &ChanRoute::Board {
                board_code: "g".to_string(),
                page: 1,
                site: "loopback".to_string(),
            },
        )
        .expect("encode board");
    let b_fx = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - Board".to_string(),
            kind: ShellTabKind::View(b_route),
            force_private: false,
            select: true,
        },
    );
    let b_tid = b_fx.affected_tab.expect("b_tid");
    let b_out = router
        .reconcile(
            &workspace,
            &b_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .pop()
        .expect("b_out")
        .1;
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(b_tid))
            .and_then(|s| s.board_data())
            .is_none(),
        "Board activation must NOT synchronously read index_page_1.json on the UI thread"
    );
    let b_p1_msgs = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        b_out.tasks.collect_all(),
    )
    .await
    .expect("Board Phase 1 CachedDisk");
    let ctx_b = PluginUpdateContext {
        active_tab: Some(b_tid),
        ..ctx_t
    };
    let mut b_p2 = Vec::new();
    for m in b_p1_msgs {
        let o = router.update_plugin(&workspace, ctx_b, &mut media, m);
        if !o.tasks.is_empty() {
            b_p2.push(o.tasks);
        }
    }
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(b_tid))
            .and_then(|s| s.board_data())
            .map(|p| p.threads.len()),
        Some(1)
    );
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(b_tid))
            .and_then(|s| s.last_refreshed_unix())
            .is_some(),
        "Cached board index load must populate last_refreshed_unix from disk mtime"
    );
    assert!(
        b_p2.is_empty(),
        "Cached board index must NOT auto-refresh when auto_refresh_stale_boards_mins == 0"
    );

    // Catalog `/g/catalog`
    let c_route = router
        .encode_route::<ChanCore>(
            CHAN_PLUGIN_ID,
            &ChanRoute::Catalog {
                board_code: "g".to_string(),
                site: "loopback".to_string(),
            },
        )
        .expect("encode catalog");
    let c_fx = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - Catalog".to_string(),
            kind: ShellTabKind::View(c_route),
            force_private: false,
            select: true,
        },
    );
    let c_tid = c_fx.affected_tab.expect("c_tid");
    let c_out = router
        .reconcile(
            &workspace,
            &c_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .pop()
        .expect("c_out")
        .1;
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(c_tid))
            .and_then(|s| s.catalog_data())
            .is_none(),
        "Catalog activation must NOT synchronously read catalog.json on the UI thread"
    );
    let c_p1_msgs = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        c_out.tasks.collect_all(),
    )
    .await
    .expect("Catalog Phase 1 CachedDisk");
    let ctx_c = PluginUpdateContext {
        active_tab: Some(c_tid),
        ..ctx_t
    };
    let mut c_p2 = Vec::new();
    for m in c_p1_msgs {
        let o = router.update_plugin(&workspace, ctx_c, &mut media, m);
        if !o.tasks.is_empty() {
            c_p2.push(o.tasks);
        }
    }
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(c_tid))
            .and_then(|s| s.catalog_data())
            .map(|v| v.len()),
        Some(1)
    );
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(c_tid))
            .and_then(|s| s.last_refreshed_unix())
            .is_some(),
        "Cached catalog load must populate last_refreshed_unix from disk mtime"
    );
    assert!(
        c_p2.is_empty(),
        "Cached catalog must NOT auto-refresh when auto_refresh_stale_boards_mins == 0"
    );

    // Container with cold child `/g/200` on disk
    let cont_fx = workspace.modify_tab(
        win_id,
        TabModifyOp::AddContainer {
            parent_id: None,
            title: "Folder".to_string(),
            select: false,
        },
    );
    let cont_tid = cont_fx.affected_tab.expect("cont_tid");
    let child_route = router
        .encode_route::<ChanCore>(
            CHAN_PLUGIN_ID,
            &ChanRoute::Thread {
                board_code: "g".to_string(),
                thread_no: 200,
                title: String::new(),
                site: "loopback".to_string(),
            },
        )
        .expect("encode child 200");
    let _ = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: Some(cont_tid),
            title: "/g/ - #200".to_string(),
            kind: ShellTabKind::View(child_route),
            force_private: false,
            select: false,
        },
    );
    let sel_cont_fx = workspace.modify_tab(win_id, TabModifyOp::Select(cont_tid));
    let cont_out = router
        .reconcile(
            &workspace,
            &sel_cont_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .pop()
        .expect("cont_out")
        .1;
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(cont_tid))
            .is_none_or(|s| s.merged_posts().is_empty()),
        "Container activation must NOT synchronously read child thread.json on the UI thread"
    );
    let cont_p1_msgs = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        cont_out.tasks.collect_all(),
    )
    .await
    .expect("Container Phase 1 CachedDisk");
    let ctx_cont = PluginUpdateContext {
        active_tab: Some(cont_tid),
        ..ctx_t
    };
    let mut cont_p2 = Vec::new();
    for m in cont_p1_msgs {
        let o = router.update_plugin(&workspace, ctx_cont, &mut media, m);
        if !o.tasks.is_empty() {
            cont_p2.push(o.tasks);
        }
    }
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(cont_tid))
            .map(|s| s.merged_posts().len()),
        Some(1)
    );
    assert!(!cont_p2.is_empty());

    // Open gate and finish Container Phase 2 RemoteSynced catch-up, plus explicit manual
    // refresh on Board and Catalog (which stayed cached on open because auto_refresh_stale_boards_mins == 0).
    gate_open.store(true, Ordering::Release);
    gate_notify.notify_waiters();
    let b_ref_out = router.update_plugin(
        &workspace,
        ctx_b,
        &mut media,
        scry_runtime::RouterMessage::new(
            CHAN_PLUGIN_ID,
            scry_plugin_chan::core::Message::Board(scry_plugin_chan::core::BoardMessage::Refresh),
        ),
    );
    for m in b_ref_out.tasks.collect_all().await {
        let _ = router.update_plugin(&workspace, ctx_b, &mut media, m);
    }
    let c_ref_out = router.update_plugin(
        &workspace,
        ctx_c,
        &mut media,
        scry_runtime::RouterMessage::new(
            CHAN_PLUGIN_ID,
            scry_plugin_chan::core::Message::Catalog(
                scry_plugin_chan::core::CatalogMessage::Refresh,
            ),
        ),
    );
    for m in c_ref_out.tasks.collect_all().await {
        let _ = router.update_plugin(&workspace, ctx_c, &mut media, m);
    }
    for p2 in cont_p2 {
        for m in p2.collect_all().await {
            let _ = router.update_plugin(&workspace, ctx_cont, &mut media, m);
        }
    }
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(b_tid))
            .and_then(|s| s.board_data())
            .map(|p| p.threads.len()),
        Some(2)
    );
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(c_tid))
            .and_then(|s| s.catalog_data())
            .map(|v| v.len()),
        Some(2)
    );
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(cont_tid))
            .map(|s| s.merged_posts().len()),
        Some(2)
    );
}

#[tokio::test]
async fn test_restored_background_thread_tabs_detect_404_and_auto_update_without_switching_tabs() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use scry_core::{ShellCommand, ShellTabKind, TabTree};
    use scry_plugin_chan::core::{CHAN_PLUGIN_ID, ChanCore, Message};
    use scry_plugin_chan::model::api::post::Thread;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::tab::ChanRoute;
    use scry_runtime::{
        HostCapabilities, RouterMessage, RuntimeRouter, ShellAction, ShellBoot, ShellCore,
        ShellProfile,
    };

    let thread_400_is_404 = Arc::new(AtomicBool::new(false));
    let t400_flag = Arc::clone(&thread_400_is_404);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base_url = format!("http://{}", listener.local_addr().expect("addr"));
    let server = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let f400 = Arc::clone(&t400_flag);
            tokio::spawn(async move {
                let req = read_http_head(&mut sock).await;
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, body) = match path {
                    "/g/thread/100.json" => (
                        "200 OK",
                        r#"{"posts":[{"no":100,"resto":0,"time":1710000100,"name":"Anon","com":"Active live thread"}]}"#,
                    ),
                    "/g/thread/200.json" | "/g/thread/300.json" | "/g/thread/500.json" => {
                        ("404 Not Found", r#"{"error":"Not Found"}"#)
                    }
                    "/g/thread/400.json" => {
                        if f400.load(Ordering::Acquire) {
                            ("404 Not Found", r#"{"error":"Not Found"}"#)
                        } else {
                            (
                                "200 OK",
                                r#"{"posts":[{"no":400,"resto":0,"time":1710000400,"name":"Anon","com":"Initially live background thread"}]}"#,
                            )
                        }
                    }
                    _ => ("404 Not Found", r#"{"error":"Not Found"}"#),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let sandbox = TestSandbox::new("restored_bg_thread_tabs_detect_404");
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, sandbox.path());

    // Pre-write chan plugin config pointing to our loopback server (rate limits disabled for fast test)
    let plugin_ctx = profile.load_resolved_plugin_context(CHAN_PLUGIN_ID);
    let mut chan_settings = AppSettings::default();
    chan_settings.bind_default_storage_dir(plugin_ctx.default_data_subdir("storage"));
    chan_settings
        .set_default_site_config(ChanSite::custom("loopback", &base_url, &base_url, &base_url));
    chan_settings.external_archives.clear();
    chan_settings.enforce_rate_limits = false;
    chan_settings.auto_update_threads = true;
    chan_settings.auto_update_interval_secs = 10;
    std::fs::create_dir_all(plugin_ctx.config_file.parent().expect("parent")).expect("mkdir");
    std::fs::write(
        &plugin_ctx.config_file,
        serde_json::to_string_pretty(&chan_settings).expect("json"),
    )
    .expect("write chan.json");

    // Pre-seed thread 200 on disk as previously alive (Warm-404 on startup!), while 300 has no disk file (Cold-404 on startup!)
    let store = ArchiveStore::new(&chan_settings.storage_directory);
    store
        .save_thread(
            "g",
            200,
            &Thread::new(vec![Post {
                no: 200,
                resto: 0,
                time: 1_710_000_200,
                name: "Anon".to_string(),
                com: Some("Previously saved live thread".to_string()),
                ..Default::default()
            }]),
        )
        .expect("save thread 200");

    let mut router = RuntimeRouter::new();
    router.register_plugin(ChanCore::new());
    let make_thread_route = |r: &RuntimeRouter, no: u64| {
        r.encode_route::<ChanCore>(
            CHAN_PLUGIN_ID,
            &ChanRoute::Thread {
                board_code: "g".to_string(),
                thread_no: no,
                title: String::new(),
                site: "loopback".to_string(),
            },
        )
        .expect("encode thread route")
    };

    let mut init_tree = TabTree::new();
    let tab_100 = init_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        ShellTabKind::View(make_thread_route(&router, 100)),
    );
    let tab_200 = init_tree.add_tab(
        None,
        "/g/ - #200".to_string(),
        ShellTabKind::View(make_thread_route(&router, 200)),
    );
    let tab_300 = init_tree.add_tab(
        None,
        "/g/ - #300".to_string(),
        ShellTabKind::View(make_thread_route(&router, 300)),
    );
    let tab_400 = init_tree.add_tab(
        None,
        "/g/ - #400".to_string(),
        ShellTabKind::View(make_thread_route(&router, 400)),
    );
    init_tree.select_tab(tab_100);

    let (mut core, boot_fx) = ShellCore::boot(
        ShellBoot::new(profile, router)
            .with_capabilities(HostCapabilities::desktop())
            .with_initial_tree(init_tree),
    );
    core.set_settle_capture(true);
    // Queue boot_fx by dispatching a no-op settle after merging boot_fx via sandbox-style settle:
    for msg in {
        let (ready, futs) = boot_fx.plugin_tasks.into_parts();
        let mut msgs = ready;
        for f in futs {
            msgs.push(f.await);
        }
        msgs
    } {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let _ = core.settle().await;

    // Active tab remains 100 — we NEVER switched to 200, 300, or 400!
    assert_eq!(
        core.workspace().focused_window().and_then(|w| w.active_tab_id()),
        Some(tab_100)
    );
    assert_eq!(
        core.workspace().get_tab(tab_100).and_then(|n| n.badge.alert_label.as_deref()),
        None,
        "Live active tab 100 must not have 404 badge"
    );
    assert_eq!(
        core.workspace().get_tab(tab_200).and_then(|n| n.badge.alert_label.as_deref()),
        Some("404"),
        "Inactive restored Warm-404 tab 200 must show 404 badge without switching to the tab"
    );
    assert_eq!(
        core.workspace().get_tab(tab_300).and_then(|n| n.badge.alert_label.as_deref()),
        Some("404"),
        "Inactive restored Cold-404 tab 300 must show 404 badge without switching to the tab"
    );
    assert_eq!(
        core.workspace().get_tab(tab_400).and_then(|n| n.badge.alert_label.as_deref()),
        None,
        "Inactive restored live tab 400 must remain live initially"
    );

    // Scenario B: Tab 400 (still never clicked/focused!) 404s later and AutoUpdateTick fires!
    thread_400_is_404.store(true, Ordering::Release);
    if let Some((_, tabs)) = core.router_mut().plugin_with_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
        && let Some(st400) = tabs.get_mut(tab_400)
    {
        st400.set_last_refresh_at(Instant::now() - Duration::from_secs(30));
    }
    let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        CHAN_PLUGIN_ID,
        Message::AutoUpdateTick,
    )));
    let _ = core.settle().await;
    assert_eq!(
        core.workspace().get_tab(tab_400).and_then(|n| n.badge.alert_label.as_deref()),
        Some("404"),
        "Inactive tab 400 that 404s later must show 404 on AutoUpdateTick without switching tabs"
    );

    // Scenario C: Reopen a closed window containing an inactive 404'd thread tab 500 -> detects 404 without switching!
    let r500 = make_thread_route(core.router(), 500);
    let r100_b = make_thread_route(core.router(), 100);
    let _ = core.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::NewWindow,
    });
    let sec_wid = *core.workspace().window_ids().last().expect("sec wid");
    let ws_fx_500 = core.workspace_mut().modify_tab(
        sec_wid,
        scry_core::TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #500".to_string(),
            kind: ShellTabKind::View(r500),
            force_private: false,
            select: false,
        },
    );
    let _ = core.commit_workspace(ws_fx_500);
    let ws_fx_100 = core.workspace_mut().modify_tab(
        sec_wid,
        scry_core::TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #100".to_string(),
            kind: ShellTabKind::View(r100_b),
            force_private: false,
            select: true,
        },
    );
    let _ = core.commit_workspace(ws_fx_100);
    // Clear 500's tab state by closing sec_wid and pruning/reopening, or simply close sec_wid before settle and reopen!
    let _ = core.dispatch(ShellAction::CloseWindow(sec_wid));
    let _ = core.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::ReopenClosedWindow,
    });
    let _ = core.settle().await;
    let reopened_500_badge = core
        .workspace()
        .iter_windows()
        .flat_map(|(_, w)| w.tab_tree().nodes.values())
        .find(|n| n.title == "/g/ - #500")
        .and_then(|n| n.badge.alert_label.as_deref());
    assert_eq!(
        reopened_500_badge,
        Some("404"),
        "Inactive restored tab 500 in reopened window must show 404 without switching tabs"
    );

    server.abort();
}

#[tokio::test]
async fn test_stale_http_validator_without_cached_thread_never_gets_stuck_on_304() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base_url = format!("http://{}", listener.local_addr().expect("addr"));
    let last_mod = "Sun, 13 Dec 2026 07:03:58 GMT";
    let thread_body = r#"{"posts":[{"no":110561735,"resto":0,"now":"12/10/26(Thu)01:06:13","time":1796882773,"name":"Anonymous","com":"Hello from /g/"}]}"#;
    let catalog_body = r#"[{"page":1,"threads":[{"no":110561735,"now":"12/10/26(Thu)01:06:13","time":1796882773,"name":"Anonymous","com":"Hello from /g/","replies":0,"images":0}]}]"#;
    let boards_body = r#"{"boards":[{"board":"g","title":"Technology","ws_board":1}]}"#;

    let server = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let req = read_http_head(&mut sock).await;
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let ims = req.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("if-modified-since")
                    .then(|| v.trim().to_string())
            });
            if ims.as_deref() == Some(last_mod) {
                let hdr = format!(
                    "HTTP/1.1 304 Not Modified\r\nLast-Modified: {last_mod}\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
            } else {
                let body = if path.ends_with("/catalog.json") {
                    catalog_body
                } else if path.ends_with("/boards.json") {
                    boards_body
                } else {
                    thread_body
                };
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nLast-Modified: {last_mod}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(body.as_bytes()).await;
            }
        }
    });

    let sb = TestSandbox::new("chan_stale_validator_304");
    let storage_dir = sb.join("storage");
    std::fs::create_dir_all(&storage_dir).expect("mkdir storage");
    let site = ChanSite::custom("loopback", &base_url, &base_url, &base_url);
    let settings = AppSettings {
        storage_directory: storage_dir.clone(),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(site.clone()),
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        archive_api_min_interval_ms: 0,
        ..Default::default()
    };
    let cookies = ChanCookieStore::in_memory();
    let repo = ChanRepository::from_settings(&settings, cookies.shared().clone(), false);
    // Seed stale `http_validators` entries in permanent `archive.db` with NO cached JSON files on
    // disk (reproducing rolling-cache-evicted threads or missing catalog/boards cache files).
    let store =
        scry_plugin_chan::model::archive_store::ArchiveStore::with_site(&storage_dir, site.id.clone());
    store.save_http_validator(&site.thread_url("g", 110561735), last_mod);
    store.save_http_validator(&site.catalog_url("g"), last_mod);
    store.save_http_validator(&site.boards_url(), last_mod);

    let thread = repo
        .scoped(false)
        .fetch_thread_raw("g", 110561735)
        .await
        .expect("fetch_thread must NOT fail or stick on Loading when http_validators has a stale Last-Modified but no local thread body");
    assert_eq!(thread.posts.len(), 1);
    assert_eq!(thread.posts[0].no, 110561735);

    let catalog = repo
        .scoped(false)
        .fetch_catalog_prepared("g")
        .await
        .expect("fetch_catalog must NOT fail on 304 when cached catalog.json is absent");
    assert_eq!(catalog.threads.len(), 1);

    let boards = repo
        .scoped(false)
        .fetch_boards()
        .await
        .expect("fetch_boards must NOT fail on 304 when cached boards.json is absent");
    assert_eq!(boards.boards.len(), 1);

    server.abort();
}
