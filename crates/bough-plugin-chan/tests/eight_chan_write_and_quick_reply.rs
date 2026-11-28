use std::path::PathBuf;
use std::time::Instant;

use bough_core::{ShellTabKind, TabTree, TestSandbox, WindowGeometry};
use bough_plugin_chan::core::{CHAN_PLUGIN_ID, ChanCore, ChanTopology};
use bough_plugin_chan::model::api::{ChanSite, ImageTextCaptcha, SiteId};
use bough_plugin_chan::model::draft::{
    CaptchaPrompt, DraftAttachment, PostDestination, PostDestinationOption, PostDraft,
    QuickReplyErrorKind, QuickReplyRecoveryAction, SiteCapabilities,
};
use bough_plugin_chan::model::repository::ChanRepository;
use bough_plugin_chan::model::tab::{ChanRoute, TabKind};
use bough_runtime::{PluginCore, PluginRoute, RuntimeWindowId, ShellWorkspace};

#[test]
fn test_site_capabilities_multi_attachments_and_quick_reply_view_spec() {
    let sb = TestSandbox::new("ms06_capabilities_and_view_spec");
    let repo = ChanRepository::with_fixtures(ChanSite::four_chan(), sb.path().join("storage"));

    let four_caps = repo.capabilities(&SiteId::four_chan(), Some("g"));
    assert_eq!(four_caps, SiteCapabilities::four_chan());
    assert_eq!(four_caps.max_attachments_per_post, 1);
    assert_eq!(four_caps.max_deletion_password_chars, 16);
    assert!(!four_caps.requires_new_thread_comment);
    assert!(!four_caps.supports_sage_field);
    assert!(four_caps.supports_file_only_delete);
    assert_eq!(
        four_caps.cap_deletion_password("1234567890abcdefghij"),
        "1234567890abcdef"
    );

    let lynx_caps = repo.capabilities(&SiteId::eight_chan_moe(), Some("tech"));
    assert_eq!(lynx_caps, SiteCapabilities::lynx_chan());
    assert_eq!(lynx_caps.max_attachments_per_post, 5);
    assert_eq!(lynx_caps.max_deletion_password_chars, 8);
    assert!(lynx_caps.requires_new_thread_comment);
    assert!(lynx_caps.supports_sage_field);
    assert!(lynx_caps.supports_file_only_delete);
    assert_eq!(
        lynx_caps.cap_deletion_password("secret_password_10ch"),
        "secret_p"
    );

    // 1. Multi-attachment draft behavior on LynxChan (up to 5) vs 4chan (1)
    let mut lynx_draft = PostDraft::default();
    assert!(lynx_draft.add_attachment(
        DraftAttachment::from_path(PathBuf::from("/tmp/one.png")),
        lynx_caps.max_attachments_per_post,
    ));
    assert!(lynx_draft.add_attachment(
        DraftAttachment::from_clipboard_png("clip.png", vec![1, 2, 3, 4]),
        lynx_caps.max_attachments_per_post,
    ));
    assert!(lynx_draft.add_attachment(
        DraftAttachment::from_path(PathBuf::from("/tmp/three.webm")),
        lynx_caps.max_attachments_per_post,
    ));
    assert_eq!(lynx_draft.effective_attachments().len(), 3);
    assert!(!lynx_draft.is_content_empty());

    // Remove middle attachment by index -> 2 left in order
    assert!(lynx_draft.remove_attachment(1));
    assert_eq!(lynx_draft.effective_attachments().len(), 2);
    assert_eq!(lynx_draft.effective_attachments()[0].display_name(), "one.png");
    assert_eq!(
        lynx_draft.effective_attachments()[1].display_name(),
        "three.webm"
    );

    // Fill to 5 -> 6th fails cleanly with status_error
    for n in ["four.jpg", "five.gif", "six.bmp"] {
        let _ = lynx_draft.add_attachment(
            DraftAttachment::from_path(PathBuf::from(format!("/tmp/{n}"))),
            lynx_caps.max_attachments_per_post,
        );
    }
    assert_eq!(lynx_draft.effective_attachments().len(), 5);
    assert!(!lynx_draft.add_attachment(
        DraftAttachment::from_path(PathBuf::from("/tmp/overflow.png")),
        lynx_caps.max_attachments_per_post,
    ));
    assert!(lynx_draft.status_error.is_some());

    // LynxChan sage toggle uses `draft.sage` WITHOUT leaking "sage" into `draft.options`
    lynx_draft.options = "user@example.com".to_string();
    lynx_draft.toggle_sage_for_site(&lynx_caps);
    assert!(lynx_draft.is_sage_active(&lynx_caps));
    assert_eq!(lynx_draft.options, "user@example.com");

    // LynxChan new thread requires a non-empty comment even when attachments are present
    lynx_draft.status_error = None;
    assert!(
        lynx_draft
            .prepare_submission_for_site(
                &SiteId::eight_chan_moe(),
                &lynx_caps,
                "tech",
                None,
                "long_password_1234",
            )
            .is_none()
    );
    assert_eq!(
        lynx_draft.status_error.as_deref(),
        Some("New threads on this site require a comment.")
    );

    lynx_draft.comment = "Hello 8chan.moe!".to_string();
    let (req, _, _) = lynx_draft
        .prepare_submission_for_site(
            &SiteId::eight_chan_moe(),
            &lynx_caps,
            "tech",
            None,
            "long_password_1234",
        )
        .expect("valid LynxChan new thread submission");
    assert_eq!(req.password, "long_pas");
    assert!(req.sage);
    assert_eq!(req.options, "user@example.com");
    assert_eq!(req.effective_attachments().len(), 5);

    // 2. Toolkit-free QuickReplyViewSpec projection for ImageText CAPTCHA & BrowserClearanceRequired banner
    let core = ChanCore::new_plugin();
    let route = ChanRoute::Board {
        site: "8chan.moe".to_string(),
        board_code: "tech".to_string(),
        page: 1,
    };
    let plugin_route =
        PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&route), &route).expect("route");
    let mut tree = TabTree::new();
    let tab_id = tree.add_tab(
        None,
        "[8chan.moe] /tech/".to_string(),
        ShellTabKind::View(plugin_route),
    );
    let (ws, _) =
        ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, WindowGeometry::default());
    let mut tabs: bough_core::PluginTabStore<bough_plugin_chan::core::TabSession> =
        bough_core::PluginTabStore::new();
    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.update_draft(|d| {
            d.is_open = true;
            d.set_destination_for_site(
                SiteId::eight_chan_moe(),
                PostDestination::NewThread {
                    board_code: "tech".to_string(),
                },
            );
            d.set_image_text_captcha(
                ImageTextCaptcha {
                    captcha_id: "65f0a1b2c3d4e5f601234567".to_string(),
                    image_bytes: vec![1, 2, 3],
                    width: 300,
                    height: 100,
                    ttl_secs: 300,
                    pre_solved: false,
                    set_cookies: Vec::new(),
                },
                Instant::now(),
            );
            d.set_structured_error(
                "Attack-mode PoW bypass required on 8chan.moe.",
                QuickReplyErrorKind::BrowserClearanceRequired {
                    domain: "8chan.moe".to_string(),
                    open_url: "https://8chan.moe/tech/".to_string(),
                },
            );
        });
    }
    let topo = ChanTopology::new(&ws, CHAN_PLUGIN_ID, Some(tab_id), &[]);
    let spec = core
        .project_quick_reply_view_spec(&tabs, topo, tab_id)
        .expect("projected view spec");
    assert_eq!(spec.site_id, SiteId::eight_chan_moe());
    assert_eq!(spec.capabilities.max_attachments_per_post, 5);
    assert!(spec.header_title.contains("New Thread"));
    assert!(spec.header_title.contains("/tech/"));
    assert!(matches!(
        spec.captcha_prompt,
        CaptchaPrompt::ImageText { challenge: Some(_) }
    ));
    let banner = spec.error_banner.expect("typed error banner");
    assert!(matches!(
        banner.kind,
        QuickReplyErrorKind::BrowserClearanceRequired { .. }
    ));
    assert!(
        banner
            .actions
            .iter()
            .any(|a| matches!(a, QuickReplyRecoveryAction::OpenInBrowser { .. }))
    );
    assert!(
        banner
            .actions
            .iter()
            .any(|a| matches!(a, QuickReplyRecoveryAction::ImportBrowserCookies { .. }))
    );

    // Also verify PostDestinationOption carries site
    let opt = PostDestinationOption {
        site: SiteId::eight_chan_moe(),
        destination: PostDestination::NewThread {
            board_code: "tech".to_string(),
        },
        label: "New Thread — /tech/".to_string(),
        is_dead: false,
    };
    assert_eq!(opt.site, SiteId::eight_chan_moe());
    let _ = TabKind::View(route);
}

#[test]
fn test_multiboard_and_overboard_post_destinations_never_emit_composite_board_codes() {
    use bough_plugin_chan::core::{BoardMessage, Message, QuickReplyMessage};
    use bough_plugin_chan::model::api::catalog::CatalogThread;
    use bough_plugin_chan::model::api::index::{IndexPage, PageThread};
    use bough_plugin_chan::model::api::post::Post;
    use bough_runtime::{MediaStore, PluginStateRef, PluginUpdateContext};

    let mut core = ChanCore::new_plugin();
    let mut media = MediaStore::new();

    // 1. 4chan MultiBoard Board Index: 4chan:/g+v+sci/
    let mb_route = ChanRoute::Board {
        site: "4chan".to_string(),
        board_code: "g+v+sci".to_string(),
        page: 1,
    };
    let mb_plug =
        PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&mb_route), &mb_route).unwrap();
    let mut tree = TabTree::new();
    let mb_tab = tree.add_tab(
        None,
        "/g+v+sci/".to_string(),
        ShellTabKind::View(mb_plug),
    );
    // 2. 8chan.moe MultiBoard Catalog: 8chan.moe:/v+tech/catalog
    let lynx_cat_route = ChanRoute::Catalog {
        site: "8chan.moe".to_string(),
        board_code: "v+tech".to_string(),
    };
    let lynx_cat_plug = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        core.route_meta(&lynx_cat_route),
        &lynx_cat_route,
    )
    .unwrap();
    let lynx_cat_tab = tree.add_tab(
        None,
        "[8chan.moe] /v+tech/ - Catalog".to_string(),
        ShellTabKind::View(lynx_cat_plug),
    );
    // 3. 8chan.moe Overboard: 8chan.moe:/overboard/
    let over_route = ChanRoute::Board {
        site: "8chan.moe".to_string(),
        board_code: "overboard".to_string(),
        page: 1,
    };
    let over_plug =
        PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&over_route), &over_route).unwrap();
    let over_tab = tree.add_tab(
        None,
        "[8chan.moe] /overboard/".to_string(),
        ShellTabKind::View(over_plug),
    );

    let (ws, _) =
        ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, WindowGeometry::default());
    let mut tabs: bough_core::PluginTabStore<bough_plugin_chan::core::TabSession> =
        bough_core::PluginTabStore::new();

    // Before threads load on /g+v+sci/, default destination is first constituent board ("g")
    {
        let topo = ChanTopology::new(&ws, CHAN_PLUGIN_ID, Some(mb_tab), &[]);
        let opts = core.available_post_destinations(&tabs, topo, mb_tab);
        let boards: Vec<&str> = opts
            .iter()
            .filter(|o| o.destination.is_new_thread())
            .map(|o| o.destination.board_code())
            .collect();
        assert_eq!(boards, vec!["g", "v", "sci"]);
        assert!(opts.iter().all(|o| !o.destination.board_code().contains('+')));
        assert_eq!(
            core.default_post_destination(&tabs, topo, mb_tab),
            Some(PostDestination::NewThread {
                board_code: "g".to_string()
            })
        );
    }

    // Load bump-merged threads onto /g+v+sci/ where thread 0 is /v/ and thread 1 is /sci/, focus idx 1 (/sci/)
    {
        let sess = tabs.entry_or_default(mb_tab, false);
        sess.set_board_data(Some(IndexPage {
            threads: vec![
                PageThread::new(vec![Post {
                    no: 9001,
                    resto: 0,
                    sub: Some("Vidya OP".to_string()),
                    origin_board: Some("v".to_string()),
                    site_id: Some(SiteId::four_chan()),
                    ..Default::default()
                }]),
                PageThread::new(vec![Post {
                    no: 9002,
                    resto: 0,
                    sub: Some("Science OP".to_string()),
                    origin_board: Some("sci".to_string()),
                    site_id: Some(SiteId::four_chan()),
                    ..Default::default()
                }]),
            ],
        }));
        sess.focus_item(1);
    }

    // Open QuickReply (`a`) on /g+v+sci/ while focused on /sci/ thread -> defaults to NewThread on "sci"!
    {
        let topo = ChanTopology::new(&ws, CHAN_PLUGIN_ID, Some(mb_tab), &[]);
        let _ = core.update(
            PluginUpdateContext {
                active_tab: Some(mb_tab),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            },
            Message::QuickReply(QuickReplyMessage::Open),
        );
        let draft = tabs.get(mb_tab).unwrap().draft();
        assert_eq!(
            draft.destination,
            Some(PostDestination::NewThread {
                board_code: "sci".to_string()
            })
        );
        assert_eq!(draft.destination_site, Some(SiteId::four_chan()));

        // Quoting post #9002 via BoardMessage::QuotePost resolves concrete board "sci" (never "g+v+sci"!)
        let _ = core.update(
            PluginUpdateContext {
                active_tab: Some(mb_tab),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            },
            Message::Board(BoardMessage::QuotePost {
                thread_no: 9002,
                post_no: 9002,
            }),
        );
        let draft_after_quote = tabs.get(mb_tab).unwrap().draft();
        assert_eq!(
            draft_after_quote.destination,
            Some(PostDestination::Reply {
                board_code: "sci".to_string(),
                thread_no: 9002,
            })
        );
    }

    // 2. 8chan.moe:/v+tech/catalog with focused thread on /tech/
    {
        let sess = tabs.entry_or_default(lynx_cat_tab, false);
        sess.set_catalog_data(Some(vec![
            CatalogThread {
                no: 301,
                sub: Some("Vidya Cat".to_string()),
                origin_board: Some("v".to_string()),
                site_id: Some(SiteId::eight_chan_moe()),
                ..Default::default()
            },
            CatalogThread {
                no: 302,
                sub: Some("Tech Cat".to_string()),
                origin_board: Some("tech".to_string()),
                site_id: Some(SiteId::eight_chan_moe()),
                ..Default::default()
            },
        ]));
        sess.focus_item(1);

        let topo = ChanTopology::new(&ws, CHAN_PLUGIN_ID, Some(lynx_cat_tab), &[]);
        let _ = core.update(
            PluginUpdateContext {
                active_tab: Some(lynx_cat_tab),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            },
            Message::QuickReply(QuickReplyMessage::Open),
        );
        let opts = core.available_post_destinations(&tabs, topo, lynx_cat_tab);
        assert!(opts.iter().all(|o| o.site == SiteId::eight_chan_moe()));
        assert!(opts.iter().all(|o| !o.destination.board_code().contains('+')));
        let new_boards: Vec<&str> = opts
            .iter()
            .filter(|o| o.destination.is_new_thread())
            .map(|o| o.destination.board_code())
            .collect();
        assert_eq!(new_boards, vec!["v", "tech"]);
        assert_eq!(
            tabs.get(lynx_cat_tab).unwrap().draft().destination,
            Some(PostDestination::NewThread {
                board_code: "tech".to_string()
            })
        );
        assert_eq!(
            tabs.get(lynx_cat_tab).unwrap().draft().destination_site,
            Some(SiteId::eight_chan_moe())
        );
    }

    // 3. 8chan.moe:/overboard/ derives constituent boards from loaded threads (never "overboard")
    {
        let sess = tabs.entry_or_default(over_tab, false);
        sess.set_board_data(Some(IndexPage {
            threads: vec![
                PageThread::new(vec![Post {
                    no: 501,
                    resto: 0,
                    origin_board: Some("cyberpunk".to_string()),
                    site_id: Some(SiteId::eight_chan_moe()),
                    ..Default::default()
                }]),
                PageThread::new(vec![Post {
                    no: 502,
                    resto: 0,
                    origin_board: Some("programming".to_string()),
                    site_id: Some(SiteId::eight_chan_moe()),
                    ..Default::default()
                }]),
            ],
        }));
        sess.focus_item(1);

        let topo = ChanTopology::new(&ws, CHAN_PLUGIN_ID, Some(over_tab), &[]);
        let opts = core.available_post_destinations(&tabs, topo, over_tab);
        assert!(
            opts.iter()
                .all(|o| o.destination.board_code() != "overboard"
                    && o.destination.board_code() != "sfw")
        );
        let new_boards: Vec<&str> = opts
            .iter()
            .filter(|o| o.destination.is_new_thread())
            .map(|o| o.destination.board_code())
            .collect();
        assert_eq!(new_boards, vec!["cyberpunk", "programming"]);
        assert_eq!(
            core.default_post_destination(&tabs, topo, over_tab),
            Some(PostDestination::NewThread {
                board_code: "programming".to_string()
            })
        );
    }
}

fn read_http_request(stream: &mut std::net::TcpStream) -> (String, String, Vec<u8>) {
    use std::io::Read;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let end = pos + 4;
                    header_end = Some(end);
                    let hdr_str = String::from_utf8_lossy(&buf[..end]);
                    for line in hdr_str.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse::<usize>().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + content_len
                {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let end = header_end.unwrap_or(buf.len());
    let headers_str = String::from_utf8_lossy(&buf[..end]).into_owned();
    let req_line = headers_str.lines().next().unwrap_or("").to_string();
    let body = if end <= buf.len() {
        buf[end..].to_vec()
    } else {
        Vec::new()
    };
    (req_line, headers_str, body)
}

fn make_test_png_bytes(w: u32, h: u32) -> Vec<u8> {
    let raw = vec![180u8; (w * h * 4) as usize];
    let img = image::RgbaImage::from_raw(w, h, raw).expect("rgba");
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("png");
    out
}

#[tokio::test]
async fn test_lynxchan_captcha_js_redirect_solve_captcha_and_renew_bypass_with_pow_fallback() {
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use bough_core::CookieClass;
    use bough_plugin_chan::model::api::{BypassRenewOutcome, ChanDialect, RateLimitConfig};

    let captcha_png = make_test_png_bytes(300, 100);
    let captcha_png_srv = captcha_png.clone();
    let seen_requests: Arc<Mutex<Vec<(String, String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_srv = Arc::clone(&seen_requests);

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("addr");
    let base_url = format!("http://{addr}");

    let server_handle = std::thread::spawn(move || {
        // Expect 5 HTTP requests:
        // 1. GET /captcha.js -> 302 Found + Set-Cookie: captchaid=... + Location: /.global/captchas/65f0a1b2c3d4e5f601234567
        // 2. GET /.global/captchas/65f0a1b2c3d4e5f601234567 -> 200 image/png
        // 3. POST /solveCaptcha.js?json=1 -> 200 {"status":"ok","data":null}
        // 4. POST /renewBypass.js?json=1 (non-PoW, <= 372 chars) -> 200 {"status":"ok"} + Set-Cookie: bypass=<short>
        // 5. POST /renewBypass.js?json=1 (attack-mode PoW, > 372 chars) -> 200 {"status":"ok"} + Set-Cookie: bypass=<400 chars>
        let mut renew_call_idx = 0usize;
        for _ in 0..5 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let (req_line, headers, body) = read_http_request(&mut stream);
            seen_srv.lock().unwrap().push((
                req_line.clone(),
                headers.clone(),
                String::from_utf8_lossy(&body).into_owned(),
            ));

            if req_line.starts_with("GET /captcha.js ") {
                let session_88 = "A".repeat(88);
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: /.global/captchas/65f0a1b2c3d4e5f601234567\r\nSet-Cookie: captchaid=65f0a1b2c3d4e5f601234567{session_88}; Path=/\r\nSet-Cookie: captchaexpiration=Sat, 28 Nov 2026 12:00:00 GMT; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if req_line.starts_with("GET /.global/captchas/65f0a1b2c3d4e5f601234567 ") {
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    captcha_png_srv.len()
                );
                let _ = stream.write_all(hdr.as_bytes());
                let _ = stream.write_all(&captcha_png_srv);
            } else if req_line.starts_with("POST /solveCaptcha.js?json=1 ") {
                let json = r#"{"status":"ok","data":null}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                    json.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if req_line.starts_with("POST /renewBypass.js?json=1 ") {
                renew_call_idx += 1;
                let bypass_token = if renew_call_idx == 1 {
                    format!("65f0a1b2c3d4e5f601234567{}", "B".repeat(300)) // 324 chars <= 372 (non-PoW)
                } else {
                    format!("65f0a1b2c3d4e5f601234567{}", "P".repeat(680)) // 704 chars > 372 (attack-mode PoW)
                };
                let json = r#"{"status":"ok","data":null}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: bypass={bypass_token}; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                    json.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        }
    });

    let sb = TestSandbox::new("ms06_lynx_captcha_and_bypass");
    let mut site = ChanSite::eight_chan_moe();
    site.api_base = base_url.clone();
    site.image_base = base_url.clone();
    site.static_base = base_url.clone();
    site.sys_base = base_url.clone();
    assert_eq!(site.dialect, ChanDialect::LynxChan);

    let zero_rl = RateLimitConfig {
        enforce_rate_limits: false,
        ..Default::default()
    };
    let repo = ChanRepository::with_rate_limits(site.clone(), zero_rl, sb.path().join("storage"));
    let scoped = repo.scoped_for_site(&SiteId::eight_chan_moe(), false);

    // 1. Fetch `/captcha.js` -> follows 302 to `/.global/captchas/{24-hex-id}` AND ingests `captchaid` as AccessCookie!
    let img_cap = scoped
        .fetch_lynxchan_captcha()
        .await
        .expect("fetch /captcha.js");
    assert_eq!(img_cap.width, 300);
    assert_eq!(img_cap.height, 100);
    assert_eq!(img_cap.image_bytes, captcha_png);
    assert!(img_cap.captcha_id.starts_with("65f0a1b2c3d4e5f601234567"));

    let dom = site.primary_cookie_domain();
    repo.cookie_store().read(|cs| {
        let jar = cs.origins.get(&dom).expect("loopback lynx cookie jar");
        let cap_cookie = jar.cookies.get("captchaid").expect("captchaid stored");
        assert_eq!(
            cap_cookie.class,
            CookieClass::Access,
            "captchaid must be classified as AccessCookie"
        );
    });

    // 2. Pre-solve via `POST /solveCaptcha.js?json=1`
    let solve_cookies = scoped
        .solve_lynxchan_captcha(&img_cap.captcha_id, "a1b2c3")
        .await
        .expect("solveCaptcha.js");
    let _ = solve_cookies;

    // 3. Renew bypass (non-PoW, <= 372 chars) -> Active!
    let renew_active = scoped
        .renew_lynxchan_bypass("a1b2c3")
        .await
        .expect("renewBypass non-PoW");
    assert!(matches!(renew_active, BypassRenewOutcome::Active { .. }));

    // 4. Renew bypass when server is in attack-mode PoW (`bypass.len() > 372`) -> RequiresBrowserPow (NEVER solves PoW!)
    let renew_pow = scoped
        .renew_lynxchan_bypass("a1b2c3")
        .await
        .expect("renewBypass PoW");
    assert!(matches!(
        renew_pow,
        BypassRenewOutcome::RequiresBrowserPow { .. }
    ));

    let _ = server_handle.join();

    // Verify solveCaptcha & renewBypass carried Cookie: captchaid=... and never issued /validateBypass.js
    let reqs = seen_requests.lock().unwrap();
    assert_eq!(reqs.len(), 5);
    assert!(
        reqs.iter()
            .all(|(line, _, _)| !line.contains("validateBypass")),
        "Client must NEVER automatically call /validateBypass.js or solve PoW"
    );
    assert!(
        reqs[2].1.to_ascii_lowercase().contains("captchaid="),
        "POST /solveCaptcha.js must send Cookie: captchaid=..., got headers:\n{}",
        reqs[2].1
    );
    assert!(
        reqs[2].2.contains("a1b2c3"),
        "POST /solveCaptcha.js body must carry 6-char answer"
    );
}

#[tokio::test]
async fn test_lynxchan_new_thread_reply_multi_file_bypassable_you_persistence_and_content_actions_delete() {
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use bough_plugin_chan::core::{Message, QuickReplyMessage};
    use bough_plugin_chan::model::api::posting::{DeletePostRequest, PostWriteError};
    use bough_plugin_chan::model::api::RateLimitConfig;
    use bough_plugin_chan::model::archive_store::ArchiveStore;
    use bough_runtime::{MediaStore, PluginStateRef, PluginUpdateContext};

    let sb = TestSandbox::new("ms06_lynx_write_and_delete");
    let file_a = sb.path().join("alpha.png");
    let file_b = sb.path().join("beta.png");
    std::fs::write(&file_a, make_test_png_bytes(4, 4)).expect("write alpha");
    std::fs::write(&file_b, make_test_png_bytes(6, 6)).expect("write beta");

    let captured: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let cap_srv = Arc::clone(&captured);

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("addr");
    let base_url = format!("http://{addr}");

    let server_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let server_stop_srv = Arc::clone(&server_stop);
    let server_handle = std::thread::spawn(move || {
        let mut new_thread_calls = 0usize;
        while !server_stop_srv.load(std::sync::atomic::Ordering::Acquire) {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            if server_stop_srv.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }
            let (req_line, _headers, body) = read_http_request(&mut stream);
            if req_line.is_empty() {
                continue;
            }
            if req_line.starts_with("POST ") {
                let body_str = String::from_utf8_lossy(&body).into_owned();
                cap_srv.lock().unwrap().push((req_line.clone(), body_str));
            }

            let json = if req_line.starts_with("POST /newThread.js?json=1 ") {
                new_thread_calls += 1;
                if new_thread_calls == 1 {
                    r#"{"status":"bypassable","data":null}"#
                } else {
                    r#"{"status":"ok","data":50100}"#
                }
            } else if req_line.starts_with("POST /replyThread.js?json=1 ") {
                r#"{"status":"ok","data":50125}"#
            } else if req_line.starts_with("POST /contentActions.js?json=1 ") {
                r#"{"status":"ok","data":{"removedThreads":0,"removedPosts":1}}"#
            } else {
                r#"{"threadId":50100,"boardUri":"tech","posts":[]}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                json.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let mut site = ChanSite::eight_chan_moe();
    site.api_base = base_url.clone();
    site.image_base = base_url.clone();
    site.static_base = base_url.clone();
    site.sys_base = base_url.clone();

    let storage_dir = sb.path().join("storage");
    let mut settings = bough_plugin_chan::model::settings::AppSettings {
        storage_directory: storage_dir.clone(),
        deletion_password: "ten_char_pw".to_string(), // 11 chars -> must cap to "ten_char" (8 chars) on LynxChan!
        ..Default::default()
    };
    let _ = settings.site_registry.upsert_site(site.clone());

    let mut core = ChanCore::with_settings(settings);
    core.repo = ChanRepository::with_rate_limits(
        ChanSite::four_chan(),
        RateLimitConfig {
            enforce_rate_limits: false,
            ..Default::default()
        },
        &storage_dir,
    );
    // Register loopback 8chan.moe inside core.repo
    let mut reg = core.settings.site_registry.clone();
    let _ = reg.upsert_site(site.clone());
    core.settings.site_registry = reg;
    core.rebuild_repo_transport();
    core.repo.apply_rate_limits(RateLimitConfig {
        enforce_rate_limits: false,
        ..Default::default()
    });

    let scoped_lynx = core.repo.scoped_for_site(&SiteId::eight_chan_moe(), false);
    let lynx_caps = core.repo.capabilities(&SiteId::eight_chan_moe(), Some("tech"));

    // 1. First newThread.js submission returns `status: "bypassable"` -> surfaces BlockBypassRequired!
    let mut op_draft = PostDraft {
        name: "Lain#trip".to_string(),
        subject: "LynxChan Thread".to_string(),
        comment: "Opening post body".to_string(),
        captcha_response: "1a2b3c".to_string(),
        ..Default::default()
    };
    assert!(op_draft.add_attachment(
        DraftAttachment::from_path(file_a.clone()),
        lynx_caps.max_attachments_per_post,
    ));
    let (op_req, op_sub, op_com) = op_draft
        .prepare_submission_for_site(
            &SiteId::eight_chan_moe(),
            &lynx_caps,
            "tech",
            None,
            &core.settings.deletion_password,
        )
        .expect("prepare newThread");

    let first_err = scoped_lynx
        .submit_post_structured(&op_req)
        .await
        .expect_err("first attempt must report bypassable");
    assert!(matches!(
        first_err,
        PostWriteError::BlockBypassRequired {
            can_renew_via_captcha: true,
            ..
        }
    ));

    // Apply `first_err` onto `op_draft` -> projects `CaptchaPrompt::BlockBypassRequired`!
    op_draft.apply_write_error(first_err);
    let proj = op_draft.project_view_spec(
        &site,
        &SiteId::four_chan(),
        &TabKind::View(ChanRoute::Board {
            site: "8chan.moe".to_string(),
            board_code: "tech".to_string(),
            page: 1,
        }),
        Vec::new(),
        None,
        false,
        Instant::now(),
    );
    assert!(matches!(
        proj.captcha_prompt,
        CaptchaPrompt::BlockBypassRequired {
            can_renew_via_captcha: true,
            ..
        }
    ));

    // 2. Second newThread.js attempt succeeds -> returns thread_no = 50100, post_no = 50100!
    let op_outcome = scoped_lynx
        .submit_post_structured(&op_req)
        .await
        .expect("second newThread succeeds");
    assert_eq!(op_outcome.board, "tech");
    assert_eq!(op_outcome.thread_no, 50100);
    assert_eq!(op_outcome.post_no, 50100);

    // 3. Submit a multi-file + `sage` reply via `replyThread.js?json=1` and process through `ChanCore`
    let mut reply_draft = PostDraft {
        spoiler: true,
        comment: ">>50100\nMulti-attachment reply!".to_string(),
        captcha_response: "deadbe".to_string(),
        ..Default::default()
    };
    reply_draft.toggle_sage_for_site(&lynx_caps);
    assert!(reply_draft.add_attachment(
        DraftAttachment::from_path(file_a.clone()),
        lynx_caps.max_attachments_per_post,
    ));
    assert!(reply_draft.add_attachment(
        DraftAttachment::from_path(file_b.clone()),
        lynx_caps.max_attachments_per_post,
    ));
    assert!(reply_draft.add_attachment(
        DraftAttachment::from_clipboard_png("pasted.png", make_test_png_bytes(2, 2)),
        lynx_caps.max_attachments_per_post,
    ));
    let (rep_req, rep_sub, rep_com) = reply_draft
        .prepare_submission_for_site(
            &SiteId::eight_chan_moe(),
            &lynx_caps,
            "tech",
            Some(50100),
            &core.settings.deletion_password,
        )
        .expect("prepare replyThread");
    assert_eq!(rep_req.password, "ten_char");
    assert!(rep_req.sage);
    assert!(rep_req.options.is_empty());

    let rep_outcome = scoped_lynx
        .submit_post_structured(&rep_req)
        .await
        .expect("replyThread succeeds");
    assert_eq!(rep_outcome.thread_no, 50100);
    assert_eq!(rep_outcome.post_no, 50125);

    // Feed `SitePostSubmitted` for both OP #50100 and Reply #50125 into `ChanCore` and verify `(You)` + capped 8-char password in RAM & SQLite!
    let thread_route = ChanRoute::Thread {
        site: "8chan.moe".to_string(),
        board_code: "tech".to_string(),
        thread_no: 50100,
        title: "LynxChan Thread".to_string(),
    };
    let plug_route =
        PluginRoute::from_typed(CHAN_PLUGIN_ID, core.route_meta(&thread_route), &thread_route)
            .unwrap();
    let mut tree = TabTree::new();
    let tab_id = tree.add_tab(
        None,
        "[8chan.moe] /tech/ - LynxChan Thread".to_string(),
        ShellTabKind::View(plug_route),
    );
    let (ws, _) =
        ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, WindowGeometry::default());
    let mut tabs: bough_core::PluginTabStore<bough_plugin_chan::core::TabSession> =
        bough_core::PluginTabStore::new();
    let mut media = MediaStore::new();
    let topo = ChanTopology::new(&ws, CHAN_PLUGIN_ID, Some(tab_id), &[]);

    for (is_new, sub, com, outc) in [
        (true, op_sub, op_com, op_outcome),
        (false, rep_sub, rep_com, rep_outcome),
    ] {
        let outcome = core.update(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            },
            Message::QuickReplyForTab(
                tab_id,
                QuickReplyMessage::SitePostSubmitted {
                    tab_id,
                    site_id: SiteId::eight_chan_moe(),
                    is_new_thread: is_new,
                    password: "ten_char_pw".to_string(),
                    subject: sub,
                    comment: com,
                    result: Ok(outc),
                },
            ),
        );
        // Await background SQLite user_post persistence futures
        let (_ready, futs) = outcome.tasks.into_parts();
        for fut in futs {
            let _ = fut.await;
        }
    }

    assert!(tabs.get(tab_id).unwrap().is_you_post(50100));
    assert!(tabs.get(tab_id).unwrap().is_you_post(50125));
    assert_eq!(
        tabs.get(tab_id).unwrap().you_posts().get(&50125).map(String::as_str),
        Some("ten_char"),
        "(You) deletion password must be capped to <= 8 chars on LynxChan"
    );

    let store_lynx = ArchiveStore::with_site(&storage_dir, SiteId::eight_chan_moe());
    let db_lynx_you = store_lynx.get_user_posts_for_board("tech");
    assert_eq!(db_lynx_you.get(&50100).map(String::as_str), Some("ten_char"));
    assert_eq!(db_lynx_you.get(&50125).map(String::as_str), Some("ten_char"));

    let store_4chan = ArchiveStore::with_site(&storage_dir, SiteId::four_chan());
    assert!(
        store_4chan.get_user_posts_for_board("tech").is_empty(),
        "8chan.moe (You) posts must never leak into 4chan's SQLite partition"
    );

    // 4. Delete uploads only (`deleteUploads = "true"`) on reply #50125, then delete reply #50125, then delete OP #50100!
    scoped_lynx
        .delete_post_in_thread(
            &DeletePostRequest {
                board: "tech".to_string(),
                thread_no: Some(50100),
                post_no: 50125,
                password: "ten_char_pw".to_string(), // must be capped to 8 chars on wire!
                image_only: true,
            },
            Some(50100),
        )
        .await
        .expect("file-only delete on reply");

    scoped_lynx
        .delete_post_in_thread(
            &DeletePostRequest {
                board: "tech".to_string(),
                thread_no: Some(50100),
                post_no: 50125,
                password: "ten_char".to_string(),
                image_only: false,
            },
            Some(50100),
        )
        .await
        .expect("full delete on reply");

    scoped_lynx
        .delete_post_in_thread(
            &DeletePostRequest {
                board: "tech".to_string(),
                thread_no: Some(50100),
                post_no: 50100,
                password: "ten_char".to_string(),
                image_only: false,
            },
            Some(50100),
        )
        .await
        .expect("OP delete");

    server_stop.store(true, std::sync::atomic::Ordering::Release);
    let _ = std::net::TcpStream::connect(addr);
    let _ = server_handle.join();

    // Assert wire multipart fields for newThread.js, replyThread.js, and contentActions.js!
    let log = captured.lock().unwrap();
    assert_eq!(log.len(), 6);

    let (_, ref new_body) = log[1];
    assert!(new_body.contains("name=\"boardUri\"\r\n\r\ntech\r\n"));
    assert!(!new_body.contains("name=\"threadId\""));
    assert!(new_body.contains("name=\"message\"\r\n\r\nOpening post body\r\n"));
    assert!(new_body.contains("name=\"subject\"\r\n\r\nLynxChan Thread\r\n"));
    assert!(new_body.contains("name=\"name\"\r\n\r\nLain#trip\r\n"));
    assert!(new_body.contains("name=\"password\"\r\n\r\nten_char\r\n"));
    assert!(new_body.contains("name=\"captcha\"\r\n\r\n1a2b3c\r\n"));
    assert_eq!(new_body.matches("name=\"files\"; filename=\"").count(), 1);

    let (_, ref rep_body) = log[2];
    assert!(rep_body.contains("name=\"boardUri\"\r\n\r\ntech\r\n"));
    assert!(rep_body.contains("name=\"threadId\"\r\n\r\n50100\r\n"));
    assert!(rep_body.contains("name=\"sage\"\r\n\r\ntrue\r\n"));
    assert!(!rep_body.contains("name=\"email\"\r\n\r\nsage\r\n"));
    assert!(rep_body.contains("name=\"spoiler\"\r\n\r\ntrue\r\n"));
    assert!(rep_body.contains("name=\"password\"\r\n\r\nten_char\r\n"));
    assert_eq!(
        rep_body.matches("name=\"files\"; filename=\"").count(),
        3,
        "replyThread.js must attach all 3 files as 'files' multipart parts"
    );

    let (_, ref del_uploads_body) = log[3];
    assert!(del_uploads_body.contains("name=\"action\"\r\n\r\ndelete\r\n"));
    assert!(del_uploads_body.contains("name=\"password\"\r\n\r\nten_char\r\n"));
    assert!(del_uploads_body.contains("name=\"deleteUploads\"\r\n\r\ntrue\r\n"));
    assert!(del_uploads_body.contains("name=\"tech-50100-50125\"\r\n\r\ntrue\r\n"));

    let (_, ref del_reply_body) = log[4];
    assert!(del_reply_body.contains("name=\"action\"\r\n\r\ndelete\r\n"));
    assert!(!del_reply_body.contains("name=\"deleteUploads\""));
    assert!(del_reply_body.contains("name=\"tech-50100-50125\"\r\n\r\ntrue\r\n"));

    let (_, ref del_op_body) = log[5];
    assert!(del_op_body.contains("name=\"action\"\r\n\r\ndelete\r\n"));
    assert!(del_op_body.contains("name=\"tech-50100\"\r\n\r\ntrue\r\n"));
}

#[tokio::test]
async fn test_eight_chan_moe_private_tab_reply_deletion_sends_board_thread_post_key() {
    use bough_core::{PluginTabStore, ShellTabKind, TabTree, TestSandbox, WindowGeometry};
    use bough_plugin_chan::CHAN_PLUGIN_ID;
    use bough_plugin_chan::core::{ChanCore, Message, PostStreamMessage, QuickReplyMessage};
    use bough_plugin_chan::model::api::{ChanSite, Post, SiteId, Thread};
    use bough_plugin_chan::model::session::TabSession;
    use bough_plugin_chan::model::settings::AppSettings;
    use bough_plugin_chan::model::tab::ChanRoute;
    use bough_runtime::{
        MediaStore, PluginCore, PluginRoute, PluginRouteMeta, PluginStateRef, PluginTopology,
        PluginUpdateContext, RuntimeWindowId, ShellWorkspace,
    };
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let sandbox = TestSandbox::new("eight_chan_private_tab_reply_delete");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let captured_bodies = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured_bg = Arc::clone(&captured_bodies);

    let srv_handle = std::thread::spawn(move || {
        while !stop_bg.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(300)));
                    let mut raw = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => {
                                raw.extend_from_slice(&chunk[..n]);
                                if let Some(hdr_end) =
                                    raw.windows(4).position(|w| w == b"\r\n\r\n")
                                {
                                    let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]);
                                    let clen = hdr_str
                                        .lines()
                                        .find_map(|l| {
                                            l.split_once(':').and_then(|(k, v)| {
                                                k.trim()
                                                    .eq_ignore_ascii_case("content-length")
                                                    .then(|| v.trim().parse::<usize>().ok())
                                                    .flatten()
                                            })
                                        })
                                        .unwrap_or(0);
                                    if raw.len() >= hdr_end + 4 + clen {
                                        break;
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    captured_bg
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&raw).into_owned());
                    let resp_json = "{\"status\":\"ok\",\"data\":{\"removedThreads\":0,\"removedPosts\":1}}";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_json.len(),
                        resp_json
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let base_url = format!("http://{addr}");
    let mut moe_site = ChanSite::eight_chan_moe();
    moe_site.api_base = base_url.clone();
    moe_site.image_base = base_url.clone();
    moe_site.static_base = base_url.clone();
    moe_site.sys_base = base_url;

    let mut settings = AppSettings {
        storage_directory: sandbox.path().to_path_buf(),
        screenshots_directory: sandbox.path().join("screenshots"),
        auto_update_threads: false,
        deletion_password: "priv8pw!".to_string(),
        ..AppSettings::default()
    };
    settings.site_registry.upsert_site(moe_site);

    let mut core = ChanCore::with_settings(settings);
    let mut tabs = PluginTabStore::<TabSession>::new();
    let mut media = MediaStore::new();

    // Create a PRIVATE window (`RuntimeWindowId` with `is_private = true` on tab) on `8chan.moe:/tech/#77000`
    let route = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        PluginRouteMeta {
            canonical_uri: Some("https://8chan.moe/tech/res/77000.html".to_string()),
            default_title: "[8chan.moe] /tech/ - #77000".to_string(),
            icon: "💬".to_string(),
            display_type: "Thread".to_string(),
        },
        &ChanRoute::Thread {
            board_code: "tech".to_string(),
            thread_no: 77_000,
            title: "Private LynxChan".to_string(),
            site: "8chan.moe".to_string(),
        },
    )
    .unwrap();
    let mut tree = TabTree::new();
    let priv_tid = tree.add_private_tab(
        None,
        "[8chan.moe] /tech/ - #77000".to_string(),
        ShellTabKind::View(route),
    );
    let (ws, _) =
        ShellWorkspace::from_single_tree(RuntimeWindowId(1), tree, WindowGeometry::default());

    let mut op = Post {
        no: 77_000,
        resto: 0,
        time: 1_725_000_000,
        com: Some("Private OP".to_string()),
        ..Default::default()
    };
    op.stamp_context(&SiteId::eight_chan_moe(), "tech", 77_000);
    let mut reply = Post {
        no: 77_042,
        resto: 77_000,
        time: 1_725_000_010,
        com: Some("Private reply to delete".to_string()),
        ..Default::default()
    };
    reply.stamp_context(&SiteId::eight_chan_moe(), "tech", 77_000);

    {
        let st = tabs.entry_or_default(priv_tid, true);
        st.set_active_site(SiteId::eight_chan_moe());
        st.set_thread_data(Some(Thread::new(vec![op, reply])));
        st.record_live_you_post_for_site(
            &SiteId::eight_chan_moe(),
            Some("tech"),
            77_042,
            "priv8pw!",
        );
    }

    // Open delete confirmation for reply #77042 and confirm deletion inside the PrivateTab
    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(priv_tid), &[]);
    let _ = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        Message::PostStream(PostStreamMessage::OpenDeletePost(77_042)),
    );
    assert_eq!(
        tabs.get(priv_tid)
            .and_then(|s| s.delete_confirm())
            .and_then(|d| d.thread_no),
        Some(77_000),
        "PrivateTab delete confirmation must capture explicit parent thread_no = 77000"
    );

    let topo = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(priv_tid), &[]);
    let confirm_out = PluginCore::update(
        &mut core,
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        Message::QuickReply(QuickReplyMessage::ConfirmDelete { image_only: false }),
    );
    for done_msg in confirm_out.tasks.collect_all().await {
        let topo2 = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(priv_tid), &[]);
        let _ = PluginCore::update(
            &mut core,
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: topo2,
                media: &mut media,
            },
            done_msg,
        );
    }

    stop.store(true, Ordering::Release);
    let _ = std::net::TcpStream::connect(addr);
    let _ = srv_handle.join();

    let reqs = captured_bodies.lock().unwrap();
    assert!(
        !reqs.is_empty(),
        "Expected POST /contentActions.js?json=1 request from PrivateTab delete"
    );
    assert!(
        reqs[0].contains("name=\"tech-77000-77042\"\r\n\r\ntrue\r\n"),
        "PrivateTab 8chan.moe reply delete must format '{{board}}-{{thread}}-{{post}}' ('tech-77000-77042'), got:\n{}",
        reqs[0]
    );
    assert!(
        !sandbox.path().join("8chan.moe").exists(),
        "PrivateTab reply deletion must never create 8chan.moe ArchiveStore directories on disk"
    );
}



