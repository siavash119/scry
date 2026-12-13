#![cfg(any(feature = "iced", feature = "egui"))]

#[cfg(feature = "iced")]
mod common;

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
