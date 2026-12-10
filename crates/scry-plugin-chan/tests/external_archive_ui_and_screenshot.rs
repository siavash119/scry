#![cfg(any(feature = "iced", feature = "egui"))]

#[cfg(feature = "iced")]
mod common;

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
        contains_rendered_substr(&settled_out, "🏛 desuarchive.org"),
        "Thread toolbar must render 🏛 desuarchive.org provenance pill"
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
        assert!(decoded.width() >= 900 && decoded.height() >= 250);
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
    assert!(decoded.width() >= 900 && decoded.height() >= 250);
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
