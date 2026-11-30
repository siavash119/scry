#![cfg(any(feature = "iced", feature = "egui"))]

#[cfg(feature = "iced")]
mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use scry_plugin_chan::model::api::{ChanSite, ExternalArchiveKind, ExternalArchiveProvider};

struct CfLoopbackUiRig {
    pub chan_base: String,
    pub archive_base: String,
    pub archive_domain: String,
    pub chan_hits: Arc<AtomicUsize>,
    pub archive_hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    chan_addr: std::net::SocketAddr,
    archive_addr: std::net::SocketAddr,
}

impl Drop for CfLoopbackUiRig {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.chan_addr);
        let _ = std::net::TcpStream::connect(self.archive_addr);
    }
}

fn read_raw_http_request(stream: &mut std::net::TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0_u8; 512];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16384 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn extract_path_and_header(raw: &str, header_name: &str) -> (String, Option<String>) {
    let path = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let needle = format!("{}:", header_name.to_ascii_lowercase());
    let val = raw.lines().skip(1).find_map(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        lower
            .starts_with(&needle)
            .then(|| trimmed[needle.len()..].trim().to_string())
    });
    (path, val)
}

const VERIFIED_CF_UA: &str = "Mozilla/5.0 VerifiedBrowser/136.0";
const VALID_CF_COOKIE: &str = "cf_clearance=valid_cf_tok";

fn spawn_cf_gated_ui_rig() -> CfLoopbackUiRig {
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
                let raw = read_raw_http_request(&mut sock);
                let (path, _) = extract_path_and_header(&raw, "cookie");
                hits.fetch_add(1, Ordering::SeqCst);
                if path == "/g/thread/100.json" {
                    let body = r##"{"posts":[
                        {"no":100,"resto":0,"time":1710000000,"sub":"Live Main Thread","com":"OP of /g/100"},
                        {"no":101,"resto":100,"time":1710000010,"com":"Check dead cross-board quote: <span class=\"deadlink\">&gt;&gt;&gt;/v/999</span>"}
                    ]}"##;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else {
                    let _ = sock.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });
    }

    let archive_listener = TcpListener::bind("127.0.0.2:0")
        .unwrap_or_else(|_| TcpListener::bind("127.0.0.1:0").expect("bind loopback archive"));
    let archive_addr = archive_listener.local_addr().expect("archive local_addr");
    let archive_domain = archive_addr.ip().to_string();
    let archive_base = format!("http://{archive_addr}");
    let archive_hits = Arc::new(AtomicUsize::new(0));
    {
        let stop = Arc::clone(&stop);
        let hits = Arc::clone(&archive_hits);
        std::thread::spawn(move || {
            while let Ok((mut sock, _)) = archive_listener.accept() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let raw = read_raw_http_request(&mut sock);
                let (path, cookie_hdr) = extract_path_and_header(&raw, "cookie");
                let (_, ua_hdr) = extract_path_and_header(&raw, "user-agent");
                hits.fetch_add(1, Ordering::SeqCst);

                let has_clearance = cookie_hdr
                    .as_deref()
                    .is_some_and(|c| c.contains(VALID_CF_COOKIE));
                let has_verified_ua = ua_hdr
                    .as_deref()
                    .is_some_and(|ua| ua == VERIFIED_CF_UA || ua.contains("Firefox/137.0"));

                if !has_clearance || !has_verified_ua {
                    let cf_html = "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body><script>window.__cf_chl_opt={};</script></body></html>";
                    let resp = format!(
                        "HTTP/1.1 403 Forbidden\r\nServer: cloudflare\r\ncf-mitigated: challenge\r\nContent-Type: text/html; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        cf_html.len(),
                        cf_html
                    );
                    let _ = sock.write_all(resp.as_bytes());
                    continue;
                }

                if path.starts_with("/_/api/chan/thread/") && path.contains("num=77700") {
                    let body = r#"{
                        "77700": {
                            "op": {
                                "num": "77700",
                                "subnum": "0",
                                "thread_num": "77700",
                                "op": "1",
                                "timestamp": "1710000000",
                                "name": "Anonymous",
                                "title": "CF Recovered Systems Thread",
                                "comment_processed": "Recovered OP after CF clearance"
                            },
                            "posts": {
                                "77702": {
                                    "num": "77702",
                                    "subnum": "0",
                                    "thread_num": "77700",
                                    "op": "0",
                                    "timestamp": "1710000010",
                                    "name": "Anon",
                                    "comment_processed": ">>77700 reply inside CF-recovered thread"
                                }
                            }
                        }
                    }"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else if path.starts_with("/_/api/chan/post/") && path.contains("num=999") {
                    let body = r#"{"num":"999","subnum":"0","thread_num":"888","op":"0","timestamp":"1710000030","name":"Anon","comment_processed":">>888 Recovered cross-board reply after browser import"}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes());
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
                                "title": "Archived /v/888 Thread",
                                "comment_processed": "Archived /v/888 OP body"
                            },
                            "posts": {
                                "999": {
                                    "num": "999",
                                    "subnum": "0",
                                    "thread_num": "888",
                                    "op": "0",
                                    "timestamp": "1710000030",
                                    "name": "Anon",
                                    "comment_processed": ">>888 Recovered cross-board reply after browser import"
                                }
                            }
                        }
                    }"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else {
                    let _ = sock.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });
    }

    CfLoopbackUiRig {
        chan_base,
        archive_base,
        archive_domain,
        chan_hits,
        archive_hits,
        stop,
        chan_addr,
        archive_addr,
    }
}

fn cf_archive_provider(rig: &CfLoopbackUiRig) -> ExternalArchiveProvider {
    ExternalArchiveProvider {
        id: "cf_loopback_arch".to_string(),
        name: "CF Archive".to_string(),
        domain: rig.archive_domain.clone(),
        base_url: rig.archive_base.clone(),
        kind: ExternalArchiveKind::FoolFuuka,
        enabled: true,
        boards: vec!["g".to_string(), "v".to_string()],
        files: vec!["g".to_string(), "v".to_string()],
        min_interval_ms_override: None,
    }
}

#[cfg(feature = "egui")]
#[test]
fn test_egui_cf_clearance_banner_paste_clipboard_browser_import_cross_quote_and_settings_shortcuts()
{
    use scry_core::{ShellTabKind, TabTree, TestSandbox};
    use scry_egui::{BrowserShell, PluginRoute, ShellProfile, ViewRouter};
    use scry_runtime::{PluginCore, SettingsControlSpec, seed_sandbox_gecko_profile};
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::model::api::post::QuoteTarget;
    use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin, Message};

    fn collect_text_shapes(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                out.push((t.galley.text().to_string(), rect));
            }
            egui::epaint::Shape::Vec(shapes) => {
                for s in shapes {
                    collect_text_shapes(s, out);
                }
            }
            _ => {}
        }
    }

    fn rendered_texts_with_rects(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        let mut out = Vec::new();
        for clipped in &output.shapes {
            collect_text_shapes(&clipped.shape, &mut out);
        }
        out
    }

    fn contains_rendered_substr(output: &egui::FullOutput, needle: &str) -> bool {
        rendered_texts_with_rects(output)
            .iter()
            .any(|(t, _)| t.contains(needle))
    }

    fn click_rendered_label(
        shell: &mut BrowserShell,
        ctx: &egui::Context,
        screen: egui::Rect,
        output: &egui::FullOutput,
        needle: &str,
    ) -> egui::FullOutput {
        let center = rendered_texts_with_rects(output)
            .into_iter()
            .find(|(t, _)| t.contains(needle))
            .unwrap_or_else(|| panic!("expected rendered button/label containing {needle:?}"))
            .1
            .center();

        shell.run_headless_frame(
            ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(center),
                    egui::Event::PointerButton {
                        pos: center,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: center,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        )
    }

    let rig = spawn_cf_gated_ui_rig();
    let sandbox = TestSandbox::new("egui_cf_clearance_recovery");
    let gecko_dir = sandbox.path().join("gecko_profile");
    seed_sandbox_gecko_profile(
        &gecko_dir,
        "137.0.2",
        &[(
            "cf_clearance",
            "valid_cf_tok",
            &format!(".{}", rig.archive_domain),
            "/",
            1_999_999_999,
            false,
        )],
    )
    .expect("seed sandbox gecko profile");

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
        chan.settings.external_archives = vec![cf_archive_provider(&rig)];
        chan.settings_state.sync_from_settings(&chan.settings);
        chan.sync_cookie_and_privacy_to_repo();
        chan.settings_state.sync_cookies(&chan.cookie_store);
        chan.rebuild_repo_transport();
    }

    // 1. Check chan:auth & chan:external_archives per-domain cookie badges & Session & Privacy shortcut!
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        let auth_spec = chan.settings_section_spec("auth");
        let arch_spec = chan.settings_section_spec("external_archives");

        let has_badge_substr = |spec: &scry_runtime::SettingsSectionSpec<Message>, s: &str| {
            spec.cards.iter().any(|card| {
                card.controls.iter().any(|ctrl| match ctrl {
                    SettingsControlSpec::StatusBadges { badges } => {
                        badges.iter().any(|b| b.label.contains(s))
                    }
                    _ => false,
                })
            })
        };
        assert!(
            has_badge_substr(&auth_spec, "No Cookies"),
            "chan:auth must show ○ No Cookies badge initially"
        );
        assert!(
            has_badge_substr(&arch_spec, "No Cookies"),
            "chan:external_archives must show ○ No Cookies badge initially"
        );

        let privacy_msg = arch_spec
            .cards
            .iter()
            .flat_map(|c| &c.controls)
            .find_map(|ctrl| match ctrl {
                SettingsControlSpec::ButtonRow { buttons, .. } => buttons
                    .iter()
                    .find(|b| b.label.contains("Session & Privacy"))
                    .and_then(|b| b.on_press.clone()),
                _ => None,
            })
            .expect("Manage in Session & Privacy button in chan:external_archives");

        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, privacy_msg);
        assert!(shell.settings().is_window_open());
        assert_eq!(shell.settings().window_section(), "privacy");
        shell.settings_mut().mark_window_closed();
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    shell.run_headless_frame(&ctx, frame_input());

    // 2. Open /g/thread/77700 -> ChanSite 404s -> Archive returns 403 CF Challenge -> Shared AuthRecoveryBanner renders!
    shell.submit_url("/g/thread/77700");
    let expected_banner = format!("Security Verification Required ({})", rig.archive_domain);
    let mut out = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..60 {
        if contains_rendered_substr(&out, &expected_banner) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out, &expected_banner),
        "ChanEguiView must render shared '{expected_banner}' AuthRecoveryBanner on 403 CF challenge"
    );
    for btn_label in [
        "Open in Browser",
        "Import from Browser",
        "Paste from Clipboard",
        "Retry",
        "Source:",
    ] {
        assert!(
            contains_rendered_substr(&out, btn_label),
            "AuthRecoveryBanner in ChanEguiView must render {btn_label:?}"
        );
    }
    assert!(
        !contains_rendered_substr(&out, "🔒 Session & Privacy…"),
        "Inline CF banner must expose only the 4 spec actions without a 5th Session & Privacy button"
    );

    // Click "Open in Browser" -> records external URL in sandbox without launching host browser!
    out = click_rendered_label(&mut shell, &ctx, screen, &out, "🌐 Open in Browser");
    assert!(
        shell
            .recorded_external_urls()
            .iter()
            .any(|u| u.contains(&rig.archive_domain)),
        "Open in Browser on CF banner must dispatch ForceExternal URL to sandbox recorder"
    );

    // 3. Stage cookies.txt WITHOUT User-Agent -> click "Paste from Clipboard" -> shows Unmatched User-Agent warning!
    let unverified_cookies_txt = format!(
        "# Netscape HTTP Cookie File\n.{}\tTRUE\t/\tFALSE\t1999999999\tcf_clearance\tvalid_cf_tok\n",
        rig.archive_domain
    );
    shell.set_sandbox_clipboard_text(unverified_cookies_txt);
    out = click_rendered_label(&mut shell, &ctx, screen, &out, "📋 Paste from Clipboard");
    for _ in 0..40 {
        if contains_rendered_substr(&out, "Unmatched User-Agent") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out, "Unmatched User-Agent"),
        "Importing cf_clearance without verified User-Agent must render Unmatched User-Agent warning in ChanEguiView"
    );

    // 4. Stage Copy as cURL WITH verified User-Agent + cf_clearance -> click "Paste from Clipboard" -> auto-retries & renders 200 OK thread!
    let curl_cmd = format!(
        "curl '{}/_/api/chan/thread/?board=g&num=77700' -H 'User-Agent: {VERIFIED_CF_UA}' -H 'Cookie: {VALID_CF_COOKIE}'",
        rig.archive_base
    );
    shell.set_sandbox_clipboard_text(curl_cmd);
    out = click_rendered_label(&mut shell, &ctx, screen, &out, "📋 Paste from Clipboard");
    for _ in 0..80 {
        if contains_rendered_substr(&out, "Recovered OP after CF clearance") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out, "Recovered OP after CF clearance"),
        "Paste from Clipboard on CF banner must import cURL cookies + UA and automatically retry thread to 200 OK"
    );
    assert!(
        !contains_rendered_substr(&out, &expected_banner),
        "CF challenge banner must clear once thread loads 200 OK"
    );

    // Verify chan:external_archives badge now shows ✓ cf_clearance!
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        let arch_spec = chan.settings_section_spec("external_archives");
        let has_cf_ok = arch_spec.cards.iter().any(|card| {
            card.controls.iter().any(|ctrl| match ctrl {
                SettingsControlSpec::StatusBadges { badges } => {
                    badges.iter().any(|b| b.label.contains("cf_clearance"))
                }
                _ => false,
            })
        });
        assert!(
            has_cf_ok,
            "chan:external_archives must show ✓ cf_clearance badge after successful import"
        );
    }

    // 5. Inline Cross-Thread Quote CF Challenge -> "Import from Local Browser" -> Auto-Retry -> 200 OK!
    {
        let chan = shell
            .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan");
        chan.cookie_store
            .shared()
            .clear_domain(&rig.archive_domain);
        chan.set_sandbox_browser_dirs(vec![gecko_dir]);
    }

    shell.submit_url("/g/thread/100");
    out = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..60 {
        if contains_rendered_substr(&out, "OP of /g/100") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(contains_rendered_substr(&out, "OP of /g/100"));

    // Expand cross-board quote >>>/v/999 on post #101 -> hits 403 CF challenge on archive!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::QuoteLeftClicked {
            path: vec![101],
            target: QuoteTarget::CrossThread {
                board_code: "v".to_string(),
                thread_no: 999,
                post_no: None,
            },
        }),
    );
    out = shell.run_headless_frame(&ctx, frame_input());
    for _ in 0..60 {
        if contains_rendered_substr(&out, &expected_banner) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out, &expected_banner),
        "Inline cross-thread quote hitting 403 CF challenge must render inline CF clearance card"
    );

    // Click "Import from Browser" on the inline cross-quote AuthRecoveryBanner -> imports Gecko DB + auto-retries!
    out = click_rendered_label(
        &mut shell,
        &ctx,
        screen,
        &out,
        "📥 Import from Browser",
    );
    for _ in 0..80 {
        if contains_rendered_substr(&out, "Recovered cross-board reply after browser import") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        out = shell.run_headless_frame(&ctx, frame_input());
    }
    assert!(
        contains_rendered_substr(&out, "Recovered cross-board reply after browser import"),
        "Import from Local Browser on inline cross-quote CF card must import Gecko cookies and auto-retry to 200 OK"
    );
    assert!(rig.chan_hits.load(Ordering::SeqCst) >= 2 && rig.archive_hits.load(Ordering::SeqCst) >= 3);
}

#[cfg(feature = "iced")]
#[tokio::test]
async fn test_iced_cf_clearance_banner_paste_clipboard_browser_import_and_settings_shortcuts() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Layout, Shell, Widget};
    use iced::{Point, Rectangle, Size};
    use scry_iced::{
        auth_recovery_banner_id, auth_recovery_import_cookies_btn_id,
        auth_recovery_open_browser_btn_id, auth_recovery_paste_cookies_btn_id,
        auth_recovery_retry_btn_id, auth_recovery_unmatched_ua_id,
    };
    use scry_iced::scroll_ops::find_bounds;
    use scry_plugin_chan::core::chan_auth_recovery_scope;
    use scry_plugin_chan::model::tab::{ChanTabKindExt, TabKind};
    use scry_runtime::seed_sandbox_gecko_profile;

    let rig = spawn_cf_gated_ui_rig();
    let mut app = common::create_test_app();
    let gecko_dir = app.temp_dir.join("iced_gecko_profile");
    seed_sandbox_gecko_profile(
        &gecko_dir,
        "137.0.2",
        &[(
            "cf_clearance",
            "valid_cf_tok",
            &format!(".{}", rig.archive_domain),
            "/",
            1_999_999_999,
            false,
        )],
    )
    .expect("seed iced gecko profile");

    {
        let chan = app.chan_mut();
        chan.settings.enforce_rate_limits = false;
        chan.settings.set_default_site_config(ChanSite::custom(
            "loopback",
            &rig.chan_base,
            &rig.chan_base,
            &rig.chan_base,
        ));
        chan.settings.external_archives = vec![cf_archive_provider(&rig)];
        chan.set_sandbox_browser_dirs(vec![gecko_dir]);
        chan.settings_state.sync_from_settings(&chan.settings);
        chan.sync_cookie_and_privacy_to_repo();
        chan.settings_state.sync_cookies(&chan.cookie_store);
        chan.rebuild_repo_transport();
    }

    // 1. Fetch 404 thread /g/77700 -> hits 403 CF challenge on archive -> deliver PreparedThreadLoaded(Err)
    let cf_err = app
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
        .expect_err("must hit 403 CF challenge without clearance")
        .error;
    assert!(matches!(
        cf_err,
        scry_plugin_chan::model::api::ChanTaskError::CloudflareChallenge { .. }
    ));

    let tab_id = app.add_tab(
        None,
        "/g/ - #77700",
        TabKind::thread("g", 77700, "", "loopback"),
    );
    let _ = app.select_tab(tab_id);
    let _ = app.send_thread_loaded(tab_id, Err(cf_err));

    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("tiny-skia"),
    )
    .await
    .expect("tiny-skia headless renderer");
    let win_size = Size::new(1280.0, 900.0);
    let limits = Limits::new(Size::ZERO, win_size);
    let vp = Rectangle::with_size(win_size);
    let wid = app.primary_window_id().expect("primary wid");

    let check_mounted = |app: &common::TestApp, id: iced::widget::Id| {
        let mut tree = Tree::empty();
        let mut root = app.view_window(wid);
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;
        let mut op = find_bounds(id);
        root.operate(
            &mut tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(p) => p,
            _ => None,
        }
    };

    let click_id = |app: &mut common::TestApp, id: iced::widget::Id| {
        let placement = check_mounted(app, id.clone())
            .unwrap_or_else(|| panic!("expected widget {id:?} mounted in ChanIcedView"));
        let center = Point::new(
            placement.card_screen_bounds.x + placement.card_screen_bounds.width * 0.5,
            placement.card_screen_bounds.y + placement.card_screen_bounds.height * 0.5,
        );
        let cursor = iced::mouse::Cursor::Available(center);
        let msgs: Vec<scry_iced::ShellMessage> = {
            let mut tree = Tree::empty();
            let mut root = app.view_window(wid);
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus: Bus<scry_iced::ShellMessage> = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                    iced::mouse::Button::Left,
                )),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
            drop(ui_shell);
            bus.into_iter().collect()
        };
        for m in msgs {
            let _ = app.shell.update(m);
        }
    };

    let scope = chan_auth_recovery_scope(tab_id, None);
    assert!(
        check_mounted(&app, auth_recovery_banner_id(&scope)).is_some(),
        "ChanIcedView must mount shared AuthRecoveryBanner when thread hits CF challenge"
    );

    // 2. Click "Open in Browser" & verify all 4 inline banner action buttons are mounted in ChanIcedView
    click_id(&mut app, auth_recovery_open_browser_btn_id(&scope));
    assert!(
        app.external_urls_launched()
            .iter()
            .any(|u| u.contains(&rig.archive_domain)),
        "Clicking Open in Browser in ChanIcedView must record external URL"
    );
    assert!(
        check_mounted(&app, auth_recovery_retry_btn_id(&scope)).is_some(),
        "ChanIcedView shared AuthRecoveryBanner must mount Retry button"
    );

    // 3. Stage cookies.txt without UA -> click "Paste from Clipboard" -> mounts Unmatched UA warning!
    let unverified_txt = format!(
        "# Netscape HTTP Cookie File\n.{}\tTRUE\t/\tFALSE\t1999999999\tcf_clearance\tunverified_tok\n",
        rig.archive_domain
    );
    app.set_sandbox_clipboard_text(unverified_txt);
    click_id(&mut app, auth_recovery_paste_cookies_btn_id(&scope));
    assert!(
        check_mounted(&app, auth_recovery_unmatched_ua_id(&scope)).is_some(),
        "ChanIcedView must mount Unmatched User-Agent callout when cf_clearance lacks verified UA"
    );

    // 4. Stage Copy as cURL with verified UA -> click "Paste from Clipboard", then click "Import from Browser"!
    let curl_cmd = format!(
        "curl '{}/_/api/chan/thread/?board=g&num=77700' -H 'User-Agent: {VERIFIED_CF_UA}' -H 'Cookie: cf_clearance=curl_tok'",
        rig.archive_base
    );
    app.set_sandbox_clipboard_text(curl_cmd);
    click_id(&mut app, auth_recovery_paste_cookies_btn_id(&scope));
    assert!(
        check_mounted(&app, auth_recovery_unmatched_ua_id(&scope)).is_none(),
        "Unmatched User-Agent callout must disappear once Copy as cURL binds verified User-Agent"
    );

    // Click "Import from Browser" -> imports `valid_cf_tok` from sandbox Gecko SQLite DB,
    // enabling fetch_thread("g", 77700) to succeed 200 OK and clear the banner!
    click_id(&mut app, auth_recovery_import_cookies_btn_id(&scope));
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
        .expect("fetch_thread must succeed 200 OK after Import from Browser")
        .thread;
    let _ = app.send_thread_loaded(tab_id, Ok(recovered));
    assert!(
        check_mounted(&app, auth_recovery_banner_id(&scope)).is_none(),
        "AuthRecoveryBanner in ChanIcedView must unmount once thread loads 200 OK"
    );
    assert!(
        rig.chan_hits.load(Ordering::SeqCst) >= 2 && rig.archive_hits.load(Ordering::SeqCst) >= 2
    );
}
