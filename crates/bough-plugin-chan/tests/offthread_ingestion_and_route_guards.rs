use std::time::{Duration, Instant};

use bough_core::{
    KeyModifiers, NavAction, ShellSettings, ShellTabKind, Size2D, SubtreeDropPos, TabModifyOp,
    WindowGeometry,
};
use bough_plugin_chan::core::QuickReplyMessage;
use bough_plugin_chan::model::api::endpoint::ChanSite;
use bough_plugin_chan::model::api::external_archive::ExternalArchiveProvider;
use bough_plugin_chan::model::api::post::Post;
use bough_plugin_chan::model::api::posting::PostSubmissionOutcome;
use bough_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG};
use bough_plugin_chan::model::settings::TestSandbox;
use bough_plugin_chan::model::tab::ChanRoute;
use bough_plugin_chan::{CHAN_PLUGIN_ID, ChanCore, Message};
use bough_runtime::{
    MediaStore, PluginCore, PluginOutcome, PluginRoute, PluginUpdateContext, RouterMessage,
    RuntimeRouter, RuntimeWindowId, ShellProfile, ShellWorkspace,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn read_http_request_head(stream: &mut tokio::net::TcpStream) -> String {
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

fn parse_request_path(req: &str) -> String {
    req.lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string()
}

async fn spawn_ingestion_loopback_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{}", addr);

    let handle = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let req = read_http_request_head(&mut socket).await;
                let path = parse_request_path(&req);

                if path.ends_with(".jpg") || path.ends_with(".png") {
                    let body = VALID_1X1_JPEG;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(body).await;
                    return;
                }

                let body_opt: Option<String> = match path.as_str() {
                    "/g/thread/100.json" => Some(
                        r#"{"posts":[
                            {"no":100,"resto":0,"time":1710000000,"name":"Anonymous","sub":"Thread 100","com":"OP 100","tim":1710000000111,"ext":".jpg","fsize":1024,"w":100,"h":100,"tn_w":50,"tn_h":50},
                            {"no":101,"resto":100,"time":1710000010,"name":"Anonymous","com":"&gt;&gt;100 Reply 101"},
                            {"no":102,"resto":100,"time":1710000020,"name":"Anonymous","com":"&gt;&gt;101 Reply 102"}
                        ]}"#
                        .to_string(),
                    ),
                    "/g/thread/200.json" => Some(
                        r#"{"posts":[
                            {"no":200,"resto":0,"time":1710000200,"name":"Anonymous","sub":"Thread 200","com":"OP 200"},
                            {"no":201,"resto":200,"time":1710000210,"name":"Anonymous","com":"&gt;&gt;200 Reply 201"}
                        ]}"#
                        .to_string(),
                    ),
                    "/v/thread/300.json" => Some(
                        r#"{"posts":[
                            {"no":300,"resto":0,"time":1710000300,"name":"Anonymous","sub":"Vidya 300","com":"OP 300","tim":1710000300111,"ext":".jpg","fsize":1024,"w":100,"h":100,"tn_w":50,"tn_h":50},
                            {"no":301,"resto":300,"time":1710000310,"name":"Anonymous","com":"&gt;&gt;300 Reply 301"}
                        ]}"#
                        .to_string(),
                    ),
                    "/g/1.json" => Some(
                        r#"{"threads":[{"posts":[
                            {"no":1100,"resto":0,"time":1710000000,"name":"Anonymous","sub":"Board Page 1 OP","com":"Page 1 body","tim":1710001100111,"ext":".jpg","fsize":1024,"w":100,"h":100,"tn_w":50,"tn_h":50},
                            {"no":1101,"resto":1100,"time":1710000005,"name":"Anonymous","com":"Preview reply","tim":1710001101111,"ext":".jpg","fsize":1024,"w":100,"h":100,"tn_w":50,"tn_h":50}
                        ]}]}"#
                        .to_string(),
                    ),
                    "/g/2.json" => Some(
                        r#"{"threads":[{"posts":[
                            {"no":2200,"resto":0,"time":1710002200,"name":"Anonymous","sub":"Board Page 2 OP","com":"Page 2 body"}
                        ]}]}"#
                        .to_string(),
                    ),
                    "/g/catalog.json" => Some(
                        r#"[{"page":1,"threads":[
                            {"no":100,"time":1710000000,"name":"Anonymous","sub":"Cat 100","com":"Catalog OP 100","tim":1710000000111,"ext":".jpg","replies":2,"images":1}
                        ]}]"#
                        .to_string(),
                    ),
                    "/v/catalog.json" => Some(
                        r#"[{"page":1,"threads":[
                            {"no":300,"time":1710000300,"name":"Anonymous","sub":"Cat 300","com":"Catalog OP 300","replies":1,"images":1}
                        ]}]"#
                        .to_string(),
                    ),
                    p if p.starts_with("/_/api/chan/post/") && p.contains("num=501") => Some(
                        r#"{"num":"501","subnum":"0","thread_num":"500","op":"0","timestamp":1710000501,"name":"Anonymous","comment_processed":"&gt;&gt;500 Archive post 501"}"#
                            .to_string(),
                    ),
                    p if p.starts_with("/_/api/chan/thread/") && p.contains("num=500") => Some(
                        r#"{"500":{"op":{"num":"500","subnum":"0","thread_num":"500","op":"1","timestamp":1710000500,"title":"Archived 500","name":"Anonymous","comment_processed":"OP 500"},"posts":{"501":{"num":"501","subnum":"0","thread_num":"500","op":"0","timestamp":1710000501,"name":"Anonymous","comment_processed":"&gt;&gt;500 Archive post 501"}}}}"#
                            .to_string(),
                    ),
                    _ => None,
                };

                if let Some(body) = body_opt {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else {
                    let _ = socket
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            });
        }
    });

    (base_url, handle)
}

struct LoopbackChanHarness {
    pub _sandbox: TestSandbox,
    pub shell_settings: ShellSettings,
    pub workspace: ShellWorkspace,
    pub win_id: RuntimeWindowId,
    pub media: MediaStore,
    pub router: RuntimeRouter,
    pub base_url: String,
    pub _server: tokio::task::JoinHandle<()>,
}

impl LoopbackChanHarness {
    async fn new(name: &str) -> Self {
        let (base_url, server) = spawn_ingestion_loopback_server().await;
        let sandbox = TestSandbox::new(name);
        let profile = ShellProfile::sandboxed("bough", "Bough", false, &sandbox);
        let shell_settings = ShellSettings::default();
        let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
        let _ = router.init_all(&profile, &shell_settings);

        {
            let chan = router
                .plugin_mut::<ChanCore>(CHAN_PLUGIN_ID)
                .expect("chan plugin");
            chan.settings.set_default_site_config(ChanSite::custom(
                "loopback",
                &base_url,
                &base_url,
                &base_url,
            ));
            chan.settings.enforce_rate_limits = false;
            chan.settings.chan_api_min_interval_ms = 0;
            chan.settings.archive_api_min_interval_ms = 0;
            let addr_host = base_url.trim_start_matches("http://").to_string();
            chan.settings.external_archives = vec![ExternalArchiveProvider {
                id: "loopback_arch".to_string(),
                name: "LoopbackArchive".to_string(),
                kind: bough_plugin_chan::model::api::external_archive::ExternalArchiveKind::FoolFuuka,
                domain: addr_host,
                base_url: base_url.clone(),
                boards: vec!["g".to_string()],
                files: vec!["g".to_string()],
                enabled: true,
                min_interval_ms_override: Some(0),
            }];
            chan.settings_state.sync_from_settings(&chan.settings);
            chan.rebuild_repo_transport();
        }

        let win_id = RuntimeWindowId::unique();
        let mut workspace = ShellWorkspace::new();
        let mut init_tree = bough_core::TabTree::new();
        init_tree.add_tab(None, "Blank".to_string(), ShellTabKind::Blank);
        let fx = workspace.open_window(
            win_id,
            init_tree,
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
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        );

        Self {
            _sandbox: sandbox,
            shell_settings,
            workspace,
            win_id,
            media,
            router,
            base_url,
            _server: server,
        }
    }

    fn ctx(&self) -> PluginUpdateContext {
        let active_tab = self
            .workspace
            .window(self.win_id)
            .and_then(|w| w.active_tab_id());
        let is_private = self
            .workspace
            .window(self.win_id)
            .is_some_and(|w| w.tab_tree().is_private_context(active_tab));
        PluginUpdateContext {
            active_tab,
            is_private,
            current_window: Some(self.win_id),
            window_size: Size2D::new(1280.0, 840.0),
            modifiers: KeyModifiers::EMPTY,
        }
    }

    fn chan_route(&self, route: ChanRoute) -> PluginRoute {
        let meta = self
            .router
            .plugin::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan")
            .route_meta(&route);
        PluginRoute::from_typed(CHAN_PLUGIN_ID, meta, &route).expect("PluginRoute::from_typed")
    }

    fn navigate_tab_in_place(
        &mut self,
        tab_id: u64,
        route: ChanRoute,
        title: &str,
    ) -> Vec<PluginOutcome<PluginRoute, RouterMessage>> {
        let pr = self.chan_route(route);
        let fx = self.workspace.modify_tab_by_id(
            tab_id,
            TabModifyOp::UpdateRouteInPlace {
                tab_id,
                title: Some(title.to_string()),
                kind: ShellTabKind::View(pr),
                record_history: true,
            },
        );
        self.router
            .reconcile(
                &self.workspace,
                &fx,
                KeyModifiers::EMPTY,
                &mut self.media,
                &self.shell_settings,
                true,
            )
            .into_iter()
            .map(|(_, o)| o)
            .collect()
    }

    async fn pump_outcomes(
        &mut self,
        outcomes: Vec<PluginOutcome<PluginRoute, RouterMessage>>,
    ) {
        let mut queue = outcomes;
        while let Some(out) = queue.pop() {
            for upd in &out.route_updates {
                let fx = self.workspace.modify_tab_by_id(
                    upd.tab_id,
                    TabModifyOp::UpdateRouteInPlace {
                        tab_id: upd.tab_id,
                        title: upd.new_title.clone(),
                        kind: ShellTabKind::View(upd.route.clone()),
                        record_history: upd.record_history,
                    },
                );
                let _ = self.router.reconcile(
                    &self.workspace,
                    &fx,
                    KeyModifiers::EMPTY,
                    &mut self.media,
                    &self.shell_settings,
                    true,
                );
            }
            for (tid, badge) in &out.badge_updates {
                let _ = self.workspace.modify_tab_by_id(
                    *tid,
                    TabModifyOp::SetBadge {
                        tab_id: *tid,
                        badge: badge.clone(),
                    },
                );
            }
            for (tid, title) in &out.title_updates {
                let _ = self.workspace.modify_tab_by_id(
                    *tid,
                    TabModifyOp::Rename {
                        tab_id: *tid,
                        title: title.clone(),
                    },
                );
            }
            let msgs = out.tasks.collect_all().await;
            for rmsg in msgs {
                let ctx = self.ctx();
                let next = self
                    .router
                    .update_plugin(&self.workspace, ctx, &mut self.media, rmsg);
                queue.push(next);
            }
        }
    }
}

#[tokio::test]
async fn test_stale_route_stamped_payloads_dropped_after_rapid_navigation_across_all_views() {
    let mut h = LoopbackChanHarness::new("stale_route_stamped_payloads").await;
    let t1 = h
        .workspace
        .window(h.win_id)
        .and_then(|w| w.active_tab_id())
        .expect("initial tab");

    // 1A. Thread #100 in-flight fetch -> rapid navigation to Thread #200 -> late #100 arrival dropped!
    let outs_100 = h.navigate_tab_in_place(
        t1,
        ChanRoute::Thread {
            board_code: "g".to_string(),
            thread_no: 100,
            title: String::new(),
            site: "loopback".to_string(),
        },
        "/g/ - #100",
    );
    let outs_200 = h.navigate_tab_in_place(
        t1,
        ChanRoute::Thread {
            board_code: "g".to_string(),
            thread_no: 200,
            title: String::new(),
            site: "loopback".to_string(),
        },
        "/g/ - #200",
    );
    h.pump_outcomes(outs_200).await;
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(t1))
            .and_then(|s| s.thread_data())
            .and_then(|td| td.op().map(|p| p.no)),
        Some(200)
    );

    // Deliver stale #100 fetch completion after #200 is active
    h.pump_outcomes(outs_100).await;
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(t1))
            .and_then(|s| s.thread_data())
            .and_then(|td| td.op().map(|p| p.no)),
        Some(200),
        "Stale Thread #100 fetch completion must NOT overwrite Thread #200 state"
    );

    // 1B. AutoUpdateTick on Thread #200 -> rapid navigation to /g/catalog -> late auto-update dropped!
    {
        let st = h
            .router
            .plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("tabs")
            .get_mut(t1)
            .expect("t1 state");
        st.set_last_refresh_at(Instant::now() - Duration::from_secs(600));
        st.set_auto_update_override(Some(true));
    }
    let ctx = h.ctx();
    let out_auto_200 = h.router.update_plugin(
        &h.workspace,
        ctx,
        &mut h.media,
        RouterMessage::new(CHAN_PLUGIN_ID, Message::AutoUpdateTick),
    );
    let outs_cat = h.navigate_tab_in_place(
        t1,
        ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "loopback".to_string(),
        },
        "/g/ - Catalog",
    );
    h.pump_outcomes(outs_cat).await;
    assert!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(t1))
            .and_then(|s| s.catalog_data())
            .is_some()
    );

    h.pump_outcomes(vec![out_auto_200]).await;
    let s_after_auto = h
        .router
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|tabs| tabs.get(t1))
        .expect("t1 state");
    assert!(
        s_after_auto.catalog_data().is_some() && s_after_auto.thread_data().is_none(),
        "Stale AutoUpdateTick from Thread #200 must NOT overwrite Catalog route session"
    );

    // 1C. Board page 1 -> rapid navigation to Board page 2, and Catalog -> rapid navigation to Board page 2
    let outs_board_p1 = h.navigate_tab_in_place(
        t1,
        ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "loopback".to_string(),
        },
        "/g/ - Board",
    );
    let outs_board_p2 = h.navigate_tab_in_place(
        t1,
        ChanRoute::Board {
            board_code: "g".to_string(),
            page: 2,
            site: "loopback".to_string(),
        },
        "/g/ - Page 2",
    );
    h.pump_outcomes(outs_board_p2).await;
    h.pump_outcomes(outs_board_p1).await;
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(t1))
            .and_then(|s| s.board_data())
            .and_then(|b| b.threads.first())
            .and_then(|t| t.op().map(|p| p.no)),
        Some(2200),
        "Stale Board page 1 payload must NOT overwrite Board page 2"
    );

    let outs_cat_stale = h.navigate_tab_in_place(
        t1,
        ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "loopback".to_string(),
        },
        "/g/ - Catalog",
    );
    let outs_back_b2 = h.navigate_tab_in_place(
        t1,
        ChanRoute::Board {
            board_code: "g".to_string(),
            page: 2,
            site: "loopback".to_string(),
        },
        "/g/ - Page 2",
    );
    h.pump_outcomes(outs_back_b2).await;
    h.pump_outcomes(outs_cat_stale).await;
    assert_eq!(
        h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(t1))
            .and_then(|s| s.board_data())
            .and_then(|b| b.threads.first())
            .and_then(|t| t.op().map(|p| p.no)),
        Some(2200),
        "Stale Catalog payload must NOT overwrite Board page 2"
    );

    // 1D. FoolFuuka post URL (`/g/post/501/`) -> rapid navigation to `/v/catalog` -> late resolution dropped!
    let post_url = format!("{}/g/post/501/", h.base_url);
    let (nav_post_url, _) = h
        .router
        .parse_url(&post_url, None, false, &h.shell_settings, false)
        .expect("claim post URL");
    let post_route = match nav_post_url {
        NavAction::FocusOrOpen { route, .. } => route
            .typed::<ChanRoute>()
            .expect("typed ChanRoute")
            .clone(),
        other => panic!("expected FocusOrOpen, got {other:?}"),
    };
    let outs_post_url = h.navigate_tab_in_place(t1, post_route, "/g/ - #501");
    let outs_v_cat = h.navigate_tab_in_place(
        t1,
        ChanRoute::Catalog {
            board_code: "v".to_string(),
            site: "loopback".to_string(),
        },
        "/v/ - Catalog",
    );
    h.pump_outcomes(outs_v_cat).await;
    h.pump_outcomes(outs_post_url).await;
    let active_route = h
        .workspace
        .get_tab(t1)
        .and_then(|n| n.kind.as_view())
        .and_then(|pr| pr.typed::<ChanRoute>());
    assert!(
        matches!(active_route, Some(ChanRoute::Catalog { board_code, .. }) if board_code == "v"),
        "Stale ArchivePost resolution must NOT rewrite navigated tab route back to /g/500, got {active_route:?}"
    );

    // 1E. Container fetch -> child removed mid-flight -> stale 2-child container payload dropped!
    let r_100 = h.chan_route(ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 100,
        title: String::new(),
        site: "loopback".to_string(),
    });
    let r_200 = h.chan_route(ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 200,
        title: String::new(),
        site: "loopback".to_string(),
    });
    let c_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddContainer {
            parent_id: None,
            title: "Group".to_string(),
            select: false,
        },
    );
    let container_id = c_fx.affected_tab.expect("container");
    let ch1_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "/g/100".to_string(),
            kind: ShellTabKind::View(r_100),
            force_private: false,
            select: false,
        },
    );
    let c_child_100 = ch1_fx.affected_tab.expect("ch1");
    let ch2_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "/g/200".to_string(),
            kind: ShellTabKind::View(r_200),
            force_private: false,
            select: false,
        },
    );
    let _c_child_200 = ch2_fx.affected_tab.expect("ch2");
    let sel_fx = h
        .workspace
        .modify_tab(h.win_id, TabModifyOp::Select(container_id));
    let outs_cont_both: Vec<_> = h
        .router
        .reconcile(
            &h.workspace,
            &sel_fx,
            KeyModifiers::EMPTY,
            &mut h.media,
            &h.shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();

    // Remove child_100 before `outs_cont_both` completes
    let close_fx = h.workspace.close_tab(c_child_100);
    let outs_cont_single: Vec<_> = h
        .router
        .reconcile(
            &h.workspace,
            &close_fx,
            KeyModifiers::EMPTY,
            &mut h.media,
            &h.shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    h.pump_outcomes(outs_cont_single).await;
    h.pump_outcomes(outs_cont_both).await;

    let merged_threads: Vec<u64> = h
        .router
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|tabs| tabs.get(container_id))
        .map(|s| s.merged_posts().iter().map(|m| m.thread_no).collect())
        .unwrap_or_default();
    assert!(
        !merged_threads.is_empty() && merged_threads.iter().all(|&tno| tno == 200),
        "Stale 2-child Container fetch must NOT overwrite updated single-child Container stream, got {merged_threads:?}"
    );
}

#[tokio::test]
async fn test_offthread_ingestion_warms_indices_thumbnails_and_merges_you_and_ghost_posts_across_views() {
    let mut h = LoopbackChanHarness::new("offthread_ingestion_all_views").await;
    let storage_dir = h
        .router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .settings
        .storage_directory
        .clone();
    let store = ArchiveStore::new(&storage_dir);

    // Seed SQLite (You) posts and local board-index thumbnails so background tasks resolve/promote them off-thread
    store.record_user_post("g", 100, 100, "pw_op");
    store.record_user_post("g", 100, 101, "pw_101");
    store.record_user_post("v", 300, 300, "pw_v300");

    let op_100 = Post {
        no: 100,
        time: 1_710_000_000,
        tim: Some(1_710_000_000_111),
        ext: Some(".jpg".to_string()),
        ..Default::default()
    };
    let b_op_1100 = Post {
        no: 1100,
        time: 1_710_000_000,
        tim: Some(1_710_001_100_111),
        ext: Some(".jpg".to_string()),
        ..Default::default()
    };
    let b_rep_1101 = Post {
        no: 1101,
        resto: 1100,
        time: 1_710_000_005,
        tim: Some(1_710_001_101_111),
        ext: Some(".jpg".to_string()),
        ..Default::default()
    };
    store
        .write_media_file(&store.board_thumbnail_save_path("g", &op_100), VALID_1X1_JPEG)
        .expect("write op_100 board thumb");
    store
        .write_media_file(
            &store.board_thumbnail_save_path("g", &b_op_1100),
            VALID_1X1_JPEG,
        )
        .expect("write b_op_1100 thumb");
    store
        .write_media_file(
            &store.board_thumbnail_save_path("g", &b_rep_1101),
            VALID_1X1_JPEG,
        )
        .expect("write b_rep_1101 thumb");

    let t1 = h
        .workspace
        .window(h.win_id)
        .and_then(|w| w.active_tab_id())
        .expect("t1");

    // 1. Cold Thread activation: must NOT run synchronous SQLite load on UI thread before background task finishes!
    let mut outs_thread = h.navigate_tab_in_place(
        t1,
        ChanRoute::Thread {
            board_code: "g".to_string(),
            thread_no: 100,
            title: String::new(),
            site: "loopback".to_string(),
        },
        "/g/ - #100",
    );
    assert!(
        !h.router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(t1))
            .is_some_and(|s| s.you_posts_loaded()),
        "Cold TabActivated must defer SQLite (You) query to background task instead of blocking UI thread"
    );

    // Run the background fetch + spawn_blocking preparation to completion BEFORE delivering to ChanCore::update
    let out_thread = outs_thread.pop().expect("thread outcome");
    let prepared_msgs = out_thread.tasks.collect_all().await;
    assert_eq!(prepared_msgs.len(), 1);

    // While the background task was in flight (before arrival on UI thread):
    // - User unmarks #101 via ToggleYouPost
    // - User marks #102 via ToggleYouPost
    // - User submits reply #105
    // - Write #999 directly to SQLite AFTER the background worker already finished to prove UI arrival does NOT re-query SQLite!
    let ctx = h.ctx();
    let _ = h.router.update_plugin(
        &h.workspace,
        ctx,
        &mut h.media,
        RouterMessage::new(
            CHAN_PLUGIN_ID,
            Message::QuickReplyForTab(
                t1,
                QuickReplyMessage::ToggleYouPost {
                    post_no: 101,
                    board_code: "g".to_string(),
                    thread_no: 100,
                },
            ),
        ),
    );
    let ctx = h.ctx();
    let _ = h.router.update_plugin(
        &h.workspace,
        ctx,
        &mut h.media,
        RouterMessage::new(
            CHAN_PLUGIN_ID,
            Message::QuickReplyForTab(
                t1,
                QuickReplyMessage::ToggleYouPost {
                    post_no: 102,
                    board_code: "g".to_string(),
                    thread_no: 100,
                },
            ),
        ),
    );
    {
        let st = h
            .router
            .plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("tabs")
            .get_mut(t1)
            .expect("t1 state");
        st.apply_submission_outcome(
            Ok(&PostSubmissionOutcome {
                board: "g".to_string(),
                thread_no: 100,
                post_no: 105,
                set_cookies: Vec::new(),
            }),
            "pw_105",
            false,
        );
    }
    store.record_user_post("g", 100, 999, "written_after_bg_task");

    for rmsg in prepared_msgs {
        let ctx = h.ctx();
        let next = h
            .router
            .update_plugin(&h.workspace, ctx, &mut h.media, rmsg);
        h.pump_outcomes(vec![next]).await;
    }

    {
        let chan = h.router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        let st = h
            .router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(t1))
            .expect("t1 state");
        let td = st.thread_data().expect("thread 100 loaded");
        assert!(
            td.is_index_warmed(),
            "Thread arriving from background fetch must already have its O(1) index warmed"
        );
        assert!(
            chan.repo
                .peek_media(
                    false,
                    bough_plugin_chan::model::repository::MediaQuery::ThreadThumbnail {
                        board: "g",
                        thread_no: 100,
                        post: &op_100,
                    },
                )
                .is_some(),
            "Background thread ingestion must resolve/promote thumbnails into ArchiveStore cache off-thread"
        );
        assert!(st.is_you_post(100), "Background SQLite (You) #100 must be merged");
        assert!(
            !st.is_you_post(101),
            "In-flight ToggleYou unmark of #101 must NOT be clobbered by background SQLite snapshot"
        );
        assert!(
            st.is_you_post(102),
            "In-flight ToggleYou mark of #102 must survive background SQLite merge"
        );
        assert!(
            st.is_you_post(105),
            "In-flight submitted post #105 must survive background SQLite merge"
        );
        assert!(
            !st.is_you_post(999),
            "Prepared Thread arrival must NOT synchronously re-query SQLite on the UI thread"
        );
    }

    // 2. Board & Catalog background ingestion warms preview reply thumbnails and SQLite (You) off-thread
    let pr_board = h.chan_route(ChanRoute::Board {
        board_code: "g".to_string(),
        page: 1,
        site: "loopback".to_string(),
    });
    let b_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/".to_string(),
            kind: ShellTabKind::View(pr_board),
            force_private: false,
            select: true,
        },
    );
    let b_tid = b_fx.affected_tab.expect("board tab");
    let outs_board: Vec<_> = h
        .router
        .reconcile(
            &h.workspace,
            &b_fx,
            KeyModifiers::EMPTY,
            &mut h.media,
            &h.shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    h.pump_outcomes(outs_board).await;
    {
        let chan = h.router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        assert!(
            chan.repo
                .peek_media(
                    false,
                    bough_plugin_chan::model::repository::MediaQuery::BoardThumbnail {
                        board: "g",
                        post: &b_op_1100,
                    },
                )
                .is_some()
                && chan
                    .repo
                    .peek_media(
                        false,
                        bough_plugin_chan::model::repository::MediaQuery::BoardThumbnail {
                            board: "g",
                            post: &b_rep_1101,
                        },
                    )
                    .is_some(),
            "Background Board fetch must warm both OP and preview reply thumbnails off-thread"
        );
        let b_st = h
            .router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(b_tid))
            .expect("board state");
        assert!(b_st.you_posts_loaded() && b_st.is_you_post(999));
        let b_page = b_st.board_data().expect("board page data");
        assert!(!b_page.threads.is_empty());
        assert!(
            b_page.threads.iter().all(|t| t.is_index_warmed()),
            "fetch_board must warm ThreadIndex on all preview threads off-thread"
        );
    }

    // 3. Container (`PluginMerged` + `UnifiedFeed`) warms child threads and multi-board SQLite (You) off-thread
    let r_v300 = h.chan_route(ChanRoute::Thread {
        board_code: "v".to_string(),
        thread_no: 300,
        title: String::new(),
        site: "loopback".to_string(),
    });
    let mc_fx = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddContainer {
            parent_id: None,
            title: "MultiBoard".to_string(),
            select: false,
        },
    );
    let cont_id = mc_fx.affected_tab.expect("cont_id");
    let _ = h.workspace.modify_tab(
        h.win_id,
        TabModifyOp::AddTab {
            parent_id: Some(cont_id),
            title: "/v/300".to_string(),
            kind: ShellTabKind::View(r_v300),
            force_private: false,
            select: false,
        },
    );
    let _ = h
        .workspace
        .move_subtree(t1, h.win_id, SubtreeDropPos::Into(cont_id));
    let sel_mc = h
        .workspace
        .modify_tab(h.win_id, TabModifyOp::Select(cont_id));
    let outs_mc: Vec<_> = h
        .router
        .reconcile(
            &h.workspace,
            &sel_mc,
            KeyModifiers::EMPTY,
            &mut h.media,
            &h.shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    h.pump_outcomes(outs_mc).await;
    {
        let c_st = h
            .router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|tabs| tabs.get(cont_id))
            .expect("container state");
        assert!(c_st.you_posts_loaded());
        assert!(
            c_st.is_you_post_on_board("", "v", 300),
            "Container background fetch must load /v/ child thread SQLite (You) off-thread"
        );
        assert!(
            c_st.is_you_post_on_board("", "g", 100),
            "Container background fetch must load /g/ child thread SQLite (You) off-thread"
        );
        let tree = h
            .workspace
            .window(h.win_id)
            .expect("window")
            .tab_tree();
        let (feed, _unprojected) = h.router.collect_feed_items(
            &h.workspace,
            tree,
            cont_id,
            &h.media,
            &h.shell_settings,
            true,
        );
        assert!(
            !feed.is_empty()
                && feed.iter().any(|item| item.is_highlighted)
                && feed.iter().any(|item| item.thumbnail_path.is_some()),
            "UnifiedFeed container projection must surface pre-warmed cached thumbnails and (You) highlights without UI-thread disk I/O"
        );
    }

    // 4. PrivateTab isolation: warms Thread index & keeps in-RAM (You) across AutoUpdateTick with zero disk/DB writes
    let priv_sandbox = TestSandbox::new("private_tab_offthread_zero_disk");
    let priv_profile = ShellProfile::sandboxed("bough", "Bough", false, &priv_sandbox);
    let mut priv_router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = priv_router.init_all(&priv_profile, &h.shell_settings);
    let priv_storage = {
        let chan = priv_router
            .plugin_mut::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan");
        chan.settings.set_default_site_config(ChanSite::custom(
            "loopback",
            &h.base_url,
            &h.base_url,
            &h.base_url,
        ));
        chan.settings.enforce_rate_limits = false;
        chan.settings.chan_api_min_interval_ms = 0;
        chan.rebuild_repo_transport();
        chan.settings.storage_directory.clone()
    };
    let priv_win = RuntimeWindowId::unique();
    let mut priv_ws = ShellWorkspace::new();
    let mut priv_tree = bough_core::TabTree::new_private_window();
    let pr_100 = h.chan_route(ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 100,
        title: String::new(),
        site: "loopback".to_string(),
    });
    let priv_tid = priv_tree.add_tab(None, "/g/100".to_string(), ShellTabKind::View(pr_100));
    let p_fx = priv_ws.open_window(
        priv_win,
        priv_tree,
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        true,
    );
    let mut priv_media = MediaStore::new();
    let p_outs: Vec<_> = priv_router
        .reconcile(
            &priv_ws,
            &p_fx,
            KeyModifiers::EMPTY,
            &mut priv_media,
            &h.shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    let p_ctx = PluginUpdateContext {
        active_tab: Some(priv_tid),
        is_private: true,
        current_window: Some(priv_win),
        window_size: Size2D::new(1280.0, 840.0),
        modifiers: KeyModifiers::EMPTY,
    };
    for po in p_outs {
        for rmsg in po.tasks.collect_all().await {
            let _ = priv_router.update_plugin(&priv_ws, p_ctx, &mut priv_media, rmsg);
        }
    }
    let _ = priv_router.update_plugin(
        &priv_ws,
        p_ctx,
        &mut priv_media,
        RouterMessage::new(
            CHAN_PLUGIN_ID,
            Message::QuickReplyForTab(
                priv_tid,
                QuickReplyMessage::ToggleYouPost {
                    post_no: 100,
                    board_code: "g".to_string(),
                    thread_no: 100,
                },
            ),
        ),
    );
    {
        let pst = priv_router
            .plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("tabs")
            .get_mut(priv_tid)
            .expect("priv state");
        assert!(pst.thread_data().expect("priv thread").is_index_warmed());
        assert!(pst.is_you_post(100));
        pst.set_last_refresh_at(Instant::now() - Duration::from_secs(600));
        pst.set_auto_update_override(Some(true));
    }
    let p_auto = priv_router.update_plugin(
        &priv_ws,
        p_ctx,
        &mut priv_media,
        RouterMessage::new(CHAN_PLUGIN_ID, Message::AutoUpdateTick),
    );
    for rmsg in p_auto.tasks.collect_all().await {
        let _ = priv_router.update_plugin(&priv_ws, p_ctx, &mut priv_media, rmsg);
    }
    assert!(
        priv_router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(priv_tid))
            .is_some_and(|s| s.is_you_post(100)),
        "PrivateTab in-memory (You) must survive background AutoUpdateTick"
    );

    // PrivateTab Board fetch also warms preview Thread indices off-thread without ArchiveStore
    let pr_priv_board = h.chan_route(ChanRoute::Board {
        board_code: "g".to_string(),
        page: 1,
        site: "loopback".to_string(),
    });
    let pb_fx = priv_ws.modify_tab(
        priv_win,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "Private /g/".to_string(),
            kind: ShellTabKind::View(pr_priv_board),
            force_private: true,
            select: true,
        },
    );
    let priv_board_tid = pb_fx.affected_tab.expect("priv board tid");
    let pb_outs: Vec<_> = priv_router
        .reconcile(
            &priv_ws,
            &pb_fx,
            KeyModifiers::EMPTY,
            &mut priv_media,
            &h.shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    let pb_ctx = PluginUpdateContext {
        active_tab: Some(priv_board_tid),
        is_private: true,
        current_window: Some(priv_win),
        window_size: Size2D::new(1280.0, 840.0),
        modifiers: KeyModifiers::EMPTY,
    };
    for pbo in pb_outs {
        for rmsg in pbo.tasks.collect_all().await {
            let _ = priv_router.update_plugin(&priv_ws, pb_ctx, &mut priv_media, rmsg);
        }
    }
    {
        let pb_st = priv_router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(priv_board_tid))
            .expect("priv board state");
        let pb_page = pb_st.board_data().expect("priv board data");
        assert!(
            !pb_page.threads.is_empty() && pb_page.threads.iter().all(|t| t.is_index_warmed()),
            "PrivateTab fetch_board must also warm preview Thread indices off-thread"
        );
    }

    assert!(
        !priv_storage.join("archive.db").exists() && !priv_storage.join("g").exists(),
        "PrivateTab background ingestion must write zero files or SQLite databases to disk"
    );
}

#[tokio::test]
async fn test_warm_and_cached_tab_switches_defer_sqlite_you_queries_off_thread_and_sync_ram_across_tabs()
 {
    use bough_plugin_chan::model::api::index::{IndexPage, PageThread};
    use bough_plugin_chan::model::api::post::Thread;
    use bough_runtime::PluginEvent;

    let sandbox = TestSandbox::new("chan_warm_switch_offthread_you");
    let profile = ShellProfile::sandboxed("bough", "Bough", false, &sandbox);
    let shell_settings = ShellSettings::default();
    let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = router.init_all(&profile, &shell_settings);

    let store = router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .maintenance()
        .archive()
        .clone();
    let k_thread = Thread::new(vec![
        Post {
            no: 500,
            resto: 0,
            time: 1_710_500_000,
            name: "Anonymous".to_string(),
            sub: Some("Cached /k/ Thread".to_string()),
            com: Some("OP 500".to_string()),
            ..Default::default()
        },
        Post {
            no: 501,
            resto: 500,
            time: 1_710_500_010,
            name: "Anonymous".to_string(),
            com: Some(">>500 reply 501".to_string()),
            ..Default::default()
        },
    ]);
    store.save_thread("k", 500, &k_thread).expect("save /k/500");
    store.record_user_post("k", 500, 500, "pw_500");

    let win_id = RuntimeWindowId::unique();
    let mut workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let tree = router.default_tree(true);
    let fx_open = workspace.open_window(
        win_id,
        tree,
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        true,
    );
    let _ = router.reconcile(
        &workspace,
        &fx_open,
        KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );

    fn enc(router: &RuntimeRouter, r: &ChanRoute) -> PluginRoute {
        router
            .encode_route::<ChanCore>(CHAN_PLUGIN_ID, r)
            .expect("encode")
    }

    // 1. Add cached /k/500 tab while board "k" is NOT yet in `public_board_you_posts`:
    // Synchronous `TabActivated` (fixture client -> `needs_catchup_check == false`) must:
    // - NOT run `thread.warm_index()` eagerly on the UI thread,
    // - NOT query SQLite synchronously on the UI thread (`you_posts_loaded == false` before pumping),
    // - Return a route-stamped background task that loads `(You)` off-thread!
    let k_route = enc(
        &router,
        &ChanRoute::Thread {
            board_code: "k".to_string(),
            thread_no: 500,
            title: String::new(),
            site: "4chan".to_string(),
        },
    );
    let k_fx = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/k/ - #500".to_string(),
            kind: ShellTabKind::View(k_route.clone()),
            force_private: false,
            select: true,
        },
    );
    let k_tid = k_fx.affected_tab.expect("k_tid");
    let mut k_outs: Vec<_> = router
        .reconcile(
            &workspace,
            &k_fx,
            KeyModifiers::EMPTY,
            &mut media,
            &shell_settings,
            true,
        )
        .into_iter()
        .map(|(_, o)| o)
        .collect();
    assert_eq!(k_outs.len(), 1);
    let k_out = k_outs.pop().expect("k_out");

    {
        let k_st = router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(k_tid))
            .expect("k_st");
        assert!(
            k_st.thread_data().is_none(),
            "switch_to_tab_kind must NOT synchronously read thread.json from disk on the UI thread"
        );
        assert!(
            !k_st.you_posts_loaded(),
            "switch_to_tab_kind must NOT synchronously query SQLite for (You) posts on the UI thread"
        );
        assert!(
            !k_out.tasks.is_empty(),
            "switch_to_tab_kind must spawn an off-thread CachedDisk PluginTask"
        );
    }

    // Verify route-stamp guard: navigate `k_tid` away to `/v/999` BEFORE delivering `k_out.tasks`!
    let stale_msgs = k_out.tasks.collect_all().await;
    let v_route = enc(
        &router,
        &ChanRoute::Board {
            board_code: "v".to_string(),
            page: 1,
            site: "4chan".to_string(),
        },
    );
    let nav_away = workspace.modify_tab(
        win_id,
        TabModifyOp::UpdateRouteInPlace {
            tab_id: k_tid,
            title: Some("/v/".to_string()),
            kind: ShellTabKind::View(v_route),
            record_history: true,
        },
    );
    let _ = router.reconcile(
        &workspace,
        &nav_away,
        KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );
    let ctx = PluginUpdateContext {
        active_tab: Some(k_tid),
        is_private: false,
        current_window: Some(win_id),
        window_size: Size2D::new(1280.0, 840.0),
        modifiers: KeyModifiers::EMPTY,
    };
    for rmsg in stale_msgs {
        let _ = router.update_plugin(&workspace, ctx, &mut media, rmsg);
    }
    assert!(
        !router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(k_tid))
            .is_some_and(|s| s.is_you_post(500)),
        "Stale PreparedYouPostsLoaded from /k/500 must NOT apply onto /v/ after rapid navigation"
    );

    // Navigate back to `/k/500` and pump background `(You)` task to completion
    let nav_back = workspace.modify_tab(
        win_id,
        TabModifyOp::UpdateRouteInPlace {
            tab_id: k_tid,
            title: Some("/k/ - #500".to_string()),
            kind: ShellTabKind::View(k_route),
            record_history: true,
        },
    );
    for (_, out) in router.reconcile(
        &workspace,
        &nav_back,
        KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    ) {
        for rmsg in out.tasks.collect_all().await {
            let _ = router.update_plugin(&workspace, ctx, &mut media, rmsg);
        }
    }
    assert!(
        router
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(k_tid))
            .is_some_and(|s| s.you_posts_loaded() && s.is_you_post(500)),
        "Pumping PreparedYouPostsLoaded must populate /k/500 (You) posts and public_board_you_posts"
    );

    // 2. Open a second warm `/k/` Board tab, mutate `(You)` on `k_tid` via BOTH `ToggleYouPost`
    // and `PostSubmitted`, and verify switching to `k_board_tid` resolves 100% from RAM with
    // zero SQLite queries and zero async tasks!
    let kb_route = enc(
        &router,
        &ChanRoute::Board {
            board_code: "k".to_string(),
            page: 1,
            site: "4chan".to_string(),
        },
    );
    let kb_fx = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/k/ - Board".to_string(),
            kind: ShellTabKind::View(kb_route.clone()),
            force_private: false,
            select: false,
        },
    );
    let kb_tid = kb_fx.affected_tab.expect("kb_tid");
    router
        .plugin_tabs_mut::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("tabs")
        .entry_or_default(kb_tid, false)
        .set_board_data(Some(IndexPage {
            threads: vec![PageThread::new(k_thread.posts.clone())],
        }));

    // Toggle #501 -> (You) and submit #502 -> (You) on `k_tid`
    let _ = router.update_plugin(
        &workspace,
        ctx,
        &mut media,
        RouterMessage::new(
            CHAN_PLUGIN_ID,
            Message::QuickReplyForTab(
                k_tid,
                QuickReplyMessage::ToggleYouPost {
                    post_no: 501,
                    board_code: "k".to_string(),
                    thread_no: 500,
                },
            ),
        ),
    );
    let _ = router.update_plugin(
        &workspace,
        ctx,
        &mut media,
        RouterMessage::new(
            CHAN_PLUGIN_ID,
            Message::QuickReplyForTab(
                k_tid,
                QuickReplyMessage::PostSubmitted {
                    tab_id: k_tid,
                    is_new_thread: false,
                    password: "pw_502".to_string(),
                    subject: String::new(),
                    comment: "submitted reply".to_string(),
                    result: Ok(PostSubmissionOutcome {
                        board: "k".to_string(),
                        thread_no: 500,
                        post_no: 502,
                        set_cookies: Vec::new(),
                    }),
                },
            ),
        ),
    );

    // Write #9999 directly to SQLite behind `ChanCore`'s back: switching to `kb_tid` MUST serve
    // `public_board_you_posts` from RAM without querying SQLite!
    store.record_user_post("k", 500, 9999, "sqlite_only_sentinel");

    let _ = workspace.modify_tab(win_id, TabModifyOp::Select(kb_tid));
    let kb_ctx = PluginUpdateContext {
        active_tab: Some(kb_tid),
        ..ctx
    };
    let sw_out = router.dispatch_event(
        &workspace,
        CHAN_PLUGIN_ID,
        kb_ctx,
        &mut media,
        PluginEvent::TabActivated {
            tab_id: kb_tid,
            route: kb_route,
            is_private: false,
        },
    );
    assert!(
        sw_out.tasks.is_empty(),
        "Warm tab switch when board is already in public_board_you_posts must complete in RAM with zero tasks"
    );
    let kb_st = router
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(kb_tid))
        .expect("kb_st");
    assert!(kb_st.you_posts_loaded());
    assert!(kb_st.is_you_post(500), "Initial (You) #500 must be present in RAM");
    assert!(kb_st.is_you_post(501), "ToggleYouPost #501 must be synced in RAM");
    assert!(kb_st.is_you_post(502), "PostSubmitted #502 must be synced in RAM");
    assert!(
        !kb_st.is_you_post(9999),
        "Warm tab switch must NOT re-query SQLite when public_board_you_posts already holds board"
    );
}
