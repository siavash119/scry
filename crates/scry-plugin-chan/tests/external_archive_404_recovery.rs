
#[cfg(feature = "iced")]
mod common;
use scry_core::{PluginTabStore, TestSandbox};
use scry_plugin_chan::core::{ChanCore, ChanOutcome, ChanTopology, Message};
use scry_plugin_chan::model::api::{ExternalArchiveKind, ExternalArchiveProvider, RateLimitOrigin};
use scry_plugin_chan::model::settings::{AppSettings, SettingsMessage};
use scry_runtime::MediaStore;

#[tokio::test]
async fn test_builtin_external_archive_registry_crud_reorder_interval_override_and_4chan_x_import() {
    let sandbox = TestSandbox::new("ext_archive_registry_and_import");
    let defaults = AppSettings::default();

    assert!(defaults.show_archive_subposts);
    let domains: Vec<&str> = defaults
        .external_archives
        .iter()
        .map(|p| p.domain.as_str())
        .collect();
    assert_eq!(
        domains,
        vec![
            "desuarchive.org",
            "archive.4plebs.org",
            "arch.b4k.dev",
            "thebarchive.com",
            "palanq.win",
        ]
    );
    assert!(
        defaults
            .external_archives
            .iter()
            .all(|p| p.enabled && p.kind == ExternalArchiveKind::FoolFuuka)
    );
    // Verify separate boards vs files tracking on built-ins
    let desu = &defaults.external_archives[0];
    assert!(desu.covers_board("g") && desu.covers_files("g"));
    let b4k = &defaults.external_archives[2];
    assert!(b4k.covers_board("v") && !b4k.covers_files("v"));

    // Legacy JSON without external_archives or show_archive_subposts loads defaults cleanly
    let legacy_loaded: AppSettings =
        serde_json::from_str(r#"{"auto_archive":true}"#).expect("legacy settings");
    assert_eq!(legacy_loaded.external_archives.len(), 5);
    assert!(legacy_loaded.show_archive_subposts);

    // Exercise SettingsMessage CRUD, reorder, custom add (files defaults to boards), interval override, and 4chan X import through ChanCore
    let mut core = ChanCore::new_plugin();
    let tabs = std::cell::RefCell::new(PluginTabStore::new());
    let media = std::cell::RefCell::new(MediaStore::new());
    let ws = scry_runtime::ShellWorkspace::new();
    let panels = Vec::new();
    let ctx = scry_runtime::PluginUpdateContext {
        active_tab: None,
        is_private: false,
        current_window: None,
        modifiers: scry_core::KeyModifiers::EMPTY,
        window_size: scry_core::Size2D::new(1280.0, 840.0),
        ..Default::default()
    };

    let send_msg = |core: &mut ChanCore, msg: Message| -> ChanOutcome {
        use scry_runtime::PluginCore as _;
        let mut t = tabs.borrow_mut();
        let mut m = media.borrow_mut();
        let state_ref = scry_runtime::PluginStateRef {
            tabs: &mut *t,
            media: &mut *m,
            topology: ChanTopology::new(&ws, "chan", None, &panels),
        };
        core.update(ctx, state_ref, msg)
    };
    let send_settings = |core: &mut ChanCore, msg: SettingsMessage| -> ChanOutcome {
        send_msg(core, Message::Settings(msg))
    };

    // 1. Toggle show_archive_subposts
    let _ = send_settings(&mut core, SettingsMessage::ToggleShowArchiveSubposts);
    assert!(!core.settings.show_archive_subposts);
    let _ = send_settings(&mut core, SettingsMessage::ToggleShowArchiveSubposts);
    assert!(core.settings.show_archive_subposts);

    // 2. Select archive.4plebs.org (index 1 -> id "4plebs"), move it up to priority #1, and set min_interval_ms_override = 2250
    let fourplebs_id = core.settings.external_archives[1].id.clone();
    let _ = send_settings(
        &mut core,
        SettingsMessage::SelectExternalArchiveProvider(fourplebs_id.clone()),
    );
    let _ = send_settings(&mut core, SettingsMessage::MoveSelectedArchiveProviderUp);
    assert_eq!(core.settings.external_archives[0].domain, "archive.4plebs.org");
    assert_eq!(core.settings.external_archives[1].domain, "desuarchive.org");

    let _ = send_settings(
        &mut core,
        SettingsMessage::SelectedArchiveIntervalOverrideChanged("2250".to_string()),
    );
    let _ = send_settings(&mut core, SettingsMessage::SaveSelectedArchiveProvider);
    assert_eq!(
        core.settings.external_archives[0].min_interval_ms_override,
        Some(2250)
    );
    let live_rl = core.repo.rate_limit_config();
    let (interval_dur, _) = live_rl.api_params_for(&RateLimitOrigin::external_archive("archive.4plebs.org"));
    assert_eq!(interval_dur.as_millis(), 2250);

    // 3. Add custom FoolFuuka provider with blank files -> files defaults to boards!
    let _ = send_settings(
        &mut core,
        SettingsMessage::NewArchiveNameChanged("CustomTechArchive".to_string()),
    );
    let _ = send_settings(
        &mut core,
        SettingsMessage::NewArchiveBaseUrlChanged("https://tech.archive.example/".to_string()),
    );
    let _ = send_settings(
        &mut core,
        SettingsMessage::NewArchiveBoardsChanged("g, sci, diy".to_string()),
    );
    let _ = send_settings(
        &mut core,
        SettingsMessage::NewArchiveFilesChanged("   ".to_string()),
    );
    let _ = send_settings(&mut core, SettingsMessage::AddCustomArchiveProvider);

    let added = core
        .settings
        .external_archives
        .last()
        .expect("added custom provider");
    assert_eq!(added.domain, "tech.archive.example");
    assert_eq!(added.base_url, "https://tech.archive.example");
    assert_eq!(added.boards, vec!["g", "sci", "diy"]);
    assert_eq!(
        added.files,
        vec!["g", "sci", "diy"],
        "blank files input when adding custom provider must default to boards"
    );

    // 4. Disable & delete the custom provider
    let custom_id = added.id.clone();
    let _ = send_settings(
        &mut core,
        SettingsMessage::SelectExternalArchiveProvider(custom_id),
    );
    let _ = send_settings(&mut core, SettingsMessage::ToggleSelectedArchiveProviderEnabled);
    assert!(!core.settings.external_archives.last().unwrap().enabled);
    let _ = send_settings(&mut core, SettingsMessage::DeleteSelectedArchiveProvider);
    assert!(
        !core
            .settings
            .external_archives
            .iter()
            .any(|p| p.domain == "tech.archive.example")
    );

    // 5. Manual 4chan X archives.json import (file path inside TestSandbox):
    // imports "software": "foolfuuka" and skips "software": "fuuka" with informational summary
    let archives_json_path = sandbox.path().join("archives.json");
    let sample_4chan_x = r#"[
        {
            "uid": 20,
            "name": "Wakarimasen",
            "domain": "archive.wakarimasen.moe",
            "http": false,
            "https": true,
            "software": "foolfuuka",
            "boards": ["a", "jp", "vt"],
            "files": ["a", "jp"]
        },
        {
            "uid": 4,
            "name": "Warosu",
            "domain": "warosu.org",
            "http": true,
            "https": true,
            "software": "fuuka",
            "boards": ["g", "jp", "lit"],
            "files": ["g", "jp", "lit"]
        }
    ]"#;
    std::fs::write(&archives_json_path, sample_4chan_x).expect("write sample archives.json");

    let _ = send_settings(
        &mut core,
        SettingsMessage::ArchivesJsonPathChanged(archives_json_path.to_string_lossy().into_owned()),
    );
    let import_initial = send_settings(&mut core, SettingsMessage::ImportArchivesJsonFromFile);
    assert!(
        import_initial.settings_status.is_none(),
        "ImportArchivesJsonFromFile must not perform synchronous std::fs::read_to_string inside update()"
    );
    let async_msgs = import_initial.tasks.collect_all().await;
    assert_eq!(
        async_msgs.len(),
        1,
        "ImportArchivesJsonFromFile must spawn async file read task"
    );
    let import_out = send_msg(&mut core, async_msgs.into_iter().next().expect("msg"));
    match import_out.settings_status {
        Some(scry_runtime::SettingsStatus::Success(ref msg)) => {
            assert!(
                msg.contains("1") && msg.to_ascii_lowercase().contains("fuuka"),
                "expected informational import summary mentioning imported FoolFuuka & skipped Fuuka counts, got: {msg}"
            );
        }
        other => panic!("expected SettingsStatus::Success on valid archives.json import, got {other:?}"),
    }

    // Also verify ArchivesJsonFilePicked spawns async file read task off UI thread
    let picked_initial = send_settings(
        &mut core,
        SettingsMessage::ArchivesJsonFilePicked(Some(archives_json_path.clone())),
    );
    assert!(
        picked_initial.settings_status.is_none(),
        "ArchivesJsonFilePicked must read file asynchronously off UI thread"
    );
    let picked_msgs = picked_initial.tasks.collect_all().await;
    assert_eq!(picked_msgs.len(), 1);
    let picked_out = send_msg(&mut core, picked_msgs.into_iter().next().expect("msg"));
    assert!(matches!(
        picked_out.settings_status,
        Some(scry_runtime::SettingsStatus::Success(_))
    ));

    let waka = core
        .settings
        .external_archives
        .iter()
        .find(|p| p.domain == "archive.wakarimasen.moe")
        .expect("imported foolfuuka entry");
    assert_eq!(waka.base_url, "https://archive.wakarimasen.moe");
    assert_eq!(waka.boards, vec!["a", "jp", "vt"]);
    assert_eq!(waka.files, vec!["a", "jp"]);
    assert!(
        !core
            .settings
            .external_archives
            .iter()
            .any(|p| p.domain == "warosu.org"),
        "legacy 'software': 'fuuka' entries must be skipped cleanly"
    );

    // Save & reload AppSettings to verify full wire persistence round-trip
    let cfg_path = sandbox.path().join("chan.json");
    core.settings.save_to(&cfg_path).expect("save settings");
    let reloaded = AppSettings::load_from(&cfg_path).expect("reload settings");
    assert_eq!(reloaded.external_archives, core.settings.external_archives);

    // 6. Reset built-in providers restores the canonical 5 providers
    let _ = send_settings(&mut core, SettingsMessage::ResetExternalArchiveProviders);
    let reset_domains: Vec<&str> = core
        .settings
        .external_archives
        .iter()
        .map(|p| p.domain.as_str())
        .collect();
    assert_eq!(
        reset_domains,
        vec![
            "desuarchive.org",
            "archive.4plebs.org",
            "arch.b4k.dev",
            "thebarchive.com",
            "palanq.win",
        ]
    );
    let _: &[ExternalArchiveProvider] = &core.settings.external_archives;
}

#[tokio::test]
async fn test_direct_archive_url_routing_cold_404_fallback_foolfuuka_subposts_and_cli_download() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use scry_core::{NavAction, ShellSettings, VIRTUAL_STREAM_SENTINEL_START, WindowGeometry};
    use scry_plugin_chan::CHAN_PLUGIN_ID;
    use scry_plugin_chan::cli::{CliArgs, CliCommand, run_cli_download_with_fallback};
    use scry_plugin_chan::model::api::endpoint::{
        ParsedTarget, parse_target_url_with_post, parse_target_url_with_post_and_archives,
    };
    use scry_plugin_chan::model::api::post::{QuoteTarget, parse_quote_target};
    use scry_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG, VALID_1X1_PNG};
    use scry_plugin_chan::model::tab::ChanRoute;
    use scry_runtime::{RuntimeRouter, RuntimeWindowId, ShellProfile, ShellWorkspace};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    // 1. Built-in ExternalArchive URL parsing (#12399 and #q99999) + foreign domain rejection
    assert_eq!(
        parse_target_url_with_post("https://desuarchive.org/g/thread/12345/#12399"),
        Some((
            ParsedTarget::Thread {
                board_code: "g".to_string(),
                thread_no: 12345,
            },
            Some(12399),
        ))
    );
    assert_eq!(
        parse_target_url_with_post("https://archive.4plebs.org/tv/thread/99999/#q99999"),
        Some((
            ParsedTarget::Thread {
                board_code: "tv".to_string(),
                thread_no: 99999,
            },
            Some(99999),
        ))
    );
    assert_eq!(
        parse_target_url_with_post("https://example.com/g/thread/12345"),
        None
    );

    async fn read_req_path(stream: &mut tokio::net::TcpStream) -> String {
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
        String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string()
    }

    // 2. Spin up loopback ChanSite (always 404), Archive #1 (returns FoolFuuka {"error": "Thread not found."}),
    //    and Archive #2 (serves FoolFuuka thread 77700, post lookup 77702 -> 77700, thumb, and full PNG)
    let chan_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind chan");
    let chan_base = format!("http://{}", chan_listener.local_addr().expect("addr"));
    let chan_hits = Arc::new(AtomicUsize::new(0));
    let chan_hits_srv = Arc::clone(&chan_hits);
    let chan_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = chan_listener.accept().await {
            let hits = Arc::clone(&chan_hits_srv);
            tokio::spawn(async move {
                let _ = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                let _ = sock
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            });
        }
    });

    let arch1_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind arch1");
    let arch1_base = format!("http://{}", arch1_listener.local_addr().expect("addr"));
    let arch1_hits = Arc::new(AtomicUsize::new(0));
    let arch1_hits_srv = Arc::clone(&arch1_hits);
    let arch1_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = arch1_listener.accept().await {
            let hits = Arc::clone(&arch1_hits_srv);
            tokio::spawn(async move {
                let _ = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                let body = r#"{"error":"Thread not found."}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let arch2_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind arch2");
    let arch2_addr = arch2_listener.local_addr().expect("addr");
    let arch2_base = format!("http://{}", arch2_addr);
    let arch2_hits = Arc::new(AtomicUsize::new(0));
    let arch2_hits_srv = Arc::clone(&arch2_hits);
    let arch2_base_srv = arch2_base.clone();
    let arch2_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = arch2_listener.accept().await {
            let hits = Arc::clone(&arch2_hits_srv);
            let base = arch2_base_srv.clone();
            tokio::spawn(async move {
                let path = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                if path.starts_with("/_/api/chan/post/") && path.contains("num=77702") {
                    let body = format!(
                        r#"{{"num":"77702","subnum":"0","thread_num":"77700","op":"0","timestamp":"1710000010","name":"Anon","comment_processed":"<a href=\"{base}/g/thread/77700/#77700\" class=\"backlink\">&gt;&gt;77700</a> <a href=\"{base}/v/post/88801/\">&gt;&gt;&gt;/v/88801</a>"}}"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path.starts_with("/_/api/chan/thread/") && path.contains("num=77700") {
                    let body = format!(
                        r#"{{
                            "77700": {{
                                "op": {{
                                    "num": "77700",
                                    "subnum": "0",
                                    "thread_num": "77700",
                                    "op": "1",
                                    "timestamp": "1710000000",
                                    "capcode": "N",
                                    "name": "Anonymous",
                                    "title": "Recovered Thread",
                                    "comment_processed": "OP body",
                                    "media": {{
                                        "spoiler": "0",
                                        "media_orig": "1710000000111.png",
                                        "media_filename": "diagram.png",
                                        "media_w": "640",
                                        "media_h": "480",
                                        "media_size": "1234",
                                        "preview_w": "125",
                                        "preview_h": "94",
                                        "thumb_link": "{base}/g/thumb/1710/1710000000111s.jpg",
                                        "media_link": "{base}/g/image/1710/1710000000111.png"
                                    }}
                                }},
                                "posts": {{
                                    "77702": {{
                                        "num": "77702",
                                        "subnum": "0",
                                        "thread_num": "77700",
                                        "op": "0",
                                        "timestamp": 1710000010,
                                        "capcode": "N",
                                        "name": "Anon",
                                        "comment_processed": "<a href=\"{base}/g/thread/77700/#77700\" class=\"backlink\">{base}/g/thread/77700/#77700</a> and <a href=\"{base}/v/post/88801/\">{base}/v/post/88801/</a> and #q77700"
                                    }},
                                    "77702,1": {{
                                        "num": "77702",
                                        "subnum": "1",
                                        "thread_num": "77700",
                                        "op": "0",
                                        "timestamp": "1710000020",
                                        "name": "Archiver",
                                        "comment_processed": "&gt;&gt;77702 archive-native subpost"
                                    }},
                                    "77703": {{
                                        "num": "77703",
                                        "subnum": "0",
                                        "thread_num": "77700",
                                        "op": "0",
                                        "timestamp": 1710000030,
                                        "name": "ReplyGuy",
                                        "comment_processed": "&gt;&gt;77702,1 nice archive comment"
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
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path.contains("/g/thumb/") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_JPEG.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(VALID_1X1_JPEG).await;
                } else if path.contains("/g/image/") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_PNG.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(VALID_1X1_PNG).await;
                } else {
                    let _ = sock
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            });
        }
    });

    let sandbox = TestSandbox::new("cold_404_and_direct_routing");
    let settings = AppSettings {
        enforce_rate_limits: false,
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
            scry_plugin_chan::model::api::ChanSite::custom(
                "loopback",
                &chan_base,
                &chan_base,
                &chan_base,
            ),
        ),
        storage_directory: sandbox.path().join("archives"),
        external_archives: vec![
            ExternalArchiveProvider {
                id: "arch1".to_string(),
                name: "Archive One".to_string(),
                domain: "archive1.local".to_string(),
                base_url: arch1_base.clone(),
                kind: ExternalArchiveKind::FoolFuuka,
                enabled: true,
                boards: vec!["g".to_string()],
                files: vec!["g".to_string()],
                min_interval_ms_override: None,
            },
            ExternalArchiveProvider {
                id: "arch2".to_string(),
                name: "Archive Two".to_string(),
                domain: "archive2.local".to_string(),
                base_url: arch2_base.clone(),
                kind: ExternalArchiveKind::FoolFuuka,
                enabled: true,
                boards: vec!["g".to_string()],
                files: vec!["g".to_string()],
                min_interval_ms_override: None,
            },
        ],
        ..Default::default()
    };

    // Custom configured ExternalArchive /post/<post_no> URL is recognized
    let direct_post_url = format!("{arch2_base}/g/post/77702/");
    assert_eq!(
        parse_target_url_with_post_and_archives(&direct_post_url, &settings.external_archives),
        Some((
            ParsedTarget::ArchivePost {
                board_code: "g".to_string(),
                post_no: 77702,
            },
            Some(77702),
        ))
    );

    // 3. CLI `download` on the direct ExternalArchive `/g/post/77702/` URL resolves parent thread 77700,
    //    falls back across Archive #1 -> Archive #2 on 4chan 404, and downloads thumb + original!
    let dl_summary = run_cli_download_with_fallback(
        CliArgs {
            command: Some(CliCommand::Download {
                target: direct_post_url.clone(),
            }),
            config_file: None,
            directory: None,
            private: false,
        },
        Some(settings.clone()),
    )
    .await
    .expect("CLI download via direct archive post URL");

    assert_eq!(dl_summary.board, "g");
    assert_eq!(dl_summary.thread_no, 77700);
    assert_eq!(dl_summary.post_count, 4);
    assert_eq!(dl_summary.thumbnails_downloaded, 1);
    assert_eq!(dl_summary.originals_downloaded, 1);
    assert!(chan_hits.load(Ordering::SeqCst) >= 1);
    assert!(arch1_hits.load(Ordering::SeqCst) >= 1);
    assert!(arch2_hits.load(Ordering::SeqCst) >= 2);

    // 4. Inspect persisted Thread in ArchiveStore: provenance, normalized quotes, ArchiveSubpost key & backlinks
    let store = ArchiveStore::new(&settings.storage_directory);
    let stored = store
        .load_thread("g", 77700)
        .expect("recovered thread persisted to ArchiveStore");
    assert!(stored.is_dead());
    assert_eq!(
        stored.external_archive_source.as_deref(),
        Some("archive2.local")
    );
    assert!(stored.external_archive_synced);
    assert_eq!(stored.posts[0].capcode, None, "FoolFuuka capcode 'N' must normalize to None");
    assert_eq!(stored.posts[0].clean_filename().as_deref(), Some("diagram"));

    // Rewritten FoolFuuka quote links in 77702 normalized back to >>77700 and >>>/v/88801
    let p77702 = stored
        .posts
        .iter()
        .find(|p| p.no == 77702 && p.subnum == 0)
        .expect("77702");
    let clean_77702 = p77702.clean_comment();
    assert!(
        clean_77702.contains(">>77700") && clean_77702.contains(">>>/v/88801"),
        "expected rewritten archive quote links normalized to >>77700 and >>>/v/88801, got: {clean_77702}"
    );

    // ArchiveSubpost 77702,1 has synthetic key < VIRTUAL_STREAM_SENTINEL_START, distinct from 77702, and non-deleted
    let subpost = stored
        .posts
        .iter()
        .find(|p| p.no == 77702 && p.subnum == 1)
        .expect("77702,1 subpost");
    assert!(subpost.is_archive_subpost());
    assert!(!subpost.is_deleted());
    assert_eq!(subpost.display_no(), "77702,1");
    let sub_key = subpost.stream_key();
    assert!(sub_key < VIRTUAL_STREAM_SENTINEL_START);
    assert_ne!(sub_key, 77702);
    assert_eq!(
        parse_quote_target(">>77702,1"),
        Some(QuoteTarget::Local(sub_key))
    );

    // Verify TabSession stream_index wires >>77702,1 backlink onto subpost!
    let tab_sess = scry_plugin_chan::TabSession::with_thread(stored);
    let idx_data = tab_sess.stream_index();
    assert_eq!(
        idx_data.replies_map.get(&sub_key).map(Vec::as_slice),
        Some(&[77703][..]),
        "post 77703 quoting >>77702,1 must register as a reply backlink on ArchiveSubpost 77702,1"
    );

    // 5. Verify RuntimeRouter GUI URL bar / IPC routing claims & resolves direct ExternalArchive /post/ URL into ChanRoute::Thread(77700)!
    let gui_sandbox = TestSandbox::new("gui_direct_archive_post_url");
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", false, &gui_sandbox);
    let mut gui_settings = settings.clone();
    gui_settings.storage_directory = gui_sandbox.path().join("archives");
    gui_settings
        .save_to(&profile.plugin_context(CHAN_PLUGIN_ID).config_file)
        .expect("save gui settings");
    let shell_settings = ShellSettings::default();
    let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = router.init_all(&profile, &shell_settings);
    let win_id = RuntimeWindowId::unique();
    let mut workspace = ShellWorkspace::new();
    let fx = workspace.open_window(
        win_id,
        router.default_tree(true),
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        false,
    );
    let mut media = MediaStore::new();
    let _ = router.reconcile(
        &workspace,
        &fx,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );

    let (nav, init_task) = router
        .parse_url(&direct_post_url, None, false, &shell_settings, false)
        .expect("RuntimeRouter must claim direct ExternalArchive /post/ URL");
    let (open_title, open_route) = match nav {
        NavAction::FocusOrOpen { route, title, .. } | NavAction::OpenNew { route, title } => {
            (title, route)
        }
        other => panic!("unexpected NavAction {other:?}"),
    };
    let fx_open = workspace.modify_tab(
        win_id,
        scry_core::TabModifyOp::AddTab {
            parent_id: None,
            title: open_title,
            kind: scry_core::ShellTabKind::View(open_route),
            force_private: false,
            select: true,
        },
    );
    let mut out_queue = vec![scry_runtime::PluginOutcome::from_task(init_task)];
    for (_, rec_out) in router.reconcile(
        &workspace,
        &fx_open,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    ) {
        out_queue.push(rec_out);
    }
    while let Some(out) = out_queue.pop() {
        for r_upd in &out.route_updates {
            let _ = workspace.modify_tab_by_id(
                r_upd.tab_id,
                scry_core::TabModifyOp::UpdateRouteInPlace {
                    tab_id: r_upd.tab_id,
                    title: r_upd.new_title.clone(),
                    kind: scry_core::ShellTabKind::View(r_upd.route.clone()),
                    record_history: r_upd.record_history,
                },
            );
        }
        for (tid, badge) in &out.badge_updates {
            let _ = workspace.modify_tab_by_id(
                *tid,
                scry_core::TabModifyOp::SetBadge {
                    tab_id: *tid,
                    badge: badge.clone(),
                },
            );
        }
        for rmsg in out.tasks.collect_all().await {
            let active_tab = workspace.window(win_id).and_then(|w| w.active_tab_id());
            let next = router.update_plugin(
                &workspace,
                scry_runtime::PluginUpdateContext {
                    active_tab,
                    is_private: false,
                    current_window: Some(win_id),
                    window_size: scry_core::Size2D::new(1280.0, 840.0),
                    modifiers: scry_core::KeyModifiers::EMPTY,
                    ..Default::default()
                },
                &mut media,
                rmsg,
            );
            out_queue.push(next);
        }
    }

    let active_tid = workspace
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("active tab");
    let active_route = workspace
        .get_tab(active_tid)
        .and_then(|n| n.kind.as_view())
        .and_then(|pr| pr.typed::<ChanRoute>())
        .expect("typed ChanRoute");
    assert!(
        matches!(active_route, ChanRoute::Thread { board_code, thread_no: 77700, .. } if board_code == "g"),
        "expected /g/post/77702/ tab to resolve in-place to ChanRoute::Thread(/g/, 77700), got {active_route:?}"
    );

    chan_srv.abort();
    arch1_srv.abort();
    arch2_srv.abort();
}

#[tokio::test]
async fn test_warm_404_catchup_ghost_preservation_files_fallback_null_media_and_private_tab_isolation()
{
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use scry_core::{NavAction, ShellSettings, TabModifyOp, WindowGeometry};
    use scry_plugin_chan::CHAN_PLUGIN_ID;
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::model::api::post::{Post, Thread};
    use scry_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG, VALID_1X1_PNG};
    use scry_plugin_chan::model::session::PostDestination;
    use scry_runtime::{PluginRoute, RuntimeRouter, RuntimeWindowId, ShellProfile, ShellWorkspace};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_req_path(stream: &mut tokio::net::TcpStream) -> String {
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
        String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string()
    }

    // ChanSite always returns 404 (threads 88000, 88999, 99000, 99001 have 404'd on live 4chan)
    let chan_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind chan");
    let chan_base = format!("http://{}", chan_listener.local_addr().expect("addr"));
    let chan_hits = Arc::new(AtomicUsize::new(0));
    let chan_hits_srv = Arc::clone(&chan_hits);
    let chan_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = chan_listener.accept().await {
            let hits = Arc::clone(&chan_hits_srv);
            tokio::spawn(async move {
                let _ = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                let _ = sock
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await;
            });
        }
    });

    // Archive #1 (`text-arch.local`): covers `boards: ["g"]`, `files: []` (text-only! `media_link: null`)
    let text_arch_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind text arch");
    let text_arch_base = format!("http://{}", text_arch_listener.local_addr().expect("addr"));
    let text_arch_hits = Arc::new(AtomicUsize::new(0));
    let text_arch_hits_srv = Arc::clone(&text_arch_hits);
    let text_arch_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = text_arch_listener.accept().await {
            let hits = Arc::clone(&text_arch_hits_srv);
            tokio::spawn(async move {
                let path = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                if path.starts_with("/_/api/chan/thread/") && path.contains("num=88000") {
                    // Returns 88000, 88001 (deleted="0" on archive, testing local GhostPost preservation!),
                    // 88002, plus new tail posts 88003, 88003,1 (ArchiveSubpost), and 88004 (DMCA/null media everywhere).
                    let body = r#"{
                        "88000": {
                            "op": {
                                "num": "88000", "subnum": "0", "thread_num": "88000", "op": "1",
                                "timestamp": 1710000000, "name": "Anonymous", "title": "Warm Thread",
                                "comment_processed": "Warm OP"
                            },
                            "posts": {
                                "88001": {
                                    "num": "88001", "subnum": "0", "thread_num": "88000", "op": "0",
                                    "timestamp": 1710000010, "deleted": "0", "name": "Anon",
                                    "comment_processed": "Deleted on 4chan before 404"
                                },
                                "88002": {
                                    "num": "88002", "subnum": "0", "thread_num": "88000", "op": "0",
                                    "timestamp": 1710000020, "name": "Anon",
                                    "comment_processed": "Existing reply"
                                },
                                "88003": {
                                    "num": "88003", "subnum": "0", "thread_num": "88000", "op": "0",
                                    "timestamp": 1710000030, "name": "TailPoster",
                                    "comment_processed": "Tail reply with media on files-arch",
                                    "media": {
                                        "media_orig": "1710000030111.png",
                                        "media_filename": "fallback.png",
                                        "media_w": 320, "media_h": 240, "media_size": 512,
                                        "preview_w": 125, "preview_h": 94,
                                        "thumb_link": null, "media_link": null
                                    }
                                },
                                "88003,1": {
                                    "num": "88003", "subnum": "1", "thread_num": "88000", "op": "0",
                                    "timestamp": 1710000035, "name": "ArchiveCommenter",
                                    "comment_processed": "Archive-only subpost on warm catch-up"
                                },
                                "88004": {
                                    "num": "88004", "subnum": "0", "thread_num": "88000", "op": "0",
                                    "timestamp": 1710000040, "name": "DmcaPoster",
                                    "comment_processed": "Media purged everywhere",
                                    "media": {
                                        "media_orig": "1710000040222.png",
                                        "media_filename": "gone.png",
                                        "media_w": 200, "media_h": 200, "media_size": 256,
                                        "preview_w": 100, "preview_h": 100,
                                        "thumb_link": null, "media_link": null
                                    }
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
                    let body = r#"{"error":"Thread not found."}"#;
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

    // Archive #2 (`files-arch.local`): covers `boards: ["g"]`, `files: ["g"]`!
    // Serves full media fallback for 88003, null media_link for 88004, and cold-404 threads 99000 & 99001.
    let files_arch_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind files arch");
    let files_arch_base = format!("http://{}", files_arch_listener.local_addr().expect("addr"));
    let files_arch_hits = Arc::new(AtomicUsize::new(0));
    let files_arch_hits_srv = Arc::clone(&files_arch_hits);
    let files_arch_base_srv = files_arch_base.clone();
    let files_arch_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = files_arch_listener.accept().await {
            let hits = Arc::clone(&files_arch_hits_srv);
            let base = files_arch_base_srv.clone();
            tokio::spawn(async move {
                let path = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                if path.starts_with("/_/api/chan/post/") && path.contains("num=88003") {
                    let body = format!(
                        r#"{{"num":"88003","subnum":"0","thread_num":"88000","op":"0","timestamp":1710000030,"name":"TailPoster","media":{{"media_orig":"1710000030111.png","media_filename":"fallback.png","media_w":320,"media_h":240,"media_size":512,"preview_w":125,"preview_h":94,"thumb_link":"{base}/g/thumb/88003s.jpg","media_link":"{base}/g/image/88003.png"}}}}"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path.starts_with("/_/api/chan/post/") && path.contains("num=88004") {
                    let body = r#"{"num":"88004","subnum":"0","thread_num":"88000","op":"0","timestamp":1710000040,"name":"DmcaPoster","media":{"media_orig":"1710000040222.png","media_filename":"gone.png","media_w":200,"media_h":200,"media_size":256,"preview_w":100,"preview_h":100,"thumb_link":null,"media_link":null}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path.starts_with("/_/api/chan/thread/")
                    && (path.contains("num=99000") || path.contains("num=99001"))
                {
                    let tno = if path.contains("num=99000") {
                        "99000"
                    } else {
                        "99001"
                    };
                    let body = format!(
                        r#"{{"{tno}":{{"op":{{"num":"{tno}","subnum":"0","thread_num":"{tno}","op":"1","timestamp":1710000100,"name":"PrivateOP","title":"Cold Private","comment_processed":"Secret recovered body","media":{{"media_orig":"1710000100999.png","media_filename":"priv.png","media_w":100,"media_h":100,"media_size":128,"preview_w":50,"preview_h":50,"thumb_link":"{base}/g/thumb/{tno}s.jpg","media_link":"{base}/g/image/{tno}.png"}}}},"posts":[]}}}}"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path.contains("/g/thumb/") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_JPEG.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(VALID_1X1_JPEG).await;
                } else if path.contains("/g/image/") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_PNG.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(VALID_1X1_PNG).await;
                } else {
                    let body = r#"{"error":"Thread not found."}"#;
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

    let sandbox = TestSandbox::new("warm_404_files_fallback_and_private");
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", false, &sandbox);
    let settings = AppSettings {
        enforce_rate_limits: false,
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
            scry_plugin_chan::model::api::ChanSite::custom(
                "loopback",
                &chan_base,
                &chan_base,
                &chan_base,
            ),
        ),
        storage_directory: sandbox.path().join("archives"),
        external_archives: vec![
            ExternalArchiveProvider {
                id: "text-arch".to_string(),
                name: "Text Archive".to_string(),
                domain: "text-arch.local".to_string(),
                base_url: text_arch_base.clone(),
                kind: ExternalArchiveKind::FoolFuuka,
                enabled: true,
                boards: vec!["g".to_string()],
                files: Vec::new(), // boards-only!
                min_interval_ms_override: None,
            },
            ExternalArchiveProvider {
                id: "files-arch".to_string(),
                name: "Files Archive".to_string(),
                domain: "files-arch.local".to_string(),
                base_url: files_arch_base.clone(),
                kind: ExternalArchiveKind::FoolFuuka,
                enabled: true,
                boards: vec!["g".to_string()],
                files: vec!["g".to_string()],
                min_interval_ms_override: None,
            },
        ],
        ..Default::default()
    };
    settings
        .save_to(&profile.plugin_context(CHAN_PLUGIN_ID).config_file)
        .expect("save settings");

    // Seed warm live threads 88000 (with GhostPost 88001 + (You) on 88000) and 88999 (unarchived everywhere)
    let store = ArchiveStore::new(&settings.storage_directory);
    let warm_live = Thread {
        posts: vec![
            Post {
                no: 88000,
                resto: 0,
                time: 1_710_000_000,
                name: "Anonymous".to_string(),
                sub: Some("Warm Thread".to_string()),
                com: Some("Warm OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 88001,
                resto: 88000,
                time: 1_710_000_010,
                name: "Anon".to_string(),
                com: Some("Deleted on 4chan before 404".to_string()),
                deleted: Some(1), // Local GhostPost!
                ..Default::default()
            },
            Post {
                no: 88002,
                resto: 88000,
                time: 1_710_000_020,
                name: "Anon".to_string(),
                com: Some("Existing reply".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    store
        .save_thread("g", 88000, &warm_live)
        .expect("seed warm 88000");
    store.record_user_post("g", 88000, 88000, "secretpw");

    let warm_unarchived = Thread {
        posts: vec![Post {
            no: 88999,
            resto: 0,
            time: 1_710_000_050,
            name: "Anonymous".to_string(),
            sub: Some("Unarchived Thread".to_string()),
            com: Some("Nobody archived this".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };
    store
        .save_thread("g", 88999, &warm_unarchived)
        .expect("seed warm 88999");

    // Initialize RuntimeRouter + public window
    let shell_settings = ShellSettings::default();
    let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = router.init_all(&profile, &shell_settings);
    let win_id = RuntimeWindowId::unique();
    let mut workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let fx_init = workspace.open_window(
        win_id,
        router.default_tree(true),
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        false,
    );
    let _ = router.reconcile(
        &workspace,
        &fx_init,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );

    async fn pump_all(
        router: &mut RuntimeRouter,
        workspace: &mut ShellWorkspace,
        media: &mut MediaStore,
        win_id: RuntimeWindowId,
        is_private: bool,
        mut queue: Vec<scry_runtime::PluginOutcome<PluginRoute, scry_runtime::RouterMessage>>,
    ) {
        while let Some(out) = queue.pop() {
            for r_upd in &out.route_updates {
                let _ = workspace.modify_tab_by_id(
                    r_upd.tab_id,
                    TabModifyOp::UpdateRouteInPlace {
                        tab_id: r_upd.tab_id,
                        title: r_upd.new_title.clone(),
                        kind: scry_core::ShellTabKind::View(r_upd.route.clone()),
                        record_history: r_upd.record_history,
                    },
                );
            }
            for (tid, badge) in &out.badge_updates {
                let _ = workspace.modify_tab_by_id(
                    *tid,
                    TabModifyOp::SetBadge {
                        tab_id: *tid,
                        badge: badge.clone(),
                    },
                );
            }
            for rmsg in out.tasks.collect_all().await {
                let active_tab = workspace.window(win_id).and_then(|w| w.active_tab_id());
                let next = router.update_plugin(
                    workspace,
                    scry_runtime::PluginUpdateContext {
                        active_tab,
                        is_private,
                        current_window: Some(win_id),
                        window_size: scry_core::Size2D::new(1280.0, 840.0),
                        modifiers: scry_core::KeyModifiers::EMPTY,
                        ..Default::default()
                    },
                    media,
                    rmsg,
                );
                queue.push(next);
            }
        }
    }

    // 1. Open warm live thread 88000 -> ChanSite 404 -> one-time ExternalArchive catch-up merge!
    let (nav_88000, _) = router
        .parse_url("https://boards.4chan.org/g/thread/88000", None, false, &shell_settings, false)
        .expect("parse 88000");
    let route_88000 = match nav_88000 {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected {other:?}"),
    };
    let fx_88000 = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #88000".to_string(),
            kind: scry_core::ShellTabKind::View(route_88000.clone()),
            force_private: false,
            select: true,
        },
    );
    let tid_88000 = fx_88000.affected_tab.expect("tid 88000");
    let outs_88000: Vec<_> = router
        .reconcile(
            &workspace,
            &fx_88000,
            scry_core::KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, outs_88000).await;

    // Verify merged thread in TabSession & ArchiveStore
    let merged_disk = store.load_thread("g", 88000).expect("merged 88000 on disk");
    assert_eq!(merged_disk.posts.len(), 6, "3 existing + 88003 + 88003,1 + 88004");
    assert_eq!(
        merged_disk.external_archive_source.as_deref(),
        Some("text-arch.local")
    );
    assert!(merged_disk.external_archive_synced);
    assert!(merged_disk.is_dead());
    let ghost = merged_disk
        .posts
        .iter()
        .find(|p| p.no == 88001)
        .expect("88001");
    assert_eq!(
        ghost.deleted,
        Some(1),
        "Warm-404 catch-up merge MUST preserve local GhostPost deleted=Some(1)"
    );
    let subpost_key = merged_disk
        .posts
        .iter()
        .find(|p| p.no == 88003 && p.subnum == 1)
        .expect("88003,1")
        .stream_key();

    assert_eq!(
        workspace
            .get_tab(tid_88000)
            .and_then(|n| n.badge.alert_label.as_deref()),
        Some("404"),
        "Warm-404 caught-up thread must keep 404 TabBadge"
    );
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_88000))
            .is_some_and(|s| s.is_you_post(88000)),
        "(You) marker on 88000 must be preserved across Warm-404 catch-up"
    );

    // AutoUpdateTick must NOT poll dead/archive-synced thread
    chan_hits.store(0, Ordering::SeqCst);
    text_arch_hits.store(0, Ordering::SeqCst);
    files_arch_hits.store(0, Ordering::SeqCst);
    let tick_out = router.send_plugin_message::<ChanCore>(
        &workspace,
        scry_runtime::PluginUpdateContext {
            active_tab: Some(tid_88000),
            is_private: false,
            current_window: Some(win_id),
            window_size: scry_core::Size2D::new(1280.0, 840.0),
            modifiers: scry_core::KeyModifiers::EMPTY,
            ..Default::default()
        },
        &mut media,
        CHAN_PLUGIN_ID,
        Message::AutoUpdateTick,
    );
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, vec![tick_out]).await;
    assert_eq!(chan_hits.load(Ordering::SeqCst), 0);
    assert_eq!(text_arch_hits.load(Ordering::SeqCst), 0);

    // 2. Multi-Archive `boards` -> `files` fallback for 88003 & graceful null/DMCA degradation for 88004!
    let p88003 = merged_disk
        .posts
        .iter()
        .find(|p| p.no == 88003 && p.subnum == 0)
        .cloned()
        .expect("88003");
    let _p88004 = merged_disk
        .posts
        .iter()
        .find(|p| p.no == 88004 && p.subnum == 0)
        .cloned()
        .expect("88004");
    let repo_ref = router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let fallback_key = repo_ref
        .maintenance()
        .download_thread_post_original_with_fallback(
            "g",
            88000,
            1_710_000_000,
            &p88003,
            true,
        )
        .await
        .expect("88003 original must fall back from boards-only text-arch to files-arch");
    assert!(repo_ref.maintenance().is_valid_media_key(&fallback_key));
    assert!(files_arch_hits.load(Ordering::SeqCst) >= 2);

    // Expanding 88004 (null media_link everywhere) via UI toggle marks `archive_media_unavailable = true` gracefully!
    let exp_out = router.send_plugin_message::<ChanCore>(
        &workspace,
        scry_runtime::PluginUpdateContext {
            active_tab: Some(tid_88000),
            is_private: false,
            current_window: Some(win_id),
            window_size: scry_core::Size2D::new(1280.0, 840.0),
            modifiers: scry_core::KeyModifiers::EMPTY,
            ..Default::default()
        },
        &mut media,
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandMedia(vec![88004])),
    );
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, vec![exp_out]).await;
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_88000))
            .and_then(|s| s.thread_data())
            .and_then(|t| t.find_post(88004))
            .is_some_and(|p| p.archive_media_unavailable),
        "Post 88004 with null media_link across all archives must mark archive_media_unavailable=true"
    );

    // 3. Read-only PostDestination on archive-recovered thread + quoting ArchiveSubpost `88003,1` into NewThread
    {
        let panels = Vec::new();
        let topo = ChanTopology::new(&workspace, CHAN_PLUGIN_ID, Some(tid_88000), &panels);
        let core = router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        let tabs = router.plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID).expect("tabs");
        let dests = core.available_post_destinations(tabs, topo, tid_88000);
        assert_eq!(dests.len(), 1);
        assert_eq!(
            dests[0].destination,
            PostDestination::NewThread {
                board_code: "g".to_string()
            }
        );
    }
    let quote_out = router.send_plugin_message::<ChanCore>(
        &workspace,
        scry_runtime::PluginUpdateContext {
            active_tab: Some(tid_88000),
            is_private: false,
            current_window: Some(win_id),
            window_size: scry_core::Size2D::new(1280.0, 840.0),
            modifiers: scry_core::KeyModifiers::EMPTY,
            ..Default::default()
        },
        &mut media,
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuotePostInThread {
            board_code: "g".to_string(),
            thread_no: 88000,
            post_no: subpost_key,
        }),
    );
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, vec![quote_out]).await;
    {
        let sess = router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_88000))
            .expect("tid_88000 session");
        assert_eq!(
            sess.draft().destination,
            Some(PostDestination::NewThread {
                board_code: "g".to_string()
            }),
            "Quoting on dead ExternalArchive thread must target live NewThread destination, not dead Reply"
        );
        assert!(
            sess.draft().comment.contains(">>88003,1"),
            "Quoting ArchiveSubpost must insert >>88003,1, got: {}",
            sess.draft().comment
        );
    }

    // 4. Dynamic `show_archive_subposts` toggle hides/shows `88003,1` immediately on open tabs!
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_88000))
            .map(|s| s.stream_visibility("g", &[]).visible_indices.len()),
        Some(6)
    );
    let hide_sub_out = router.send_plugin_message::<ChanCore>(
        &workspace,
        scry_runtime::PluginUpdateContext {
            active_tab: Some(tid_88000),
            is_private: false,
            current_window: Some(win_id),
            window_size: scry_core::Size2D::new(1280.0, 840.0),
            modifiers: scry_core::KeyModifiers::EMPTY,
            ..Default::default()
        },
        &mut media,
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::ToggleShowArchiveSubposts),
    );
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, vec![hide_sub_out]).await;
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_88000))
            .map(|s| s.stream_visibility("g", &[]).visible_indices.len()),
        Some(5),
        "Disabling show_archive_subposts must hide 88003,1 immediately"
    );
    let show_sub_out = router.send_plugin_message::<ChanCore>(
        &workspace,
        scry_runtime::PluginUpdateContext {
            active_tab: Some(tid_88000),
            is_private: false,
            current_window: Some(win_id),
            window_size: scry_core::Size2D::new(1280.0, 840.0),
            modifiers: scry_core::KeyModifiers::EMPTY,
            ..Default::default()
        },
        &mut media,
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::ToggleShowArchiveSubposts),
    );
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, vec![show_sub_out]).await;
    assert_eq!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_88000))
            .map(|s| s.stream_visibility("g", &[]).visible_indices.len()),
        Some(6)
    );

    // 5. Subsequent reopen of 88000 makes ZERO network calls!
    let close_fx = workspace.close_tab(tid_88000);
    let _ = router.reconcile(
        &workspace,
        &close_fx,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );
    chan_hits.store(0, Ordering::SeqCst);
    text_arch_hits.store(0, Ordering::SeqCst);
    files_arch_hits.store(0, Ordering::SeqCst);

    let fx_reopen = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #88000".to_string(),
            kind: scry_core::ShellTabKind::View(route_88000),
            force_private: false,
            select: true,
        },
    );
    let outs_reopen: Vec<_> = router
        .reconcile(
            &workspace,
            &fx_reopen,
            scry_core::KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, outs_reopen).await;
    let _ = repo_ref
        .scoped(false)
        .fetch_thread_raw("g", 88000)
        .await
        .expect("offline fast-path fetch");
    assert_eq!(chan_hits.load(Ordering::SeqCst), 0, "Reopening synced 404 thread must make 0 ChanSite requests");
    assert_eq!(text_arch_hits.load(Ordering::SeqCst), 0, "Reopening synced 404 thread must make 0 ExternalArchive requests");
    assert_eq!(files_arch_hits.load(Ordering::SeqCst), 0);

    // Also verify warm-404 on 88999 (absent from all external archives) sets external_archive_synced=true so 2nd fetch makes 0 HTTP calls!
    let _ = repo_ref
        .scoped(false)
        .fetch_thread_raw("g", 88999)
        .await
        .expect("warm 88999 fallback to local");
    assert!(
        store
            .load_thread("g", 88999)
            .is_some_and(|t| t.is_dead() && t.external_archive_synced)
    );
    chan_hits.store(0, Ordering::SeqCst);
    text_arch_hits.store(0, Ordering::SeqCst);
    files_arch_hits.store(0, Ordering::SeqCst);
    let _ = repo_ref
        .scoped(false)
        .fetch_thread_raw("g", 88999)
        .await
        .expect("second open of 88999");
    assert_eq!(chan_hits.load(Ordering::SeqCst), 0);
    assert_eq!(text_arch_hits.load(Ordering::SeqCst), 0);
    assert_eq!(files_arch_hits.load(Ordering::SeqCst), 0);

    // 6. PrivateTab Cold-404 Recovery: 100% RAM-only via MediaKey::Ephemeral, zero disk writes, purged on AllPrivateClosed!
    let priv_win = RuntimeWindowId::unique();
    let (nav_99000, _) = router
        .parse_url("https://boards.4chan.org/g/thread/99000", None, true, &shell_settings, false)
        .expect("parse 99000");
    let route_99000 = match nav_99000 {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected {other:?}"),
    };
    let fx_priv_win = workspace.open_window(
        priv_win,
        scry_core::TabTree::new_private_window(),
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        true,
    );
    let _ = router.reconcile(
        &workspace,
        &fx_priv_win,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );
    let fx_priv = workspace.modify_tab(
        priv_win,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #99000".to_string(),
            kind: scry_core::ShellTabKind::View(route_99000),
            force_private: true,
            select: true,
        },
    );
    let priv_tid = fx_priv.affected_tab.expect("priv tid");
    let outs_priv: Vec<_> = router
        .reconcile(
            &workspace,
            &fx_priv,
            scry_core::KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    pump_all(&mut router, &mut workspace, &mut media, priv_win, true, outs_priv).await;

    // Expand full image on PrivateTab 99000 so ephemeral original downloads too
    let priv_exp_out = router.send_plugin_message::<ChanCore>(
        &workspace,
        scry_runtime::PluginUpdateContext {
            active_tab: Some(priv_tid),
            is_private: true,
            current_window: Some(priv_win),
            window_size: scry_core::Size2D::new(1280.0, 840.0),
            modifiers: scry_core::KeyModifiers::EMPTY,
            ..Default::default()
        },
        &mut media,
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandMedia(vec![99000])),
    );
    pump_all(&mut router, &mut workspace, &mut media, priv_win, true, vec![priv_exp_out]).await;

    assert!(
        store.find_thread_dir("g", 99000).is_none() && store.load_thread("g", 99000).is_none(),
        "PrivateTab cold-404 recovery must NEVER write thread directory or thread.json to ArchiveStore"
    );
    let priv_post = router
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(priv_tid))
        .and_then(|s| s.thread_data())
        .and_then(|t| t.op())
        .cloned()
        .expect("private 99000 loaded in RAM");
    let eph_orig = repo_ref
        .peek_media(true, &priv_post.thread_original_ref("g", 99000))
        .expect("private original must be cached in MediaKey::Ephemeral");
    assert!(eph_orig.is_ephemeral());

    // Close private window -> AllPrivateClosed purges ephemeral bytes!
    let close_priv_fx = workspace.close_window(priv_win);
    assert!(close_priv_fx.all_private_closed);
    let outs_close_priv: Vec<_> = router
        .reconcile(
            &workspace,
            &close_priv_fx,
            scry_core::KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    pump_all(&mut router, &mut workspace, &mut media, win_id, false, outs_close_priv).await;
    assert!(
        repo_ref
            .peek_media(true, &priv_post.thread_original_ref("g", 99000))
            .is_none(),
        "AllPrivateClosed must purge ExternalArchive ephemeral media bytes"
    );

    // 7. Public tab with `ArchivedOnly` recovers cold-404 into RAM without writing thread.json to disk
    repo_ref.set_archive_settings(scry_core::ArchiveSettings {
        retention_policy: scry_core::RetentionPolicy::ArchivedOnly,
        ..Default::default()
    });
    let recovered_99001 = repo_ref
        .scoped(false)
        .fetch_thread_raw("g", 99001)
        .await
        .expect("cold-404 recovery with auto_archive=false");
    assert_eq!(
        recovered_99001.external_archive_source.as_deref(),
        Some("files-arch.local")
    );
    assert!(
        store.load_thread("g", 99001).is_none(),
        "auto_archive=false must not save cold-404 recovered thread.json to ArchiveStore"
    );

    chan_srv.abort();
    text_arch_srv.abort();
    files_arch_srv.abort();
}

#[test]
fn test_sandboxed_chan_core_never_leaks_non_loopback_external_archives_across_updates() {
    use scry_core::{ShellSettings, WindowGeometry};
    use scry_plugin_chan::CHAN_PLUGIN_ID;
    use scry_runtime::{PluginEvent, RuntimeRouter, RuntimeWindowId, ShellProfile, ShellWorkspace};

    let sandbox = TestSandbox::new("sandbox_no_live_archives_leak");
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", false, &sandbox);

    let mut settings = AppSettings::default();
    assert!(
        settings
            .external_archives
            .iter()
            .any(|p| !p.is_loopback()),
        "default settings include live external archives"
    );
    settings.external_archives.insert(
        0,
        ExternalArchiveProvider {
            id: "loopback-test".into(),
            name: "Loopback Test".into(),
            domain: "127.0.0.1:45123".into(),
            base_url: "http://127.0.0.1:45123".into(),
            boards: vec!["g".into()],
            files: vec!["g".into()],
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            min_interval_ms_override: None,
        },
    );
    settings.storage_directory = sandbox.path().join("archives");
    settings
        .save_to(&profile.plugin_context(CHAN_PLUGIN_ID).config_file)
        .expect("save sandbox settings");

    let core = ChanCore::with_settings(settings);
    let init_non_loopback: Vec<_> = core
        .repo
        .external_archives()
        .into_iter()
        .filter(|p| !p.is_loopback())
        .collect();

    let shell_settings = ShellSettings::default();
    let mut router = RuntimeRouter::new().with_plugin(core);
    let _ = router.init_all(&profile, &shell_settings);

    let mut workspace = ShellWorkspace::new();
    let win_id = RuntimeWindowId::unique();
    let fx = workspace.open_window(
        win_id,
        router.default_tree(true),
        WindowGeometry::default(),
        false,
    );
    let mut media = MediaStore::new();
    let _ = router.reconcile(
        &workspace,
        &fx,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );

    assert!(
        init_non_loopback.is_empty(),
        "ChanCore::with_settings (sandboxed by default before init) must never expose non-loopback archives on client, got: {init_non_loopback:?}"
    );

    for tick in 0..3 {
        let active_tab = workspace.window(win_id).and_then(|w| w.active_tab_id());
        let _ = router.dispatch_event(
            &workspace,
            CHAN_PLUGIN_ID,
            scry_runtime::PluginUpdateContext {
                active_tab,
                is_private: false,
                current_window: Some(win_id),
                window_size: scry_core::Size2D::new(1280.0, 840.0),
                modifiers: scry_core::KeyModifiers::EMPTY,
                ..Default::default()
            },
            &mut media,
            PluginEvent::WindowResized {
                active_tab,
                content_width: 1024.0,
                content_height: 768.0,
            },
        );
        let client_archives = router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("core")
            .repo
            .external_archives();
        assert_eq!(
            client_archives.len(),
            1,
            "tick {tick}: sandboxed client must retain only loopback archive, got {client_archives:?}"
        );
        assert!(
            client_archives.iter().all(|p| p.is_loopback()),
            "tick {tick}: sandboxed client leaked live external archive domains: {client_archives:?}"
        );
    }
}

#[tokio::test]
async fn test_quote_right_click_deadlink_resolves_post_index_asynchronously_off_ui_thread() {
    use scry_core::{NavAction, ShellSettings, TabModifyOp, WindowGeometry};
    use scry_plugin_chan::CHAN_PLUGIN_ID;
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::model::api::post::{Post, QuoteTarget, Thread};
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::tab::ChanRoute;
    use scry_runtime::{PluginCore as _, RuntimeRouter, RuntimeWindowId, ShellProfile, ShellWorkspace};

    let sandbox = TestSandbox::new("async_right_click_deadlink");
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", false, &sandbox);
    let storage_dir = sandbox.path().join("archives");
    let store = ArchiveStore::new(&storage_dir);

    // Seed archived thread /g/700 containing reply #705 in SQLite post_index only (not in ChanCore RAM!)
    let archived_700 = Thread {
        posts: vec![
            Post {
                no: 700,
                resto: 0,
                time: 1_710_000_000,
                name: "Anonymous".into(),
                com: Some("Archived OP".into()),
                ..Default::default()
            },
            Post {
                no: 705,
                resto: 700,
                time: 1_710_000_010,
                name: "Anonymous".into(),
                com: Some("Indexed reply 705".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    store
        .save_thread("g", 700, &archived_700)
        .expect("seed /g/700");

    let settings = AppSettings {
        storage_directory: storage_dir,
        ..Default::default()
    };
    settings
        .save_to(&profile.plugin_context(CHAN_PLUGIN_ID).config_file)
        .expect("save settings");

    let shell_settings = ShellSettings::default();
    let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = router.init_all(&profile, &shell_settings);

    let win_id = RuntimeWindowId::unique();
    let mut workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let fx = workspace.open_window(
        win_id,
        router.default_tree(true),
        WindowGeometry::default(),
        false,
    );
    let _ = router.reconcile(
        &workspace,
        &fx,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );

    let (nav_100, _) = router
        .parse_url(
            "https://boards.4chan.org/g/thread/100",
            None,
            false,
            &shell_settings,
            false,
        )
        .expect("parse 100");
    let route_100 = match nav_100 {
        NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
        other => panic!("unexpected {other:?}"),
    };
    let fx_100 = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #100".into(),
            kind: scry_core::ShellTabKind::View(route_100),
            force_private: false,
            select: true,
        },
    );
    let _ = router.reconcile(
        &workspace,
        &fx_100,
        scry_core::KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );
    let tid_100 = workspace
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("active tab 100");

    // Seed host thread /g/100 in memory with plain deadlink >>705 (no <a href> thread_no!)
    let mut core = ChanCore::with_settings(settings.clone());
    let mut tabs = PluginTabStore::new();
    let _ = core.init(&profile.plugin_context(CHAN_PLUGIN_ID), settings, &mut tabs);
    tabs.entry_or_default(tid_100, false).set_thread_data(Some(Thread {
        posts: vec![Post {
            no: 100,
            resto: 0,
            time: 1_710_000_100,
            name: "Anonymous".into(),
            com: Some("&gt;&gt;705".into()),
            ..Default::default()
        }],
        ..Default::default()
    }));
    let panels = Vec::new();
    let upd_ctx = scry_runtime::PluginUpdateContext {
        active_tab: Some(tid_100),
        is_private: false,
        current_window: Some(win_id),
        window_size: scry_core::Size2D::new(1280.0, 840.0),
        modifiers: scry_core::KeyModifiers::EMPTY,
        ..Default::default()
    };

    let right_click_out = core.update(
        upd_ctx,
        scry_runtime::PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: ChanTopology::new(&workspace, CHAN_PLUGIN_ID, Some(tid_100), &panels),
        },
        Message::PostStream(PostStreamMessage::QuoteRightClickedAt {
            path: vec![100],
            target: QuoteTarget::Local(705),
        }),
    );
    assert!(
        right_click_out.nav_actions.is_empty(),
        "QuoteRightClickedAt must NOT synchronously query SQLite post_index inside PluginCore::update; got immediate nav_actions: {:?}",
        right_click_out.nav_actions
    );
    let resolved_msgs = right_click_out.tasks.collect_all().await;
    assert_eq!(
        resolved_msgs.len(),
        1,
        "QuoteRightClickedAt on uncached deadlink must spawn background resolution task"
    );

    let nav_out = core.update(
        upd_ctx,
        scry_runtime::PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: ChanTopology::new(&workspace, CHAN_PLUGIN_ID, Some(tid_100), &panels),
        },
        resolved_msgs.into_iter().next().expect("resolved msg"),
    );
    assert_eq!(nav_out.nav_actions.len(), 1);
    match &nav_out.nav_actions[0].1 {
        NavAction::FocusOrOpen { route, focus: true, .. } => {
            assert!(
                matches!(route, ChanRoute::Thread { board_code, thread_no: 700, .. } if board_code == "g"),
                "expected resolved thread /g/700, got {route:?}"
            );
        }
        other => panic!("unexpected nav action: {other:?}"),
    }
    assert_eq!(
        core.pending_route_target_posts.get(&(
            scry_plugin_chan::model::api::SiteId::four_chan(),
            "g".to_string(),
            700,
        )),
        Some(&705)
    );
}

#[tokio::test]
async fn test_warm_404_catchup_in_private_tab_and_without_auto_archive_preserves_ghosts_and_sync_flag() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
    use scry_core::{NavAction, ShellSettings, TabModifyOp, WindowGeometry};
    use scry_plugin_chan::CHAN_PLUGIN_ID;
    use scry_plugin_chan::model::api::ChanSite;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_runtime::{RuntimeRouter, RuntimeWindowId, ShellProfile, ShellWorkspace};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_req_path(stream: &mut tokio::net::TcpStream) -> String {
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
        String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string()
    }

    // phase 1: 71000 has [71000, 71001, 71002], 72000 has [72000]
    // phase 2: 71000 has [71000, 71002] (71001 deleted on 4chan -> GhostPost!)
    // phase 3: both 71000 and 72000 return 404 on 4chan!
    let phase = Arc::new(AtomicU8::new(1));
    let phase_srv = Arc::clone(&phase);
    let chan_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind chan");
    let chan_base = format!("http://{}", chan_listener.local_addr().expect("addr"));
    let chan_hits = Arc::new(AtomicUsize::new(0));
    let chan_hits_srv = Arc::clone(&chan_hits);
    let chan_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = chan_listener.accept().await {
            let hits = Arc::clone(&chan_hits_srv);
            let ph = Arc::clone(&phase_srv);
            tokio::spawn(async move {
                let path = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                let cur_ph = ph.load(Ordering::SeqCst);
                if path.ends_with("/g/thread/71000.json") && cur_ph == 1 {
                    let body = r#"{"posts":[
                        {"no":71000,"resto":0,"time":1710000000,"name":"Anonymous","com":"OP"},
                        {"no":71001,"resto":71000,"time":1710000010,"name":"Anon","com":"Soon deleted"},
                        {"no":71002,"resto":71000,"time":1710000020,"name":"Anon","com":"Kept reply"}
                    ]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path.ends_with("/g/thread/71000.json") && cur_ph == 2 {
                    let body = r#"{"posts":[
                        {"no":71000,"resto":0,"time":1710000000,"name":"Anonymous","com":"OP"},
                        {"no":71002,"resto":71000,"time":1710000020,"name":"Anon","com":"Kept reply"}
                    ]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path.ends_with("/g/thread/72000.json") && cur_ph <= 2 {
                    let body = r#"{"posts":[
                        {"no":72000,"resto":0,"time":1710000050,"name":"Anonymous","com":"Unarchived live OP"}
                    ]}"#;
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

    let arch_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind arch");
    let arch_base = format!("http://{}", arch_listener.local_addr().expect("addr"));
    let arch_hits = Arc::new(AtomicUsize::new(0));
    let arch_hits_srv = Arc::clone(&arch_hits);
    let arch_srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = arch_listener.accept().await {
            let hits = Arc::clone(&arch_hits_srv);
            tokio::spawn(async move {
                let path = read_req_path(&mut sock).await;
                hits.fetch_add(1, Ordering::SeqCst);
                if path.starts_with("/_/api/chan/thread/") && path.contains("num=71000") {
                    let body = r#"{
                        "71000": {
                            "op": {
                                "num": "71000", "subnum": "0", "thread_num": "71000", "op": "1",
                                "timestamp": 1710000000, "name": "Anonymous", "comment_processed": "OP"
                            },
                            "posts": {
                                "71001": {
                                    "num": "71001", "subnum": "0", "thread_num": "71000", "op": "0",
                                    "timestamp": 1710000010, "deleted": "0", "name": "Anon",
                                    "comment_processed": "Soon deleted"
                                },
                                "71002": {
                                    "num": "71002", "subnum": "0", "thread_num": "71000", "op": "0",
                                    "timestamp": 1710000020, "name": "Anon", "comment_processed": "Kept reply"
                                },
                                "71003": {
                                    "num": "71003", "subnum": "0", "thread_num": "71000", "op": "0",
                                    "timestamp": 1710000030, "name": "Tail", "comment_processed": "Archive tail reply"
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
                    let body = r#"{"error":"Thread not found."}"#;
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

    #[allow(clippy::too_many_arguments)]
    async fn run_scenario(
        label: &str,
        is_private: bool,
        auto_archive: bool,
        chan_base: &str,
        arch_base: &str,
        phase: &AtomicU8,
        chan_hits: &AtomicUsize,
        arch_hits: &AtomicUsize,
    ) {
        phase.store(1, Ordering::SeqCst);
        let sandbox = TestSandbox::new(&format!("warm_404_ram_{label}"));
        let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", false, &sandbox);
        let storage_dir = sandbox.path().join("archives");
        let store = ArchiveStore::new(&storage_dir);

        let settings = AppSettings {
            archive_override: scry_core::PluginArchiveOverride::custom(scry_core::ArchiveSettings {
                retention_policy: if auto_archive {
                    scry_core::RetentionPolicy::ArchiveEverything
                } else {
                    scry_core::RetentionPolicy::ArchivedOnly
                },
                ..Default::default()
            }),
            enforce_rate_limits: false,
            storage_directory: storage_dir,
            site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(
                ChanSite {
                    id: scry_plugin_chan::model::api::SiteId::four_chan(),
                    name: "4chan".into(),
                    dialect: scry_plugin_chan::model::api::ChanDialect::FourChan,
                    api_base: chan_base.to_string(),
                    image_base: chan_base.to_string(),
                    static_base: chan_base.to_string(),
                    sys_base: chan_base.to_string(),
                },
            ),
            external_archives: vec![ExternalArchiveProvider {
                id: "arch-local".into(),
                name: "ArchLocal".into(),
                domain: arch_base.trim_start_matches("http://").to_string(),
                base_url: arch_base.to_string(),
                kind: ExternalArchiveKind::FoolFuuka,
                enabled: true,
                boards: vec!["g".into()],
                files: vec!["g".into()],
                min_interval_ms_override: None,
            }],
            ..Default::default()
        };
        settings
            .save_to(&profile.plugin_context(CHAN_PLUGIN_ID).config_file)
            .expect("save settings");

        let shell_settings = ShellSettings::default();
        let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
        let _ = router.init_all(&profile, &shell_settings);
        let win_id = RuntimeWindowId::unique();
        let mut workspace = ShellWorkspace::new();
        let mut media = MediaStore::new();
        let fx_init = workspace.open_window(
            win_id,
            router.default_tree(true),
            WindowGeometry::default(),
            is_private,
        );
        let init_outs: Vec<_> = router
            .reconcile(
                &workspace,
                &fx_init,
                scry_core::KeyModifiers::EMPTY,
                &mut media,
                &shell_settings,
                true,
            )
            .into_iter()
            .map(|(_, o)| o)
            .collect();

        async fn pump(
            router: &mut RuntimeRouter,
            workspace: &mut ShellWorkspace,
            media: &mut MediaStore,
            win_id: RuntimeWindowId,
            is_private: bool,
            mut queue: Vec<scry_runtime::PluginOutcome<scry_runtime::PluginRoute, scry_runtime::RouterMessage>>,
        ) {
            while let Some(out) = queue.pop() {
                for (tid, badge) in &out.badge_updates {
                    let _ = workspace.modify_tab_by_id(
                        *tid,
                        TabModifyOp::SetBadge {
                            tab_id: *tid,
                            badge: badge.clone(),
                        },
                    );
                }
                for rmsg in out.tasks.collect_all().await {
                    let active_tab = workspace.window(win_id).and_then(|w| w.active_tab_id());
                    let next = router.update_plugin(
                        workspace,
                        scry_runtime::PluginUpdateContext {
                            active_tab,
                            is_private,
                            current_window: Some(win_id),
                            window_size: scry_core::Size2D::new(1280.0, 840.0),
                            modifiers: scry_core::KeyModifiers::EMPTY,
                            ..Default::default()
                        },
                        media,
                        rmsg,
                    );
                    queue.push(next);
                }
            }
        }
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, init_outs).await;

        let open_thread = |router: &mut RuntimeRouter,
                           workspace: &mut ShellWorkspace,
                           media: &mut MediaStore,
                           url: &str| {
            let (nav, _) = router
                .parse_url(url, None, is_private, &shell_settings, false)
                .expect("parse url");
            let route = match nav {
                NavAction::FocusOrOpen { route, .. } | NavAction::OpenNew { route, .. } => route,
                other => panic!("unexpected {other:?}"),
            };
            let fx = workspace.modify_tab(
                win_id,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: url.to_string(),
                    kind: scry_core::ShellTabKind::View(route),
                    force_private: is_private,
                    select: true,
                },
            );
            let outs: Vec<_> = router
                .reconcile(
                    workspace,
                    &fx,
                    scry_core::KeyModifiers::EMPTY,
                    media,
                    &shell_settings,
                    true,
                )
                .into_iter()
                .map(|(_, o)| o)
                .collect();
            let tid = workspace.window(win_id).and_then(|w| w.active_tab_id()).expect("tid");
            (tid, outs)
        };

        let refresh_active = |router: &mut RuntimeRouter,
                              workspace: &ShellWorkspace,
                              media: &mut MediaStore,
                              active_tab: scry_core::TabId| {
            router.dispatch_event(
                workspace,
                CHAN_PLUGIN_ID,
                scry_runtime::PluginUpdateContext {
                    active_tab: Some(active_tab),
                    is_private,
                    current_window: Some(win_id),
                    window_size: scry_core::Size2D::new(1280.0, 840.0),
                    modifiers: scry_core::KeyModifiers::EMPTY,
                    ..Default::default()
                },
                media,
                scry_runtime::PluginEvent::KeybindAction("refresh_stream".to_string()),
            )
        };

        // Phase 1: open live 71000 & 72000
        let (tid_72000, outs_72) = open_thread(
            &mut router,
            &mut workspace,
            &mut media,
            "https://boards.4chan.org/g/thread/72000",
        );
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, outs_72).await;

        let (tid_71000, outs_71) = open_thread(
            &mut router,
            &mut workspace,
            &mut media,
            "https://boards.4chan.org/g/thread/71000",
        );
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, outs_71).await;

        // Phase 2: 71001 deleted on 4chan -> retained as GhostPost in RAM!
        phase.store(2, Ordering::SeqCst);
        let out_p2 = refresh_active(&mut router, &workspace, &mut media, tid_71000);
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, vec![out_p2]).await;

        let td_p2 = router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_71000))
            .and_then(|s| s.thread_data())
            .expect("71000 in RAM after phase 2");
        assert!(
            td_p2.find_post(71001).is_some_and(|p| p.is_deleted()),
            "[{label}] phase 2 must retain deleted post #71001 as GhostPost in RAM"
        );

        // Phase 3: 4chan returns 404 -> Warm-404 catch-up merges #71003 while preserving GhostPost #71001!
        phase.store(3, Ordering::SeqCst);
        let out_p3 = refresh_active(&mut router, &workspace, &mut media, tid_71000);
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, vec![out_p3]).await;

        let td_p3 = router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_71000))
            .and_then(|s| s.thread_data())
            .expect("71000 in RAM after warm-404");
        assert!(td_p3.is_dead() && td_p3.external_archive_synced);
        assert!(
            td_p3.find_post(71001).is_some_and(|p| p.is_deleted()),
            "[{label}] warm-404 catch-up must preserve in-memory GhostPost #71001"
        );
        assert!(
            td_p3.find_post(71003).is_some(),
            "[{label}] warm-404 catch-up must merge tail post #71003 from ExternalArchive"
        );

        // Phase 4: subsequent manual refresh on synced dead 71000 makes ZERO network polls!
        let c_before = chan_hits.load(Ordering::SeqCst);
        let a_before = arch_hits.load(Ordering::SeqCst);
        let out_p4 = refresh_active(&mut router, &workspace, &mut media, tid_71000);
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, vec![out_p4]).await;
        assert_eq!(
            chan_hits.load(Ordering::SeqCst),
            c_before,
            "[{label}] synced dead thread in RAM must make 0 ChanSite polls on subsequent refresh"
        );
        assert_eq!(
            arch_hits.load(Ordering::SeqCst),
            a_before,
            "[{label}] synced dead thread in RAM must make 0 ExternalArchive polls on subsequent refresh"
        );

        // Also refresh unarchived 72000 on 404 -> marks dead + external_archive_synced in RAM, then stops polling!
        let _ = workspace.modify_tab(win_id, TabModifyOp::Select(tid_72000));
        let out_72_404 = refresh_active(&mut router, &workspace, &mut media, tid_72000);
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, vec![out_72_404]).await;
        let td_72 = router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tid_72000))
            .and_then(|s| s.thread_data())
            .expect("72000 in RAM");
        assert!(
            td_72.is_dead() && td_72.external_archive_synced,
            "[{label}] unarchived warm-404 must retain external_archive_synced=true in RAM"
        );
        let a_before_72 = arch_hits.load(Ordering::SeqCst);
        let out_72_again = refresh_active(&mut router, &workspace, &mut media, tid_72000);
        pump(&mut router, &mut workspace, &mut media, win_id, is_private, vec![out_72_again]).await;
        assert_eq!(
            arch_hits.load(Ordering::SeqCst),
            a_before_72,
            "[{label}] unarchived warm-404 must not re-poll ExternalArchive on subsequent refresh"
        );

        // Zero files written to ArchiveStore in both PrivateTab and !auto_archive!
        assert!(
            store.find_thread_dir("g", 71000).is_none() && store.find_thread_dir("g", 72000).is_none(),
            "[{label}] must write zero thread directories to ArchiveStore"
        );
    }

    run_scenario(
        "private_tab",
        true,
        true,
        &chan_base,
        &arch_base,
        &phase,
        &chan_hits,
        &arch_hits,
    )
    .await;
    run_scenario(
        "public_auto_archive_false",
        false,
        false,
        &chan_base,
        &arch_base,
        &phase,
        &chan_hits,
        &arch_hits,
    )
    .await;

    chan_srv.abort();
    arch_srv.abort();
}

#[cfg(any(feature = "iced", feature = "egui"))]
mod external_archive_ui_and_screenshot {
#[cfg(feature = "iced")]
use super::common;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use scry_plugin_chan::model::api::post::encode_archive_subpost_key;
use scry_plugin_chan::model::api::{ChanSite, ExternalArchiveKind, ExternalArchiveProvider};
use scry_plugin_chan::model::archive_store::{VALID_1X1_JPEG, VALID_1X1_PNG};

struct LoopbackArchiveRig {
    pub chan_base: String,
    pub archive_base: String,
    pub chan_hits: Arc<AtomicUsize>,
    pub archive_hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    chan_addr: std::net::SocketAddr,
    archive_addr: std::net::SocketAddr,
}

impl Drop for LoopbackArchiveRig {
    fn drop(&mut self) {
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

fn spawn_loopback_404_and_foolfuuka() -> LoopbackArchiveRig {
    let stop = Arc::new(AtomicBool::new(false));

    let chan_listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback chan");
    let chan_addr = chan_listener.local_addr().expect("chan local_addr");
    let chan_base = format!("http://{chan_addr}");
    let chan_hits = Arc::new(AtomicUsize::new(0));
    {
        let stop = Arc::clone(&stop);
        let hits = Arc::clone(&chan_hits);
        std::thread::spawn(move || {
            while let Ok((mut sock, _)) = chan_listener.accept() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let _ = read_http_path(&mut sock);
                hits.fetch_add(1, Ordering::SeqCst);
                let _ = sock.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
    }

    let archive_listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback foolfuuka");
    let archive_addr = archive_listener.local_addr().expect("archive local_addr");
    let archive_base = format!("http://{archive_addr}");
    let archive_hits = Arc::new(AtomicUsize::new(0));
    {
        let stop = Arc::clone(&stop);
        let hits = Arc::clone(&archive_hits);
        let base = archive_base.clone();
        std::thread::spawn(move || {
            while let Ok((mut sock, _)) = archive_listener.accept() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let path = read_http_path(&mut sock);
                hits.fetch_add(1, Ordering::SeqCst);
                if path.starts_with("/_/api/chan/post/") && path.contains("num=77702") {
                    let body = format!(
                        r#"{{"num":"77702","subnum":"0","thread_num":"77700","op":"0","timestamp":"1710000010","name":"Anon","comment_processed":"<a href=\"{base}/g/thread/77700/#77700\" class=\"backlink\">&gt;&gt;77700</a>"}}"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else if path.starts_with("/_/api/chan/thread/") && path.contains("num=77700") {
                    let body = format!(
                        r#"{{
                            "77700": {{
                                "op": {{
                                    "num": "77700",
                                    "subnum": "0",
                                    "thread_num": "77700",
                                    "op": "1",
                                    "timestamp": "1710000000",
                                    "capcode": "N",
                                    "name": "Anonymous",
                                    "title": "Recovered Systems Thread",
                                    "comment_processed": "Recovered OP body from archive",
                                    "media": {{
                                        "spoiler": "0",
                                        "media_orig": "1710000000111.png",
                                        "media_filename": "diagram.png",
                                        "media_w": "640",
                                        "media_h": "480",
                                        "media_size": "2048",
                                        "preview_w": "125",
                                        "preview_h": "94",
                                        "thumb_link": "{base}/g/thumb/1710/1710000000111s.jpg",
                                        "media_link": "{base}/g/image/1710/1710000000111.png"
                                    }}
                                }},
                                "posts": {{
                                    "77702": {{
                                        "num": "77702",
                                        "subnum": "0",
                                        "thread_num": "77700",
                                        "op": "0",
                                        "timestamp": 1710000010,
                                        "name": "Anon",
                                        "comment_processed": "&gt;&gt;77700 live reply preserved on archive"
                                    }},
                                    "77702,1": {{
                                        "num": "77702",
                                        "subnum": "1",
                                        "thread_num": "77700",
                                        "op": "0",
                                        "timestamp": "1710000020",
                                        "name": "Archiver",
                                        "comment_processed": "&gt;&gt;77702 archive-only subpost commentary"
                                    }},
                                    "77703": {{
                                        "num": "77703",
                                        "subnum": "0",
                                        "thread_num": "77700",
                                        "op": "0",
                                        "timestamp": 1710000030,
                                        "name": "ReplyGuy",
                                        "comment_processed": "&gt;&gt;77702,1 quoting archive subpost"
                                    }},
                                    "77704": {{
                                        "num": "77704",
                                        "subnum": "0",
                                        "thread_num": "77700",
                                        "op": "0",
                                        "timestamp": 1710000040,
                                        "name": "DmcaPoster",
                                        "comment_processed": "Attachment missing full file on archive",
                                        "media": {{
                                            "spoiler": "0",
                                            "media_orig": "1710000040999.png",
                                            "media_filename": "purged_chart.png",
                                            "media_w": "800",
                                            "media_h": "600",
                                            "media_size": "4096",
                                            "preview_w": "125",
                                            "preview_h": "94",
                                            "thumb_link": "{base}/g/thumb/1710/1710000040999s.jpg",
                                            "media_link": null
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
                } else if path.contains("/g/thumb/") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_JPEG.len()
                    );
                    let _ = sock.write_all(header.as_bytes());
                    let _ = sock.write_all(VALID_1X1_JPEG);
                } else if path.contains("/g/image/") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VALID_1X1_PNG.len()
                    );
                    let _ = sock.write_all(header.as_bytes());
                    let _ = sock.write_all(VALID_1X1_PNG);
                } else {
                    let _ = sock.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });
    }

    LoopbackArchiveRig {
        chan_base,
        archive_base,
        chan_hits,
        archive_hits,
        stop,
        chan_addr,
        archive_addr,
    }
}

fn loopback_desu_provider(archive_base: &str) -> ExternalArchiveProvider {
    ExternalArchiveProvider {
        id: "desuarchive".to_string(),
        name: "Desuarchive".to_string(),
        domain: "desuarchive.org".to_string(),
        base_url: archive_base.to_string(),
        kind: ExternalArchiveKind::FoolFuuka,
        enabled: true,
        boards: vec!["g".to_string(), "a".to_string()],
        files: vec!["g".to_string(), "a".to_string()],
        min_interval_ms_override: None,
    }
}

#[cfg(feature = "egui")]
#[test]
fn test_egui_external_archive_404_provenance_subposts_toggle_readonly_destination_settings_and_cli_screenshot()
{
    use scry_core::{ShellTabKind, TabTree, TestSandbox};
    use scry_egui::{BrowserShell, PluginRoute, ShellProfile, ViewRouter};
    use scry_runtime::{SettingsEvent, ShellSettingsMessage};
    use scry_plugin_chan::cli::{CliArgs, CliCommand};
    use scry_plugin_chan::core::{PostStreamMessage, QuickReplyMessage};
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::{PostDestination, ThreadViewMode};
    use scry_plugin_chan::model::settings::{AppSettings, SettingsMessage};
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

    let rig = spawn_loopback_404_and_foolfuuka();
    let sandbox = TestSandbox::new("egui_ext_archive_404_provenance_and_shot");

    let profile =
        ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox).with_toolkit_id("egui");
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
        chan.settings.external_archives = vec![loopback_desu_provider(&rig.archive_base)];
        chan.settings_state.sync_from_settings(&chan.settings);
        chan.rebuild_repo_transport();
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    shell.run_headless_frame(&ctx, frame_input());

    // 1. Submit direct ExternalArchive `/g/post/77702/` URL in GUI URL bar -> resolves thread 77700,
    //    hits 404 on loopback ChanSite, recovers from loopback FoolFuuka archive, and renders provenance UI!
    let post_url = format!("{}/g/post/77702/", rig.archive_base);
    shell.submit_url(&post_url);

    let mut settled_out = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..80 {
        if contains_rendered_substr(&settled_out, "🏛 desuarchive.org") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        settled_out = shell.run_headless_frame(&ctx, frame_input());
    }

    assert!(
        rig.chan_hits.load(Ordering::SeqCst) >= 1 && rig.archive_hits.load(Ordering::SeqCst) >= 2,
        "expected ChanSite 404 + FoolFuuka post resolution & thread recovery"
    );
    assert!(
        contains_rendered_substr(&settled_out, "404"),
        "Thread toolbar must render 404 badge"
    );
    assert!(
        contains_rendered_substr(&settled_out, "desuarchive.org"),
        "Thread toolbar must render desuarchive.org provenance pill"
    );
    assert!(
        contains_rendered_substr(&settled_out, "Auto: OFF (Dead)"),
        "Auto-refresh polling must stop on external-archive-recovered thread"
    );
    assert!(
        contains_rendered_substr(&settled_out, "#77702,1"),
        "ArchiveSubpost must render #77702,1 header number"
    );
    assert!(
        contains_rendered_substr(&settled_out, "Archive"),
        "ArchiveSubpost must render Archive pill badge"
    );
    assert!(
        contains_rendered_substr(&settled_out, ">>77702,1"),
        "Post quoting an ArchiveSubpost must render >>77702,1 quote & backlink"
    );

    // Attempt inline expand on #77704 (`media_link: null` on archive) -> degrades gracefully to `[File unavailable on archive]`!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::ToggleExpandMedia(vec![77704])),
    );
    let mut out_after_dmca = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..30 {
        if contains_rendered_substr(&out_after_dmca, "[File unavailable on archive]") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        out_after_dmca = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out_after_dmca, "[File unavailable on archive]"),
        "Post #77704 with null media_link must degrade gracefully with [File unavailable on archive]"
    );

    let tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active thread tab");
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&tab_id))
            .and_then(|n| n.badge.alert_label.as_deref()),
        Some("404"),
        "TabBadge must retain 404 alert_label on archive-recovered thread"
    );

    // 2. Toggle `"Show archive-only replies"` -> hides #77702,1 when false and restores when true!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::ToggleShowArchiveSubposts),
    );
    let mut out_hidden = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..3 {
        out_hidden = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        !contains_rendered_substr(&out_hidden, "#77702,1"),
        "Disabling 'Show archive-only replies' must hide ArchiveSubpost #77702,1"
    );
    assert!(
        contains_rendered_substr(&out_hidden, "#77702"),
        "Normal posts must remain visible when ArchiveSubposts are hidden"
    );

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::ToggleShowArchiveSubposts),
    );
    let mut out_restored = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..3 {
        out_restored = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out_restored, "#77702,1"),
        "Re-enabling 'Show archive-only replies' must restore ArchiveSubpost #77702,1"
    );

    // 3. Quoting `#77702,1` on a dead external-archive-recovered thread keeps `PostDestination`
    //    read-only (defaults to `NewThread` on `/g/`, never live `Reply` to dead 77700) and inserts `>>77702,1`!
    let subpost_key = encode_archive_subpost_key(77702, 1);
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuotePostInThread {
            board_code: "g".to_string(),
            thread_no: 77700,
            post_no: subpost_key,
        }),
    );
    let out_qr = shell.run_headless_frame(&ctx, frame_input());
    let (draft_dest, draft_com) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| (s.draft().destination.clone(), s.draft().comment.clone()))
        .expect("thread draft");
    assert_eq!(
        draft_dest,
        Some(PostDestination::NewThread {
            board_code: "g".to_string(),
        }),
        "Recovered 404 thread must be read-only in PostDestination (defaulting to NewThread)"
    );
    assert!(
        draft_com.contains(">>77702,1"),
        "Quoting ArchiveSubpost must insert >>77702,1, got: {draft_com:?}"
    );
    assert!(contains_rendered_substr(&out_qr, "New Thread"));

    // 3b. Focusing root `ArchiveSubpost` `#77702,1`, expanding nested replies (`c`), stepping `J`/`K`
    //     through `navigate_nested`, and pressing `q` (`QuoteSelectedPost`) must use `stream_key()` (`>>77702,1`)!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::QuickReply(QuickReplyMessage::CommentChanged(String::new())),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::PostFocused(2)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::TogglePostNesting),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigateNextNested),
    );
    let _ = shell.run_headless_frame(&ctx, frame_input());
    let nested_after_j = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .and_then(|s| s.focused_nested_path().map(|p| p.to_vec()));
    assert_eq!(
        nested_after_j,
        Some(vec![subpost_key, 77702]),
        "NavigateNextNested (J) on root ArchiveSubpost #77702,1 must step into its nested child [subpost_key, 77702]"
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::NavigatePrevNested),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CommandTriggered(ChanCommand::QuoteSelectedPost),
    );
    let _ = shell.run_headless_frame(&ctx, frame_input());
    let (nested_after_k, quoted_via_q) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| {
            (
                s.focused_nested_path().map(|p| p.to_vec()),
                s.draft().comment.clone(),
            )
        })
        .expect("tab state after K + q");
    assert_eq!(
        nested_after_k, None,
        "NavigatePrevNested (K) must step back to root ArchiveSubpost #77702,1"
    );
    assert!(
        quoted_via_q.contains(">>77702,1"),
        "QuoteSelectedPost (q) on root ArchiveSubpost #77702,1 must insert >>77702,1, got: {quoted_via_q:?}"
    );

    // 4. Open `scry://settings` -> `"chan:external_archives"` section renders provider list, CRUD, and 4chan X import!
    shell.submit_url("scry://settings");
    let _ = shell.run_headless_frame(&ctx, frame_input());
    shell.apply_settings_event(SettingsEvent::ui(
        ShellSettingsMessage::SelectSection(format!("{CHAN_PLUGIN_ID}:external_archives")),
        false,
    ));
    let out_settings = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(
        &out_settings,
        "Show archive-only replies"
    ));
    assert!(contains_rendered_substr(&out_settings, "desuarchive.org"));
    assert!(contains_rendered_substr(&out_settings, "archives.json"));

    // 5. CLI `screenshot` on an un-cached 404'd thread via direct ExternalArchive post URL!
    let cli_sandbox = TestSandbox::new("egui_cli_screenshot_404_recovered");
    let shot_out_path = cli_sandbox.path().join("recovered_egui_shot.png");
    let cli_settings = AppSettings {
        enforce_rate_limits: false,
        storage_directory: cli_sandbox.path().join("archives"),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(ChanSite::custom(
            "loopback",
            &rig.chan_base,
            &rig.chan_base,
            &rig.chan_base,
        )),
        external_archives: vec![loopback_desu_provider(&rig.archive_base)],
        ..Default::default()
    };

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime for CLI screenshot");
    let shot_res = rt.block_on(
        scry_plugin_chan::egui_view::screenshot::execute_cli_screenshot_with_context_options(
            CliArgs {
                command: Some(CliCommand::Screenshot {
                    target: post_url,
                    posts: Vec::new(),
                    mode: ThreadViewMode::All,
                    expand_images: false,
                    width: 960,
                    output: Some(shot_out_path.clone()),
                    clipboard: false,
                }),
                config_file: None,
                directory: None,
                private: false,
            },
            None,
            Some(cli_settings),
            true,
        ),
    );

    #[cfg(feature = "egui-wgpu")]
    {
        let summary =
            shot_res.expect("egui CLI screenshot on 404 thread recovered from FoolFuuka archive");
        assert_eq!(summary.board, "g");
        assert_eq!(summary.thread_no, 77700);
        assert!(shot_out_path.exists());
        let png_bytes = std::fs::read(&shot_out_path).expect("read screenshot PNG");
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::load_from_memory(&png_bytes).expect("decode screenshot PNG");
        assert!(
            (300..=960).contains(&decoded.width()) && decoded.height() >= 250,
            "tight-cropped CLI screenshot should fit content width: {}x{}",
            decoded.width(),
            decoded.height()
        );
    }
    #[cfg(not(feature = "egui-wgpu"))]
    {
        let err = shot_res.expect_err("glow-only egui build returns capability diagnostic");
        assert!(err.contains("wgpu"), "unexpected error: {err}");
    }
}

#[cfg(feature = "iced")]
#[tokio::test]
async fn test_iced_external_archive_404_provenance_subposts_toggle_readonly_destination_settings_and_cli_screenshot()
{
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_iced::scroll_ops::find_bounds;
    use scry_plugin_chan::cli::{CliArgs, CliCommand};
    use scry_plugin_chan::core::{PostStreamMessage, QuickReplyMessage};
    use scry_plugin_chan::model::settings::SettingsMessage;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::gui::components::thread_view::post_card_id;
    use scry_plugin_chan::model::session::{PostDestination, ThreadViewMode};
    use scry_plugin_chan::model::settings::{AppSettings, TestSandbox};
    use scry_plugin_chan::model::tab::{ChanTabKindExt, TabKind};
    use scry_plugin_chan::Message;

    let rig = spawn_loopback_404_and_foolfuuka();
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
        chan.settings.external_archives = vec![loopback_desu_provider(&rig.archive_base)];
        chan.settings_state.sync_from_settings(&chan.settings);
        chan.rebuild_repo_transport();
    }

    // 1. Fetch 404'd thread 77700 through `ChanRepository` (recovers from loopback FoolFuuka archive)
    //    and deliver `PreparedThreadLoaded` to `ChanIcedView`!
    let recovered = app
        .chan()
        .repo
        .scoped(false)
        .fetch_thread_prepared(
            "g",
            77700,
            None,
            scry_plugin_chan::model::api::RequestPriority::Interactive,
        )
        .await
        .expect("recover 404 thread from loopback FoolFuuka")
        .thread;
    assert!(
        rig.chan_hits.load(Ordering::SeqCst) >= 1 && rig.archive_hits.load(Ordering::SeqCst) >= 1,
        "expected loopback ChanSite 404 + FoolFuuka fallback hit"
    );
    assert_eq!(
        recovered.external_archive_source.as_deref(),
        Some("desuarchive.org")
    );
    assert!(recovered.external_archive_synced);

    let tab_id = app.add_tab(
        None,
        "/g/ - #77700",
        TabKind::thread("g", 77700, "Recovered Systems Thread", "4chan"),
    );
    let _ = app.select_tab(tab_id);
    let _ = app.send_thread_loaded(tab_id, Ok(recovered));
    {
        let st = app.tab_mut(tab_id);
        st.set_viewport_size(1280.0, 900.0);
    }

    assert!(
        app.is_node_dead(tab_id),
        "TabBadge on archive-recovered thread must carry 404 alert_label"
    );

    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("tiny-skia headless renderer");
    let win_size = Size::new(1280.0, 900.0);
    let viewport = Rectangle::with_size(win_size);

    let card_is_mounted = |app: &common::TestApp, stream_key: u64| -> bool {
        let mut root = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        let tree_size = tree.size;
        let mut finder = find_bounds(post_card_id(stream_key));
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

    let subpost_key = encode_archive_subpost_key(77702, 1);
    assert!(
        card_is_mounted(&app, 77700) && card_is_mounted(&app, subpost_key),
        "Both OP #77700 and ArchiveSubpost #77702,1 must mount with distinct collision-free keys in ChanIcedView"
    );

    // 2. Toggle `"Show archive-only replies"` in Iced -> hides and restores #77702,1!
    let _ = app.send(Message::Settings(SettingsMessage::ToggleShowArchiveSubposts));
    assert!(
        !card_is_mounted(&app, subpost_key),
        "Disabling 'Show archive-only replies' must hide ArchiveSubpost #77702,1 in ChanIcedView"
    );
    assert!(card_is_mounted(&app, 77702));

    let _ = app.send(Message::Settings(SettingsMessage::ToggleShowArchiveSubposts));
    assert!(
        card_is_mounted(&app, subpost_key),
        "Re-enabling 'Show archive-only replies' must restore ArchiveSubpost #77702,1 in ChanIcedView"
    );

    // 3. Quoting `#77702,1` on archive-recovered thread sets read-only `NewThread` destination and `>>77702,1`!
    let _ = app.send(Message::PostStream(PostStreamMessage::QuotePostInThread {
        board_code: "g".to_string(),
        thread_no: 77700,
        post_no: subpost_key,
    }));
    assert_eq!(
        app.tab(tab_id).draft().destination,
        Some(PostDestination::NewThread {
            board_code: "g".to_string(),
        })
    );
    assert!(app.tab(tab_id).draft().comment.contains(">>77702,1"));

    // 3b. Focusing root `ArchiveSubpost` `#77702,1`, expanding nested replies (`c`), stepping `J`/`K`
    //     through `navigate_nested`, and pressing `q` (`QuoteSelectedPost`) must use `stream_key()` (`>>77702,1`)!
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CommentChanged(
        String::new(),
    )));
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(2)));
    let _ = app.send(Message::CommandTriggered(ChanCommand::TogglePostNesting));
    let _ = app.send(Message::CommandTriggered(ChanCommand::NavigateNextNested));
    assert_eq!(
        app.tab(tab_id).focused_nested_path(),
        Some(&[subpost_key, 77702][..]),
        "NavigateNextNested (J) on root ArchiveSubpost #77702,1 must step into [subpost_key, 77702]"
    );
    let _ = app.send(Message::CommandTriggered(ChanCommand::NavigatePrevNested));
    assert_eq!(
        app.tab(tab_id).focused_nested_path(),
        None,
        "NavigatePrevNested (K) must step back to root ArchiveSubpost #77702,1"
    );
    let _ = app.send(Message::CommandTriggered(ChanCommand::QuoteSelectedPost));
    assert!(
        app.tab(tab_id).draft().comment.contains(">>77702,1"),
        "QuoteSelectedPost (q) on root ArchiveSubpost #77702,1 must insert >>77702,1, got: {:?}",
        app.tab(tab_id).draft().comment
    );

    // 4. Open dedicated `SettingsWindow` at `"chan:external_archives"` and lay out without panic/overflow!
    let _ = app.open_settings(Some("chan:external_archives"));
    let settings_wid = app.settings_window_id().expect("settings window open");
    {
        let mut settings_elem = app.view_window(settings_wid);
        let mut settings_tree = iced::advanced::widget::Tree::empty();
        settings_tree.diff(&mut settings_elem);
        settings_elem.layout(
            &mut settings_tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(920.0, 720.0)),
        );
    }

    // 5. CLI `screenshot` via Iced renderer on an un-cached 404'd thread via direct ExternalArchive post URL!
    let cli_sandbox = TestSandbox::new("iced_cli_screenshot_404_recovered");
    let shot_out_path = cli_sandbox.path().join("recovered_iced_shot.png");
    let cli_settings = AppSettings {
        enforce_rate_limits: false,
        storage_directory: cli_sandbox.path().join("archives"),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(ChanSite::custom(
            "loopback",
            &rig.chan_base,
            &rig.chan_base,
            &rig.chan_base,
        )),
        external_archives: vec![loopback_desu_provider(&rig.archive_base)],
        ..Default::default()
    };

    let post_url = format!("{}/g/post/77702/", rig.archive_base);
    let summary = scry_plugin_chan::gui::screenshot::execute_cli_screenshot_with_context_options(
        CliArgs {
            command: Some(CliCommand::Screenshot {
                target: post_url,
                posts: Vec::new(),
                mode: ThreadViewMode::All,
                expand_images: false,
                width: 960,
                output: Some(shot_out_path.clone()),
                clipboard: false,
            }),
            config_file: None,
            directory: None,
            private: false,
        },
        None,
        Some(cli_settings),
        true,
    )
    .await
    .expect("iced CLI screenshot on 404 thread recovered from FoolFuuka archive");

    assert_eq!(summary.board, "g");
    assert_eq!(summary.thread_no, 77700);
    assert!(shot_out_path.exists());
    let png_bytes = std::fs::read(&shot_out_path).expect("read iced screenshot PNG");
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let decoded = image::load_from_memory(&png_bytes).expect("decode iced screenshot PNG");
    assert!(
        (300..=960).contains(&decoded.width()) && decoded.height() >= 250,
        "tight-cropped CLI screenshot should fit content width: {}x{}",
        decoded.width(),
        decoded.height()
    );
}

#[cfg(feature = "iced")]
#[tokio::test]
async fn test_cli_screenshot_warm_404_catchup_finds_tail_post_and_honors_auto_archive_false() {
    use scry_plugin_chan::cli::{CliArgs, CliCommand};
    use scry_plugin_chan::model::api::post::{Post, Thread};
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::session::ThreadViewMode;
    use scry_plugin_chan::model::settings::{AppSettings, TestSandbox};

    let rig = spawn_loopback_404_and_foolfuuka();

    // Part 1: Previously cached live thread `/g/77700` containing ONLY `[OP #77700]` on disk!
    // `ChanSite` now returns 404 while FoolFuuka archive has tail reply `#77703`.
    // Running CLI `screenshot /g/77700 --posts 77703` MUST perform warm-404 catch-up and find `#77703`!
    let warm_sandbox = TestSandbox::new("cli_shot_warm_404_tail");
    let warm_storage_dir = warm_sandbox.path().join("archives");
    let warm_store = ArchiveStore::new(&warm_storage_dir);
    warm_store
        .save_thread(
            "g",
            77700,
            &Thread {
                posts: vec![Post {
                    no: 77700,
                    resto: 0,
                    time: 1_710_000_000,
                    name: "Anonymous".into(),
                    com: Some("Early cached OP before 404".into()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .expect("seed early cached live thread");

    let warm_out_png = warm_sandbox.path().join("warm_tail_77702.png");
    let warm_settings = AppSettings {
        archive_override: scry_core::PluginArchiveOverride::custom(scry_core::ArchiveSettings {
            retention_policy: scry_core::RetentionPolicy::ArchiveEverything,
            ..Default::default()
        }),
        enforce_rate_limits: false,
        storage_directory: warm_storage_dir.clone(),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(ChanSite::custom(
            "loopback",
            &rig.chan_base,
            &rig.chan_base,
            &rig.chan_base,
        )),
        external_archives: vec![loopback_desu_provider(&rig.archive_base)],
        ..Default::default()
    };

    let warm_summary = scry_plugin_chan::gui::screenshot::execute_cli_screenshot_with_context_options(
        CliArgs {
            command: Some(CliCommand::Screenshot {
                target: "/g/77700".to_string(),
                posts: vec![77703],
                mode: ThreadViewMode::All,
                expand_images: false,
                width: 960,
                output: Some(warm_out_png.clone()),
                clipboard: false,
            }),
            config_file: None,
            directory: None,
            private: false,
        },
        None,
        Some(warm_settings),
        true,
    )
    .await
    .expect("CLI screenshot on warm-404 cached thread must catch up tail post #77703");

    assert_eq!(warm_summary.post_count, 1);
    assert!(warm_out_png.exists());
    let updated_cached = warm_store.load_thread("g", 77700).expect("updated cached");
    assert!(updated_cached.is_dead() && updated_cached.external_archive_synced);
    assert!(updated_cached.find_post(77703).is_some());

    // Part 2: When `settings.auto_archive == false` and the thread is NOT already archived on disk,
    // CLI `screenshot` must render using an ephemeral temp directory and NOT write thread.json/media/archive.db into `storage_directory`!
    let eph_sandbox = TestSandbox::new("cli_shot_auto_archive_false");
    let untouched_storage_dir = eph_sandbox.path().join("untouched_archives");
    let eph_out_png = eph_sandbox.path().join("ephemeral_shot.png");
    let no_arch_settings = AppSettings {
        archive_override: scry_core::PluginArchiveOverride::custom(scry_core::ArchiveSettings {
            retention_policy: scry_core::RetentionPolicy::ArchivedOnly,
            ..Default::default()
        }),
        enforce_rate_limits: false,
        storage_directory: untouched_storage_dir.clone(),
        site_registry: scry_plugin_chan::model::api::SiteRegistry::with_default_site(ChanSite::custom(
            "loopback",
            &rig.chan_base,
            &rig.chan_base,
            &rig.chan_base,
        )),
        external_archives: vec![loopback_desu_provider(&rig.archive_base)],
        ..Default::default()
    };

    let eph_summary = scry_plugin_chan::gui::screenshot::execute_cli_screenshot_with_context_options(
        CliArgs {
            command: Some(CliCommand::Screenshot {
                target: "/g/77700".to_string(),
                posts: vec![77700],
                mode: ThreadViewMode::All,
                expand_images: true,
                width: 960,
                output: Some(eph_out_png.clone()),
                clipboard: false,
            }),
            config_file: None,
            directory: None,
            private: false,
        },
        None,
        Some(no_arch_settings),
        true,
    )
    .await
    .expect("CLI screenshot with auto_archive=false must succeed");

    assert_eq!(eph_summary.post_count, 1);
    assert!(eph_out_png.exists());
    let untouched_store = ArchiveStore::new(&untouched_storage_dir);
    assert!(
        !untouched_storage_dir.exists()
            || (untouched_store.find_thread_dir("g", 77700).is_none()
                && !untouched_storage_dir.join("archive.db").exists()),
        "CLI screenshot with auto_archive=false must NEVER persist new thread folders or archive.db into storage_directory"
    );
}

}
