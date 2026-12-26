
#[cfg(feature = "iced")]
mod common;
use scry_core::{CookieClass, DEFAULT_SHELL_USER_AGENT};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanCore};
use scry_runtime::{
    RuntimeRouter, SettingsController, SettingsEvent, ShellProfile, ShellSettingsMessage,
};

#[test]
fn test_chan_plugin_loads_cookies_exposes_domain_specs_and_syncs_shell_privacy() {
    let sandbox = scry_core::TestSandbox::new("chan_cookie_slice1");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());

    // 1. Seed a canonical `plugins/chan/cookies.json` before `init_all`
    let chan_data_dir = profile.data_dir.join("plugins").join(CHAN_PLUGIN_ID);
    std::fs::create_dir_all(&chan_data_dir).expect("create chan plugin data dir");
    let cookie_file = chan_data_dir.join("cookies.json");
    let mut seed_store = scry_core::CookieStore::new();
    for (name, val, class) in [
        ("4chan_pass", "legacy_verified_email_tok", CookieClass::Account),
        ("pass_id", "legacy_pass_id_99", CookieClass::Account),
        ("pass_enabled", "1", CookieClass::Account),
        ("cf_clearance", "legacy_cf_tok", CookieClass::Access),
    ] {
        let _ = seed_store.upsert_cookie(
            scry_core::StoredCookie {
                name: name.to_string(),
                value: val.to_string(),
                domain: "4chan.org".to_string(),
                host_only: false,
                path: "/".to_string(),
                secure: true,
                expires_at: None,
                class,
                class_overridden: false,
            },
            &[],
        );
    }
    seed_store
        .metadata
        .insert("captcha_ticket".to_string(), "legacy_tkt_42".to_string());
    std::fs::write(
        &cookie_file,
        serde_json::to_string_pretty(&seed_store).expect("serialize cookies.json"),
    )
    .expect("seed cookies.json");

    let mut settings = SettingsController::load(profile.clone());
    let mut router = RuntimeRouter::new();
    router.register_plugin(ChanCore::new_plugin());
    let _ = router.init_all(settings.profile(), settings.shell_settings());

    // 2. Verify `PluginCore::cookie_store()` & `cookie_domains()` via `RuntimeRouter`
    let shared = router
        .plugin_cookie_store(CHAN_PLUGIN_ID)
        .expect("ChanCore must expose SharedCookieStore");
    assert_eq!(shared.cookie_path().as_deref(), Some(cookie_file.as_path()));

    let domains = router.plugin_cookie_domains(CHAN_PLUGIN_ID);
    assert!(
        domains.iter().any(|d| {
            d.primary_domain == "4chan.org"
                && d.alias_domains.contains(&"4channel.org".to_string())
                && d.alias_domains.contains(&"4cdn.org".to_string())
        }),
        "ChanSite CookieDomainSpec must group 4chan.org + 4channel.org + 4cdn.org: {domains:?}"
    );
    assert!(
        domains
            .iter()
            .any(|d| d.primary_domain == "desuarchive.org" && d.alias_domains.is_empty()),
        "ExternalArchive CookieDomainSpec must isolate desuarchive.org with zero aliases: {domains:?}"
    );

    // 3. Verify legacy flat cookies migrated into `4chan.org` origin jar + `captcha_ticket` metadata
    let chan = router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("downcast ChanCore");
    assert!(chan.cookie_store.has_active_pass());
    assert!(chan.cookie_store.has_posting_cookie());
    assert_eq!(
        chan.cookie_store.captcha_ticket().as_deref(),
        Some("legacy_tkt_42")
    );
    assert!(chan.settings_state.has_active_pass);
    assert!(chan.settings_state.has_posting_cookie);
    assert!(chan.settings_state.has_captcha_ticket);

    let snap = shared.snapshot();
    let chan_jar = snap
        .origins
        .get("4chan.org")
        .expect("legacy cookies migrated into 4chan.org jar");
    assert_eq!(
        chan_jar.cookies.get("cf_clearance").map(|c| c.class),
        Some(CookieClass::Access)
    );
    assert_eq!(
        chan_jar.cookies.get("4chan_pass").map(|c| c.class),
        Some(CookieClass::Account)
    );
    assert_eq!(
        chan_jar.cookies.get("pass_id").map(|c| c.class),
        Some(CookieClass::Account)
    );

    // Zero leakage of 4chan cookies to desuarchive.org
    assert_eq!(
        shared.cookie_header_for_url("https://desuarchive.org/_/api/chan/thread/?board=g&num=1", false, false),
        None
    );
    // Normal tab on 4chan sends Access + Account cookies; PrivateTab sends ONLY Access by default
    let pub_hdr = shared
        .cookie_header_for_url("https://a.4cdn.org/g/thread/1.json", false, false)
        .expect("public 4cdn header");
    assert!(pub_hdr.contains("cf_clearance=legacy_cf_tok"));
    assert!(pub_hdr.contains("4chan_pass=legacy_verified_email_tok"));
    let priv_hdr = shared
        .cookie_header_for_url("https://a.4cdn.org/g/thread/1.json", true, false)
        .expect("private 4cdn header");
    assert_eq!(priv_hdr, "cf_clearance=legacy_cf_tok");

    // 4. Verify clean default User-Agent (no custom app/0.1.0 token) and live ShellSettings sync
    assert_eq!(chan.repo.default_user_agent(), DEFAULT_SHELL_USER_AGENT);
    assert!(!chan.repo.default_user_agent().contains("/0.1.0"));
    assert!(!chan.repo.use_account_cookies_in_private_tabs());

    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs(true),
            false,
        ),
        &mut router,
    );
    let custom_ua = "Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0";
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetDefaultUserAgent(custom_ua.to_string()),
            false,
        ),
        &mut router,
    );

    let chan_after = router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("downcast ChanCore");
    assert!(chan_after.repo.use_account_cookies_in_private_tabs());
    assert_eq!(chan_after.repo.default_user_agent(), custom_ua);
}

#[derive(Debug, Clone)]
struct RecordedHttpRequest {
    path: String,
    headers: std::collections::HashMap<String, String>,
}

struct LoopbackMockServer {
    addr: std::net::SocketAddr,
    requests: std::sync::Arc<std::sync::Mutex<Vec<RecordedHttpRequest>>>,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl LoopbackMockServer {
    fn spawn<F>(bind_ip: &str, handler: F) -> Self
    where
        F: Fn(&RecordedHttpRequest) -> (u16, Vec<(String, String)>, Vec<u8>) + Send + Sync + 'static,
    {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(format!("{bind_ip}:0"))
            .unwrap_or_else(|_| std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback"));
        listener
            .set_nonblocking(true)
            .expect("set_nonblocking on mock listener");
        let addr = listener.local_addr().expect("local_addr");
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let reqs_bg = std::sync::Arc::clone(&requests);
        let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let shutdown_bg = std::sync::Arc::clone(&shutdown);
        let handler = std::sync::Arc::new(handler);

        let join = std::thread::spawn(move || {
            while !shutdown_bg.load(std::sync::atomic::Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ =
                            stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                        let mut buf = Vec::with_capacity(4096);
                        let mut chunk = [0_u8; 2048];
                        loop {
                            match stream.read(&mut chunk) {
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
                        let raw = String::from_utf8_lossy(&buf);
                        let head = raw.split("\r\n\r\n").next().unwrap_or("");
                        let mut lines = head.lines();
                        let req_line = lines.next().unwrap_or("");
                        let path = req_line
                            .split_whitespace()
                            .nth(1)
                            .unwrap_or("/")
                            .to_string();
                        let mut headers = std::collections::HashMap::new();
                        for line in lines {
                            if let Some((k, v)) = line.split_once(':') {
                                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                            }
                        }
                        let rec = RecordedHttpRequest { path, headers };
                        if let Ok(mut g) = reqs_bg.lock() {
                            g.push(rec.clone());
                        }
                        let (status, resp_headers, body) = handler(&rec);
                        let reason = match status {
                            200 => "OK",
                            304 => "Not Modified",
                            403 => "Forbidden",
                            404 => "Not Found",
                            503 => "Service Unavailable",
                            _ => "Status",
                        };
                        let mut resp_head = format!(
                            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                            body.len()
                        );
                        for (hk, hv) in resp_headers {
                            resp_head.push_str(&format!("{hk}: {hv}\r\n"));
                        }
                        resp_head.push_str("\r\n");
                        let _ = stream.write_all(resp_head.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            requests,
            shutdown,
            join: Some(join),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn recorded(&self) -> Vec<RecordedHttpRequest> {
        self.requests.lock().expect("lock recorded").clone()
    }
}

impl Drop for LoopbackMockServer {
    fn drop(&mut self) {
        self.shutdown
            .store(true, std::sync::atomic::Ordering::Release);
        let _ = std::net::TcpStream::connect(self.addr);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

#[tokio::test]
async fn test_chan_client_loopback_cf_challenge_multi_archive_fallback_private_isolation_and_cdn_referer() {
    use scry_plugin_chan::model::api::{
        ApiError, ChanSite, ExternalArchiveKind, ExternalArchiveProvider, RateLimitConfig,
    };
    use scry_plugin_chan::model::archive_store::VALID_1X1_PNG;
    use scry_plugin_chan::model::cookie_store::ChanCookieStore;
    use scry_plugin_chan::model::repository::ChanRepository;

    let sandbox = scry_core::TestSandbox::new("chan_client_cf_loopback");
    let cookie_file = sandbox.join("cookies.json");
    let storage_dir = sandbox.join("storage");

    let desu_bound_ua =
        "Mozilla/5.0 (X11; Linux x86_64; rv:135.0) Gecko/20100101 DesuBoundUA/135.0";

    // 4. Separate CDN server on 127.0.0.4 serving 1x1 PNG
    let cdn_server = LoopbackMockServer::spawn("127.0.0.4", move |_req| {
        (
            200,
            vec![("Content-Type".to_string(), "image/png".to_string())],
            VALID_1X1_PNG.to_vec(),
        )
    });
    let cdn_media_url = format!("{}/g/image/1700000777001.png", cdn_server.base_url());
    let cdn_thumb_url = format!("{}/g/thumb/1700000777001s.jpg", cdn_server.base_url());
    let cdn_media_for_desu = cdn_media_url.clone();
    let cdn_thumb_for_desu = cdn_thumb_url.clone();

    // 2. Primary ExternalArchive #1 on 127.0.0.2 (Cloudflare-gated unless cf_clearance + DesuBoundUA match)
    let desu_server = LoopbackMockServer::spawn("127.0.0.2", move |req| {
        let ua = req.headers.get("user-agent").map(String::as_str).unwrap_or("");
        let cookie = req.headers.get("cookie").map(String::as_str).unwrap_or("");
        assert!(
            !cookie.contains("4chan_pass") && !cookie.contains("pass_id"),
            "ChanSite AccountCookies MUST NEVER leak to ExternalArchive 127.0.0.2! Got Cookie: {cookie}"
        );
        let has_clearance = cookie.contains("cf_clearance=desu_cf_ok");
        if has_clearance && ua == desu_bound_ua {
            if req.path.contains("num=777001") {
                let body = format!(
                    r#"{{"777001":{{"op":{{"num":"777001","thread_num":"777001","op":"1","timestamp":1700000777,"name":"Anonymous","title":"Recovered From Desu","comment":"Desu OP body","media":{{"media_orig":"1700000777001.png","media_filename":"diagram.png","media_w":1,"media_h":1,"preview_w":1,"preview_h":1,"media_link":"{cdn_media_for_desu}","thumb_link":"{cdn_thumb_for_desu}"}}}}}}}}"#
                );
                return (
                    200,
                    vec![
                        ("Content-Type".to_string(), "application/json".to_string()),
                        (
                            "Set-Cookie".to_string(),
                            "__cf_bm=desu_rolling_200; Path=/".to_string(),
                        ),
                    ],
                    body.into_bytes(),
                );
            }
            return (404, Vec::new(), br#"{"error":"Thread not found."}"#.to_vec());
        }

        // Return 403 Cloudflare challenge (attempting to clobber cf_clearance, which must be ignored!)
        let cf_html = b"<!DOCTYPE html><html><head><title>Just a moment...</title></head><body><script>window._cf_chl_opt={};</script></body></html>".to_vec();
        (
            403,
            vec![
                ("cf-mitigated".to_string(), "challenge".to_string()),
                ("Content-Type".to_string(), "text/html".to_string()),
                (
                    "Set-Cookie".to_string(),
                    "cf_clearance=deleted; Max-Age=0; Path=/".to_string(),
                ),
                (
                    "Set-Cookie".to_string(),
                    "__cf_bm=desu_chall_bm; Path=/".to_string(),
                ),
            ],
            cf_html,
        )
    });

    // 3. Secondary ExternalArchive #2 on 127.0.0.3 (has thread 777002, 404s on 777001)
    let plebs_server = LoopbackMockServer::spawn("127.0.0.3", move |req| {
        let cookie = req.headers.get("cookie").map(String::as_str).unwrap_or("");
        assert!(
            !cookie.contains("4chan_pass") && !cookie.contains("desu_cf_ok"),
            "Zero cross-origin cookie leakage to secondary archive 127.0.0.3! Got: {cookie}"
        );
        if req.path.contains("num=777002") {
            let body = r#"{"777002":{"op":{"num":"777002","thread_num":"777002","op":"1","timestamp":1700000778,"name":"Anonymous","title":"Fallback From Plebs","comment":"Loaded from archive #2"}}}"#;
            (
                200,
                vec![("Content-Type".to_string(), "application/json".to_string())],
                body.as_bytes().to_vec(),
            )
        } else {
            (404, Vec::new(), br#"{"error":"Not found"}"#.to_vec())
        }
    });

    // 1. ChanSite server on 127.0.0.1 (live thread 888001, 404s on 777001 & 777002)
    let chan_server = LoopbackMockServer::spawn("127.0.0.1", move |req| {
        if req.path.contains("/g/thread/888001.json") {
            let body = r#"{"posts":[{"no":888001,"resto":0,"time":1700000888,"name":"Anonymous","sub":"Live Chan Thread","com":"Hello live"}]}"#;
            (
                200,
                vec![
                    ("Content-Type".to_string(), "application/json".to_string()),
                    (
                        "Set-Cookie".to_string(),
                        "__cf_bm=chan_rolling_bm_priv_or_pub; Path=/".to_string(),
                    ),
                ],
                body.as_bytes().to_vec(),
            )
        } else {
            (404, Vec::new(), b"".to_vec())
        }
    });

    let chan_base = chan_server.base_url();
    let site = ChanSite {
        id: scry_plugin_chan::model::api::SiteId::parse("loopbackchan").unwrap(),
        name: "LoopbackChan".to_string(),
        dialect: scry_plugin_chan::model::api::ChanDialect::FourChan,
        api_base: chan_base.clone(),
        image_base: chan_base.clone(),
        static_base: chan_base.clone(),
        sys_base: chan_base.clone(),
    };
    let archives = vec![
        ExternalArchiveProvider {
            id: "desu-mock".to_string(),
            name: "DesuMock".to_string(),
            domain: "127.0.0.2".to_string(),
            base_url: desu_server.base_url(),
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: vec!["g".to_string()],
            files: vec!["g".to_string()],
            min_interval_ms_override: None,
        },
        ExternalArchiveProvider {
            id: "plebs-mock".to_string(),
            name: "PlebsMock".to_string(),
            domain: "127.0.0.3".to_string(),
            base_url: plebs_server.base_url(),
            kind: ExternalArchiveKind::FoolFuuka,
            enabled: true,
            boards: vec!["g".to_string()],
            files: vec!["g".to_string()],
            min_interval_ms_override: None,
        },
    ];

    let mut cookies = ChanCookieStore::load_from_path_with_site(&cookie_file, &site, &archives);
    cookies.set("4chan_pass", "chan_account_secret");
    cookies.set("cf_clearance", "chan_access_ok");
    cookies.save().expect("save initial cookies");

    let mut repo = ChanRepository::with_rate_limits(
        site.clone(),
        RateLimitConfig {
            enforce_rate_limits: false,
            ..RateLimitConfig::default()
        },
        &storage_dir,
    );
    repo.set_is_sandboxed(true);
    repo.set_cookie_store(cookies.shared().clone());
    repo.set_external_archives(archives.clone());
    let pub_repo = repo.scoped(false);

    // A. Multi-archive fallback: Archive #1 (127.0.0.2) returns 403 CF challenge -> marks 127.0.0.2 challenged
    //    AND continues to Archive #2 (127.0.0.3), returning 200 OK for thread 777002!
    let fallback_thread = pub_repo
        .fetch_thread_raw("g", 777002)
        .await
        .expect("secondary archive 127.0.0.3 must succeed when 127.0.0.2 hits CF challenge");
    assert_eq!(
        fallback_thread.op().and_then(|p| p.sub.as_deref()),
        Some("Fallback From Plebs")
    );
    assert!(
        cookies.shared().is_cf_challenged("127.0.0.2"),
        "127.0.0.2 must be marked CF-challenged"
    );

    // B. All archives fail & #1 hit CF challenge (thread 777001) -> returns ApiError::CloudflareChallenge (NEVER FIXTURE_THREAD!)
    let blocked_err = pub_repo
        .fetch_thread_raw("g", 777001)
        .await
        .expect_err("must fail with CloudflareChallenge instead of synthesizing FIXTURE_THREAD");
    match blocked_err {
        ApiError::CloudflareChallenge { ref domain, .. } => {
            assert_eq!(domain, "127.0.0.2");
        }
        other => panic!("Expected ApiError::CloudflareChallenge, got: {other:?}"),
    }

    // C. Import clearance + DesuBoundUA via Copy as cURL for 127.0.0.2 -> clears CF challenge & loads thread 777001!
    //    Also verify an earlier 403 with wrong UA does NOT clobber cf_clearance!
    let curl_cmd = format!(
        "curl '{}/_/api/chan/thread/?board=g&num=777001' -H 'User-Agent: wrong-ua' -H 'Cookie: cf_clearance=desu_cf_ok'",
        desu_server.base_url()
    );
    let _ = cookies.import_for_domain(&curl_cmd, Some("127.0.0.2"));
    let wrong_ua_err = pub_repo
        .fetch_thread_raw("g", 777001)
        .await
        .expect_err("wrong UA should hit 403 CF challenge");
    assert!(wrong_ua_err.is_cloudflare_challenge());
    // Verify 403 `Set-Cookie: cf_clearance=deleted` did NOT clobber `desu_cf_ok`!
    assert!(
        cookies
            .shared()
            .cookie_header_for_url(&desu_server.base_url(), false, false)
            .unwrap_or_default()
            .contains("cf_clearance=desu_cf_ok"),
        "403 challenge response must NEVER overwrite or delete stored cf_clearance!"
    );

    // Fix domain UA to `desu_bound_ua` -> both normal AND PrivateTab succeed!
    cookies.shared().write(|s| {
        s.set_domain_user_agent("127.0.0.2", Some(desu_bound_ua.to_string()));
    });
    let priv_repo = repo.scoped(true);
    let priv_desu_thread = priv_repo
        .fetch_thread_raw("g", 777001)
        .await
        .expect("PrivateTab sends AccessCookie cf_clearance + bound User-Agent to load thread");
    assert_eq!(
        priv_desu_thread.op().and_then(|p| p.sub.as_deref()),
        Some("Recovered From Desu")
    );
    assert!(
        !cookies.shared().is_cf_challenged("127.0.0.2"),
        "200 OK response clears CF-challenged state"
    );

    // D. Download full media from separate CDN 127.0.0.4 -> receives 127.0.0.2's bound User-Agent + Referer, ZERO cookies!
    let op_post = priv_desu_thread.op().expect("op post").clone();
    let (_, media_res) = priv_repo
        .download_thread_post_original("g".to_string(), 777001, op_post.time, op_post)
        .await;
    let media_key = media_res.expect("download full media from separate CDN");
    assert!(media_key.is_ephemeral());
    let cdn_reqs = cdn_server.recorded();
    assert!(!cdn_reqs.is_empty(), "CDN server must receive media GET");
    let last_cdn = cdn_reqs.last().expect("last CDN req");
    assert_eq!(
        last_cdn.headers.get("user-agent").map(String::as_str),
        Some(desu_bound_ua),
        "CDN request must forward originating archive's bound User-Agent"
    );
    let expected_referer = format!("{}/", desu_server.base_url());
    assert_eq!(
        last_cdn.headers.get("referer").map(String::as_str),
        Some(expected_referer.as_str()),
        "CDN request must forward Referer: <archive_base_url>/"
    );
    assert!(
        !last_cdn.headers.contains_key("cookie"),
        "CDN request must NEVER receive leaked archive or 4chan cookies! Got: {:?}",
        last_cdn.headers.get("cookie")
    );

    // E. Verify PrivateTab vs Normal tab AccountCookie policy & RAM-only Set-Cookie isolation on ChanSite (127.0.0.1)
    let disk_before_priv = std::fs::read_to_string(&cookie_file).expect("read cookies.json before priv");
    let _ = priv_repo
        .fetch_thread_raw("g", 888001)
        .await
        .expect("private live thread fetch");
    let chan_reqs_1 = chan_server.recorded();
    let priv_chan_req = chan_reqs_1
        .iter()
        .rfind(|r| r.path.contains("888001"))
        .expect("recorded priv 888001 req");
    let priv_cookie_hdr = priv_chan_req
        .headers
        .get("cookie")
        .map(String::as_str)
        .unwrap_or("");
    assert!(priv_cookie_hdr.contains("cf_clearance=chan_access_ok"));
    assert!(
        !priv_cookie_hdr.contains("4chan_pass="),
        "PrivateTab must withhold AccountCookie 4chan_pass when use_account_cookies_in_private_tabs=false! Got: {priv_cookie_hdr}"
    );
    assert!(
        !priv_chan_req
            .headers
            .get("user-agent")
            .map(String::as_str)
            .unwrap_or("")
            .contains("/0.1.0"),
        "User-Agent must never contain a custom app/0.1.0 token"
    );
    // PrivateTab rolling Set-Cookie (`__cf_bm=chan_rolling_bm_priv_or_pub`) lives in RAM overlay, NOT on disk!
    let disk_after_priv = std::fs::read_to_string(&cookie_file).expect("read cookies.json after priv");
    assert_eq!(
        disk_before_priv, disk_after_priv,
        "PrivateTab Set-Cookie must NEVER write to cookies.json on disk!"
    );
    assert!(
        cookies
            .shared()
            .cookie_header_for_url(&chan_base, true, false)
            .unwrap_or_default()
            .contains("__cf_bm=chan_rolling_bm_priv_or_pub"),
        "PrivateTab rolling Set-Cookie must be active in RAM overlay"
    );
    cookies.shared().clear_private_overlay();
    assert!(
        !cookies
            .shared()
            .cookie_header_for_url(&chan_base, true, false)
            .unwrap_or_default()
            .contains("__cf_bm=chan_rolling_bm_priv_or_pub"),
        "AllPrivateClosed clear_private_overlay purges PrivateTab Set-Cookie from RAM"
    );

    // Enable `use_account_cookies_in_private_tabs = true` -> PrivateTab now sends 4chan_pass too, still without writing to disk!
    repo.set_use_account_cookies_in_private_tabs(true);
    let _ = priv_repo
        .fetch_thread_raw("g", 888001)
        .await
        .expect("private live thread fetch with account cookies allowed");
    let chan_reqs_2 = chan_server.recorded();
    let priv_acct_req = chan_reqs_2
        .iter()
        .rfind(|r| r.path.contains("888001"))
        .expect("recorded priv+acct 888001 req");
    let priv_acct_hdr = priv_acct_req
        .headers
        .get("cookie")
        .map(String::as_str)
        .unwrap_or("");
    assert!(
        priv_acct_hdr.contains("4chan_pass=chan_account_secret")
            && priv_acct_hdr.contains("cf_clearance=chan_access_ok"),
        "PrivateTab must send AccountCookie when use_account_cookies_in_private_tabs=true! Got: {priv_acct_hdr}"
    );
    assert_eq!(
        std::fs::read_to_string(&cookie_file).expect("read cookies.json"),
        disk_before_priv,
        "PrivateTab still must never write Set-Cookie to disk even when reading AccountCookies!"
    );

    // Normal tab (`ArchivedOnly`, `store == None`, `is_private == false`) sends AccountCookies AND persists 200 Set-Cookie!
    repo.set_use_account_cookies_in_private_tabs(false);
    repo.set_archive_settings(scry_core::ArchiveSettings {
        retention_policy: scry_core::RetentionPolicy::ArchivedOnly,
        ..Default::default()
    });
    let _ = repo
        .scoped(false)
        .fetch_thread_raw("g", 888001)
        .await
        .expect("normal tab with store=None");
    let chan_reqs_3 = chan_server.recorded();
    let pub_req = chan_reqs_3
        .iter()
        .rfind(|r| r.path.contains("888001"))
        .expect("recorded normal 888001 req");
    assert!(
        pub_req
            .headers
            .get("cookie")
            .map(String::as_str)
            .unwrap_or("")
            .contains("4chan_pass=chan_account_secret"),
        "Normal tab with store=None (auto_archive=false) must still send AccountCookies!"
    );
    let disk_after_pub = std::fs::read_to_string(&cookie_file).expect("read cookies.json after pub");
    assert!(
        disk_after_pub.contains("chan_rolling_bm_priv_or_pub"),
        "Normal tab 2xx Set-Cookie must persist to cookies.json!"
    );
}

#[test]
fn test_cli_import_cookies_file_browser_curl_and_cf_gated_download() {
    use scry_plugin_chan::model::api::{
        ChanSite, ExternalArchiveKind, ExternalArchiveProvider,
    };
    use scry_plugin_chan::model::archive_store::VALID_1X1_PNG;
    use scry_plugin_chan::model::cookie_store::ChanCookieStore;
    use scry_plugin_chan::model::settings::AppSettings;
    use scry_plugin_chan::{CHAN_CLI_SUBCOMMAND_SPECS, CHAN_CLI_SUBCOMMANDS, execute_plugin_cli};

    assert!(
        CHAN_CLI_SUBCOMMANDS.contains(&"import-cookies"),
        "CHAN_CLI_SUBCOMMANDS must register import-cookies"
    );
    assert!(
        CHAN_CLI_SUBCOMMAND_SPECS
            .iter()
            .any(|s| s.name == "import-cookies"),
        "CHAN_CLI_SUBCOMMAND_SPECS must register import-cookies"
    );

    let sandbox = scry_core::TestSandbox::new("chan_cli_cookies");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let chan_ctx = profile.load_resolved_plugin_context(CHAN_PLUGIN_ID);

    // Spawn loopback ChanSite (404), CF-gated ExternalArchive (127.0.0.2), and separate CDN (127.0.0.4)
    let bound_ua = "Mozilla/5.0 (X11; Linux x86_64; rv:137.0) Gecko/20100101 CliBoundFirefox/137.0";
    let cdn_server = LoopbackMockServer::spawn("127.0.0.4", move |_req| {
        (
            200,
            vec![("Content-Type".to_string(), "image/png".to_string())],
            VALID_1X1_PNG.to_vec(),
        )
    });
    let cdn_media_url = format!("{}/g/image/1700000901001.png", cdn_server.base_url());
    let cdn_thumb_url = format!("{}/g/thumb/1700000901001s.jpg", cdn_server.base_url());
    let cdn_media_bg = cdn_media_url.clone();
    let cdn_thumb_bg = cdn_thumb_url.clone();

    let archive_server = LoopbackMockServer::spawn("127.0.0.2", move |req| {
        let ua = req.headers.get("user-agent").map(String::as_str).unwrap_or("");
        let cookie = req.headers.get("cookie").map(String::as_str).unwrap_or("");
        if cookie.contains("cf_clearance=cli_gecko_cf_ok") && ua == bound_ua {
            let body = format!(
                r#"{{"901001":{{"op":{{"num":"901001","thread_num":"901001","op":"1","timestamp":1700000901,"name":"Anonymous","title":"CLI CF Thread","comment":"Downloaded via CLI with cookies.json","media":{{"media_orig":"1700000901001.png","media_filename":"cli_pic.png","media_w":1,"media_h":1,"preview_w":1,"preview_h":1,"media_link":"{cdn_media_bg}","thumb_link":"{cdn_thumb_bg}"}}}}}}}}"#
            );
            (
                200,
                vec![("Content-Type".to_string(), "application/json".to_string())],
                body.into_bytes(),
            )
        } else {
            (
                403,
                vec![("cf-mitigated".to_string(), "challenge".to_string())],
                b"<html><title>Just a moment...</title></html>".to_vec(),
            )
        }
    });
    let chan_server = LoopbackMockServer::spawn("127.0.0.1", move |_req| {
        (404, Vec::new(), b"".to_vec())
    });

    // Save plugin settings pointing to loopback servers
    let mut settings = AppSettings::default();
    settings.bind_default_storage_dir(chan_ctx.default_data_subdir("storage"));
    settings.set_default_site_config(ChanSite {
        id: scry_plugin_chan::model::api::SiteId::parse("loopbackchan").unwrap(),
        name: "LoopbackChan".to_string(),
        dialect: scry_plugin_chan::model::api::ChanDialect::FourChan,
        api_base: chan_server.base_url(),
        image_base: chan_server.base_url(),
        static_base: chan_server.base_url(),
        sys_base: chan_server.base_url(),
    });
    settings.external_archives = vec![ExternalArchiveProvider {
        id: "desu-cli".to_string(),
        name: "DesuCLI".to_string(),
        domain: "127.0.0.2".to_string(),
        base_url: archive_server.base_url(),
        kind: ExternalArchiveKind::FoolFuuka,
        enabled: true,
        boards: vec!["g".to_string()],
        files: vec!["g".to_string()],
        min_interval_ms_override: None,
    }];
    settings.enforce_rate_limits = false;
    settings
        .save_to(&chan_ctx.config_file)
        .expect("save chan config_file");

    // 1. Before importing cookies, `download` fails due to 403 Cloudflare challenge
    let fail_res = execute_plugin_cli(&profile, "download", &["/g/901001".to_string()]);
    assert!(fail_res.is_err(), "CLI download without cf_clearance must fail");

    // 2. Import Netscape cookies.txt via `--file`
    let cookies_txt = sandbox.join("exported_cookies.txt");
    std::fs::write(
        &cookies_txt,
        "# Netscape HTTP Cookie File\n.4chan.org\tTRUE\t/\tTRUE\t4102444800\t4chan_pass\tfile_pass_tok\n",
    )
    .expect("write cookies.txt");
    execute_plugin_cli(
        &profile,
        "import-cookies",
        &[
            "--file".to_string(),
            cookies_txt.to_string_lossy().to_string(),
        ],
    )
    .expect("CLI import-cookies --file");

    let cookie_json_path = chan_ctx.plugin_data_dir.join("cookies.json");
    assert!(cookie_json_path.exists(), "cookies.json created");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&cookie_json_path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "cookies.json must have 0600 permissions");
    }

    // 3. Seed a sandbox Gecko profile SQLite DB and import via `--from-browser <dir>`
    let gecko_root = sandbox.join("mozilla_firefox");
    let profile_dir = gecko_root.join("abcd1234.default-release");
    std::fs::create_dir_all(&profile_dir).expect("create gecko profile dir");
    std::fs::write(
        gecko_root.join("profiles.ini"),
        "[Profile0]\nName=default-release\nIsRelative=1\nPath=abcd1234.default-release\nDefault=1\n",
    )
    .expect("write profiles.ini");
    {
        let conn = rusqlite::Connection::open(profile_dir.join("cookies.sqlite"))
            .expect("open cookies.sqlite");
        conn.execute_batch(
            "CREATE TABLE moz_cookies (
                id INTEGER PRIMARY KEY,
                name TEXT,
                value TEXT,
                host TEXT,
                path TEXT,
                expiry INTEGER,
                isSecure INTEGER,
                isHttpOnly INTEGER
            );",
        )
        .expect("create moz_cookies");
        conn.execute(
            "INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure, isHttpOnly)
             VALUES ('cf_clearance', 'cli_gecko_cf_ok', '127.0.0.2', '/', 4102444800, 0, 1)",
            [],
        )
        .expect("insert moz_cookie");
    }
    execute_plugin_cli(
        &profile,
        "import-cookies",
        &[
            "--from-browser".to_string(),
            gecko_root.to_string_lossy().to_string(),
        ],
    )
    .expect("CLI import-cookies --from-browser <gecko_root>");

    // 4. Import matching User-Agent via positional Copy as cURL string
    let curl_arg = format!(
        "curl '{}/_/api/chan/thread/?board=g&num=901001' -H 'User-Agent: {bound_ua}' -H 'Cookie: cf_clearance=cli_gecko_cf_ok'",
        archive_server.base_url()
    );
    execute_plugin_cli(&profile, "import-cookies", &[curl_arg])
        .expect("CLI import-cookies <raw_curl>");

    let reloaded = ChanCookieStore::load_from_path_with_registry(
        &cookie_json_path,
        &settings.site_registry,
        &settings.external_archives,
    );
    assert_eq!(
        reloaded
            .shared()
            .user_agent_for_url(&archive_server.base_url(), "fallback"),
        bound_ua
    );

    // 5. Now `download` automatically loads `cookies.json` + bound User-Agent and downloads thread + CDN media!
    execute_plugin_cli(&profile, "download", &["/g/901001".to_string()])
        .expect("CLI download succeeds using imported cf_clearance + bound User-Agent");

    let cdn_reqs = cdn_server.recorded();
    assert!(!cdn_reqs.is_empty(), "CLI download must fetch original media from CDN");
    let last_cdn = cdn_reqs.last().expect("last cdn req");
    assert_eq!(
        last_cdn.headers.get("user-agent").map(String::as_str),
        Some(bound_ua)
    );
    assert_eq!(
        last_cdn.headers.get("referer").map(String::as_str),
        Some(format!("{}/", archive_server.base_url()).as_str())
    );
    assert!(!last_cdn.headers.contains_key("cookie"));
}

#[test]
fn test_cli_raw_flag_sqlite_file_default_path_isolation_bare_tokens_and_strict_domain_filtering() {
    use scry_plugin_chan::cli::{CliArgs, CliExecutionOptions, run_cli_import_cookies};
    use scry_plugin_chan::core::{Message, SettingsMessage};
    use scry_plugin_chan::execute_plugin_cli;
    use scry_plugin_chan::model::cookie_store::ChanCookieStore;

    let sandbox = scry_core::TestSandbox::new("chan_cookie_review_regressions");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());

    // 1. Default CLI options (`cookie_file: None`) MUST resolve inside `test_process_temp_dir()`
    //    and NEVER touch `~/.local/share/scry-chan/cookies.json`!
    let parsed_raw = CliArgs::parse([
        "scry-chan",
        "import-cookies",
        "--raw",
        "curl 'https://desuarchive.org/g/' -H 'User-Agent: RawFlagUA/1.0' -H 'Cookie: cf_clearance=raw_flag_tok'",
    ])
    .expect("parse import-cookies --raw");
    let summary_default_opts =
        run_cli_import_cookies(parsed_raw, None, &CliExecutionOptions::default())
            .expect("run_cli_import_cookies with default options");
    assert_eq!(summary_default_opts.imported_count, 1);
    assert!(
        summary_default_opts
            .cookie_file
            .starts_with(scry_core::test_process_temp_dir()),
        "Default CLI cookie_file must stay inside test_process_temp_dir(), got: {}",
        summary_default_opts.cookie_file.display()
    );

    // 2. CLI `--raw=<input>` and `--file <cookies.sqlite>` into sandboxed profile
    execute_plugin_cli(
        &profile,
        "import-cookies",
        &["--raw=curl 'https://desuarchive.org/g/' -H 'Cookie: cf_clearance=eq_raw_tok'".to_string()],
    )
    .expect("CLI import-cookies --raw=...");

    let gecko_prof = sandbox.join("cli_sqlite_prof");
    scry_runtime::seed_sandbox_gecko_profile(
        &gecko_prof,
        "139.0",
        &[
            ("cf_clearance", "sqlite_file_desu_cf", ".desuarchive.org", "/", 1_999_999_999, true),
            ("gh_sess", "must_never_import", ".github.com", "/", 1_999_999_999, true),
        ],
    )
    .expect("seed sqlite profile");
    let sqlite_file = gecko_prof.join("cookies.sqlite");
    execute_plugin_cli(
        &profile,
        "import-cookies",
        &[
            "--file".to_string(),
            sqlite_file.to_string_lossy().to_string(),
        ],
    )
    .expect("CLI import-cookies --file <cookies.sqlite>");

    let chan_cookie_path = profile
        .data_dir
        .join("plugins")
        .join(CHAN_PLUGIN_ID)
        .join("cookies.json");
    let loaded_cli = ChanCookieStore::load_from_path(&chan_cookie_path);
    let cli_snap = loaded_cli.shared().snapshot();
    assert_eq!(
        cli_snap.origins["desuarchive.org"].cookies["cf_clearance"].value,
        "sqlite_file_desu_cf"
    );
    assert!(
        !cli_snap.origins.contains_key("github.com"),
        "SQLite --file import must strictly exclude undeclared github.com!"
    );

    // 3. Bare-token fallback names: `4chan.org`, `4channel.org`, and `boards.4chan.org` -> `4chan_pass` (`Account`),
    //    while `desuarchive.org` -> `cf_clearance` (`Access`), in BOTH `SettingsController` and `ChanPlugin`!
    for chan_dom in ["4chan.org", "4channel.org", "boards.4chan.org"] {
        let store = ChanCookieStore::in_memory();
        let (cnt, _) = store.import_for_domain("bare_pass_token_xyz", Some(chan_dom));
        assert_eq!(cnt, 1, "bare token for {chan_dom} should import 1 cookie");
        let snap = store.shared().snapshot();
        let c = &snap.origins["4chan.org"].cookies["4chan_pass"];
        assert_eq!(c.value, "bare_pass_token_xyz");
        assert_eq!(c.class, CookieClass::Account);
    }
    {
        let store = ChanCookieStore::in_memory();
        let (cnt, _) = store.import_for_domain("bare_desu_cf_token", Some("desuarchive.org"));
        assert_eq!(cnt, 1);
        let snap = store.shared().snapshot();
        let c = &snap.origins["desuarchive.org"].cookies["cf_clearance"];
        assert_eq!(c.value, "bare_desu_cf_token");
        assert_eq!(c.class, CookieClass::Access);
    }

    // Verify the exact same bare-token resolution through `SettingsController` (`Session & Privacy`)!
    let mut ctrl = SettingsController::load(profile.clone());
    let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = router.init_all(ctrl.profile(), ctrl.shell_settings());
    router
        .plugin_cookie_store(CHAN_PLUGIN_ID)
        .expect("chan store")
        .clear_all();

    for chan_dom in ["4chan.org", "4channel.org", "boards.4chan.org"] {
        router
            .plugin_cookie_store(CHAN_PLUGIN_ID)
            .expect("chan store")
            .clear_all();
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SelectCookieImportScope(CHAN_PLUGIN_ID.to_string()),
                false,
            ),
            &mut router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetCookieImportDomain(chan_dom.to_string()),
                false,
            ),
            &mut router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetCookieImportText(format!("ctrl_bare_{chan_dom}")),
                false,
            ),
            &mut router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromText, false),
            &mut router,
        );
        let snap = router
            .plugin_cookie_store(CHAN_PLUGIN_ID)
            .expect("chan store")
            .snapshot();
        let c = snap.origins["4chan.org"]
            .cookies
            .get("4chan_pass")
            .unwrap_or_else(|| panic!("SettingsController bare token for {chan_dom} must import as 4chan_pass"));
        assert_eq!(c.value, format!("ctrl_bare_{chan_dom}"));
        assert_eq!(c.class, CookieClass::Account);
    }
    {
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetCookieImportDomain("desuarchive.org".to_string()),
                false,
            ),
            &mut router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetCookieImportText("ctrl_bare_desu_cf".to_string()),
                false,
            ),
            &mut router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromText, false),
            &mut router,
        );
        let snap = router
            .plugin_cookie_store(CHAN_PLUGIN_ID)
            .expect("chan store")
            .snapshot();
        let c = &snap.origins["desuarchive.org"].cookies["cf_clearance"];
        assert_eq!(c.value, "ctrl_bare_desu_cf");
        assert_eq!(c.class, CookieClass::Access);
    }

    // 4. Multi-site Netscape cookies.txt & Cookie-Editor JSON strict filtering:
    //    `github.com` is NEVER persisted into `plugins/chan/cookies.json`, and single-domain
    //    `ImportDomainCookiesFromBrowser { domain }` imports ONLY that target domain!
    let multi_site_txt = concat!(
        "# Netscape HTTP Cookie File\n",
        ".github.com\tTRUE\t/\tTRUE\t1999999999\tuser_session\tgh_secret_leak\n",
        ".desuarchive.org\tTRUE\t/\tTRUE\t1999999999\tcf_clearance\tdesu_multi_cf\n",
        ".4chan.org\tTRUE\t/\tTRUE\t1999999999\t4chan_pass\tchan_multi_pass\n",
    );
    let multi_site_json = r#"[
        {"domain": ".github.com", "name": "logged_in", "value": "yes", "path": "/", "secure": true},
        {"domain": ".desuarchive.org", "name": "__cf_bm", "value": "desu_json_bm", "path": "/", "secure": true},
        {"domain": ".4chan.org", "name": "pass_id", "value": "json_pass_1", "path": "/", "secure": true}
    ]"#;
    let strict_path = sandbox.join("strict_chan_cookies.json");
    let mut strict_store = ChanCookieStore::load_from_path(&strict_path);
    let (txt_cnt, _) = strict_store.import_headers_or_cookies(multi_site_txt);
    assert_eq!(txt_cnt, 2, "must import desuarchive.org + 4chan.org and drop github.com");
    let (json_cnt, _) = strict_store.import_for_domain(multi_site_json, Some("desuarchive.org"));
    assert_eq!(
        json_cnt, 1,
        "targeting Some(\"desuarchive.org\") must import ONLY desuarchive.org and skip both github.com and 4chan.org"
    );
    strict_store.save().expect("save strict_chan_cookies.json");
    let strict_disk = std::fs::read_to_string(&strict_path).expect("read strict_chan_cookies.json");
    assert!(!strict_disk.contains("github.com") && !strict_disk.contains("gh_secret_leak"));
    assert!(!strict_disk.contains("json_pass_1"));
    assert!(strict_disk.contains("desu_multi_cf") && strict_disk.contains("desu_json_bm"));

    // Verify `SettingsMessage::ImportDomainCookiesFromBrowser { domain: "desuarchive.org" }` imports ONLY `desuarchive.org`!
    let multi_gecko = sandbox.join("multi_domain_gecko");
    scry_runtime::seed_sandbox_gecko_profile(
        &multi_gecko,
        "139.0",
        &[
            ("4chan_pass", "browser_chan_pass", ".4chan.org", "/", 1_999_999_999, true),
            ("cf_clearance", "browser_desu_only_cf", ".desuarchive.org", "/", 1_999_999_999, true),
            ("gh_tok", "browser_gh_leak", ".github.com", "/", 1_999_999_999, true),
        ],
    )
    .expect("seed multi_gecko");
    {
        let chan = router.plugin_mut::<ChanCore>(CHAN_PLUGIN_ID).expect("chan mut");
        chan.cookie_store.clear();
        chan.set_sandbox_browser_dirs(vec![multi_gecko]);
    }
    let wid = scry_runtime::RuntimeWindowId::unique();
    let mut tree = scry_core::TabTree::new();
    let blank_tid = tree.add_tab(None, "Blank".to_string(), scry_core::ShellTabKind::Blank);
    let (ws, _) = scry_runtime::ShellWorkspace::from_single_tree(
        wid,
        tree,
        scry_core::WindowGeometry::default(),
    );
    let mut media = scry_runtime::MediaStore::new();
    let upd_ctx = scry_runtime::PluginUpdateContext {
        active_tab: Some(blank_tid),
        is_private: false,
        current_window: Some(wid),
        window_size: scry_core::Size2D::new(1280.0, 800.0),
        modifiers: scry_core::KeyModifiers::EMPTY,
        ..Default::default()
    };
    let _ = router.send_plugin_message::<ChanCore>(
        &ws,
        upd_ctx,
        &mut media,
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::ImportDomainCookiesFromBrowser {
            domain: "desuarchive.org".to_string(),
        }),
    );
    let targeted_snap = router
        .plugin_cookie_store(CHAN_PLUGIN_ID)
        .expect("chan store")
        .snapshot();
    assert!(
        targeted_snap.origins.contains_key("desuarchive.org"),
        "desuarchive.org must be imported"
    );
    assert!(
        !targeted_snap.origins.contains_key("4chan.org"),
        "Single-domain ImportDomainCookiesFromBrowser(desuarchive.org) must NOT import 4chan.org!"
    );
    assert!(
        !targeted_snap.origins.contains_key("github.com"),
        "github.com must NEVER be imported!"
    );
}

#[test]
fn test_private_tab_inline_banner_imports_stay_in_ephemeral_overlay_and_purge_on_all_private_closed() {
    use scry_core::{KeyModifiers, ShellSettings, ShellTabKind, TabTree, WindowGeometry};
    use scry_plugin_chan::core::{Message, PostStreamMessage};
    use scry_plugin_chan::model::api::ChanTaskError;
    use scry_plugin_chan::model::tab::ChanRoute;
    use scry_runtime::{
        MediaStore, PluginRoute, PluginRouteMeta, PluginUpdateContext, RuntimeWindowId,
        ShellWorkspace,
    };

    let sandbox = scry_core::TestSandbox::new("chan_private_banner_overlay");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let shell_settings = ShellSettings::default();

    let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = router.init_all(&profile, &shell_settings);

    let gecko_dir = sandbox.join("priv_gecko");
    scry_runtime::seed_sandbox_gecko_profile(
        &gecko_dir,
        "140.0",
        &[(
            "__cf_bm",
            "priv_browser_bm",
            ".archive.4plebs.org",
            "/",
            1_999_999_999,
            true,
        )],
    )
    .expect("seed priv_gecko");
    router
        .plugin_mut::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .set_sandbox_browser_dirs(vec![gecko_dir]);

    let route = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 777001,
        title: String::new(),
        site: "4chan".to_string(),
    };
    let encoded = PluginRoute::from_typed(
        CHAN_PLUGIN_ID,
        PluginRouteMeta {
            canonical_uri: Some("https://desuarchive.org/g/thread/777001/".to_string()),
            default_title: "/g/ - #777001".to_string(),
            icon: "💬".to_string(),
            display_type: "Thread".to_string(),
        },
        &route,
    )
    .expect("encode route");

    // Create a normal window + a PrivateWindow holding `priv_tid`
    let pub_wid = RuntimeWindowId::unique();
    let mut pub_tree = TabTree::new();
    let _pub_tid = pub_tree.add_tab(None, "Normal".to_string(), ShellTabKind::Blank);
    let (mut ws, _) = ShellWorkspace::from_single_tree(pub_wid, pub_tree, WindowGeometry::default());

    let priv_wid = RuntimeWindowId::unique();
    let _ = ws.open_window(
        priv_wid,
        TabTree::new_private_window(),
        WindowGeometry::default(),
        true,
    );
    let add_fx = ws.modify_tab(
        priv_wid,
        scry_core::TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - #777001".to_string(),
            kind: ShellTabKind::View(encoded),
            force_private: true,
            select: true,
        },
    );
    let priv_tid = ws
        .window(priv_wid)
        .and_then(|w| w.active_tab_id())
        .expect("added private tab in PrivateWindow");
    let mut media = MediaStore::new();
    let _ = router.reconcile(
        &ws,
        &add_fx,
        KeyModifiers::default(),
        &mut media,
        &shell_settings,
        false,
    );

    let upd_ctx = PluginUpdateContext {
        active_tab: Some(priv_tid),
        is_private: true,
        current_window: Some(priv_wid),
        window_size: scry_core::Size2D::new(1280.0, 800.0),
        modifiers: KeyModifiers::EMPTY,
        ..Default::default()
    };

    // Deliver CloudflareChallenge error to `priv_tid`
    let repo_snapshot = router
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = router.send_plugin_message::<ChanCore>(
        &ws,
        upd_ctx,
        &mut media,
        CHAN_PLUGIN_ID,
        Message::prepared_thread(
            &repo_snapshot,
            true,
            priv_tid,
            "g",
            777001,
            false,
            Err(ChanTaskError::CloudflareChallenge {
                domain: "desuarchive.org".to_string(),
                url: "https://desuarchive.org/g/thread/777001/".to_string(),
                message: "Challenge".to_string(),
            }),
        ),
    );

    // 1. Trigger `CfClipboardRead` (Paste from Clipboard) AND `CfImportFromBrowser` on `PrivateTab`!
    let priv_ua = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) PrivateBannerUA/140.0";
    let _ = router.send_plugin_message::<ChanCore>(
        &ws,
        upd_ctx,
        &mut media,
        CHAN_PLUGIN_ID,
        Message::CfClipboardRead {
            tab_id: priv_tid,
            cross_child_key: None,
            domain: "desuarchive.org".to_string(),
            text: Some(format!(
                "curl 'https://desuarchive.org/g/thread/777001/' -H 'User-Agent: {priv_ua}' -H 'Cookie: cf_clearance=priv_banner_cf'"
            )),
        },
    );
    let _ = router.send_plugin_message::<ChanCore>(
        &ws,
        upd_ctx,
        &mut media,
        CHAN_PLUGIN_ID,
        Message::PostStream(PostStreamMessage::CfImportFromBrowser {
            cross_child_key: None,
        }),
    );

    // Verify PrivateTab sees `cf_clearance`, `__cf_bm`, AND bound `User-Agent`!
    let chan = router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
    let priv_client = chan.repo.scoped(true);
    let pub_client = chan.repo.scoped(false);
    assert_eq!(
        priv_client
            .effective_cookie_header_for_url("https://desuarchive.org/g/thread/777001/")
            .as_deref(),
        Some("cf_clearance=priv_banner_cf")
    );
    assert_eq!(
        priv_client.effective_user_agent_for_url("https://desuarchive.org/g/thread/777001/"),
        priv_ua
    );
    assert_eq!(
        priv_client
            .effective_cookie_header_for_url("https://archive.4plebs.org/g/thread/777001/")
            .as_deref(),
        Some("__cf_bm=priv_browser_bm")
    );

    // 2. Normal tabs' `origins` are 100% untouched AND normal-tab `save()` NEVER writes PrivateTab cookies/UA to disk!
    assert_eq!(
        pub_client.effective_cookie_header_for_url("https://desuarchive.org/g/thread/777001/"),
        None,
        "Normal tab must NOT see PrivateTab-imported cf_clearance!"
    );
    assert_eq!(
        pub_client.effective_user_agent_for_url("https://desuarchive.org/g/thread/777001/"),
        DEFAULT_SHELL_USER_AGENT,
        "Normal tab must NOT see PrivateTab-imported User-Agent!"
    );
    assert!(
        chan.cookie_store.shared().snapshot().origins.is_empty(),
        "Persisted CookieStore.origins must remain completely empty after PrivateTab imports!"
    );

    // Trigger a normal-tab save and verify `cookies.json` on disk has ZERO PrivateTab cookies or User-Agent!
    chan.cookie_store.save().expect("normal save()");
    let cookie_json_path = profile
        .data_dir
        .join("plugins")
        .join(CHAN_PLUGIN_ID)
        .join("cookies.json");
    let disk_json = std::fs::read_to_string(&cookie_json_path).expect("read cookies.json");
    assert!(
        !disk_json.contains("priv_banner_cf")
            && !disk_json.contains("PrivateBannerUA")
            && !disk_json.contains("priv_browser_bm"),
        "Normal save() must NEVER flush PrivateTab overlay cookies or User-Agent to cookies.json! Got: {disk_json}"
    );

    // 3. Closing the PrivateWindow (`AllPrivateClosed`) purges `private_overlay` and `private_user_agents` completely!
    let close_fx = ws.close_window(priv_wid);
    assert!(close_fx.all_private_closed);
    let _ = router.reconcile(
        &ws,
        &close_fx,
        KeyModifiers::default(),
        &mut media,
        &shell_settings,
        false,
    );

    let chan_after = router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
    let priv_client_after = chan_after.repo.scoped(true);
    assert_eq!(
        priv_client_after.effective_cookie_header_for_url("https://desuarchive.org/g/thread/777001/"),
        None,
        "AllPrivateClosed must purge PrivateTab cf_clearance!"
    );
    assert_eq!(
        priv_client_after.effective_user_agent_for_url("https://desuarchive.org/g/thread/777001/"),
        DEFAULT_SHELL_USER_AGENT,
        "AllPrivateClosed must purge PrivateTab bound User-Agent!"
    );
    assert_eq!(
        priv_client_after
            .effective_cookie_header_for_url("https://archive.4plebs.org/g/thread/777001/"),
        None,
        "AllPrivateClosed must purge PrivateTab browser-imported cookies!"
    );
}

#[tokio::test]
async fn test_global_ua_two_tier_precedence_login_pass_reset_all_and_request_cookies_json() {
    let sandbox = scry_core::TestSandbox::new("chan_two_tier_ua_pass_and_request_cookies");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());

    let auth_server = LoopbackMockServer::spawn("127.0.0.1", |_req| {
        (
            200,
            vec![(
                "Set-Cookie".to_string(),
                "pass_id=loopback_pass_tok; Path=/".to_string(),
            )],
            br#"{"status":"SUCCESS","message":"Your device is now authorized."}"#.to_vec(),
        )
    });

    let mut settings = SettingsController::load(profile.clone());
    let mut router = RuntimeRouter::new();
    router.register_plugin(ChanCore::new_plugin());
    let _ = router.init_all(settings.profile(), settings.shell_settings());

    // 1. Import DevTools `"Request Cookies"` JSON for `4chan.org` via Session & Privacy domain targeting
    let request_cookies_json = r#"{
    "Request Cookies": {
        "__cf_bm": "bm_tok",
        "_cfuvid": "uvid_tok",
        "_tcs": "tcs_tok",
        "4chan_pass": "verified_pass_tok",
        "cf_clearance": "cf_tok",
        "csrf": "csrf_tok"
    }
}"#;
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetCookieImportDomain("4chan.org".to_string()),
            false,
        ),
        &mut router,
    );
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetCookieImportText(request_cookies_json.to_string()),
            false,
        ),
        &mut router,
    );
    let _ = settings.handle(
        SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromText, false),
        &mut router,
    );

    // 2. Set custom Global Default User-Agent -> applies to BOTH 4chan.org and ExternalArchive
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetDefaultUserAgent("GlobalFirefox/140.0".to_string()),
            false,
        ),
        &mut router,
    );
    {
        let chan = router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        assert_eq!(
            chan.cookie_store
                .chan_cookie_value("4chan_pass")
                .as_deref(),
            Some("verified_pass_tok")
        );
        assert_eq!(
            chan.cookie_store
                .chan_cookie_value("cf_clearance")
                .as_deref(),
            Some("cf_tok")
        );
        let pub_repo = chan.repo.scoped(false);
        assert_eq!(
            pub_repo.effective_user_agent_for_url("https://boards.4chan.org/g/"),
            "GlobalFirefox/140.0"
        );
        assert_eq!(
            pub_repo.effective_user_agent_for_url("https://desuarchive.org/g/"),
            "GlobalFirefox/140.0"
        );
    }

    // 3. Configure loopback ChanSite, bind a per-domain User-Agent override on `127.0.0.1`,
    //    and verify `authenticate_pass` (`LoginPass`) sends the bound domain UA + cookies while
    //    `desuarchive.org` stays on the global UA!
    {
        let chan_mut = router
            .plugin_mut::<ChanCore>(CHAN_PLUGIN_ID)
            .expect("chan_mut");
        let def_site = chan_mut.settings.default_site_config_mut();
        def_site.api_base = auth_server.base_url();
        def_site.sys_base = auth_server.base_url();
        def_site.image_base = auth_server.base_url();
        def_site.static_base = auth_server.base_url();
        chan_mut.settings.enforce_rate_limits = false;
        chan_mut.rebuild_repo_transport();
        chan_mut
            .cookie_store
            .import_for_domain("Cookie: cf_clearance=loopback_cf", Some("127.0.0.1"));
    }
    settings.set_cookie_domain_user_agent(
        CHAN_PLUGIN_ID,
        "127.0.0.1",
        "BoundPassUA/9.9",
        &mut router,
    );
    {
        let chan = router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        let scoped = chan.repo.scoped(false);
        let pass_res = scoped
            .authenticate_pass("TOK123", "4567")
            .await
            .expect("loopback authenticate_pass");
        assert!(
            pass_res
                .set_cookies
                .iter()
                .any(|c| c.contains("pass_id=loopback_pass_tok"))
        );
        let reqs = auth_server.recorded();
        assert_eq!(reqs.len(), 1);
        assert_eq!(
            reqs[0].headers.get("user-agent").map(String::as_str),
            Some("BoundPassUA/9.9"),
            "authenticate_pass must honor per-domain bound User-Agent from CookieStore"
        );
        assert_eq!(
            reqs[0].headers.get("cookie").map(String::as_str),
            Some("cf_clearance=loopback_cf"),
            "authenticate_pass must send RFC 6265 domain-matched Cookie header"
        );
        assert_eq!(
            scoped.effective_user_agent_for_url("https://desuarchive.org/g/"),
            "GlobalFirefox/140.0",
            "Per-domain override on 127.0.0.1 must not affect ExternalArchive domains"
        );
    }

    // 4. `reset_all` resets global fallback User-Agent back to `DEFAULT_SHELL_USER_AGENT` immediately
    let _ = settings.reset_all(&mut router);
    {
        let chan = router.plugin::<ChanCore>(CHAN_PLUGIN_ID).expect("chan");
        assert_eq!(
            chan.repo
                .scoped(false)
                .effective_user_agent_for_url("https://desuarchive.org/g/"),
            DEFAULT_SHELL_USER_AGENT
        );
    }
}

#[cfg(any(feature = "iced", feature = "egui"))]
mod cf_clearance_ui_recovery {
#[cfg(feature = "iced")]
use super::common;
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
    out = click_rendered_label(&mut shell, &ctx, screen, &out, "Open in Browser");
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
    out = click_rendered_label(&mut shell, &ctx, screen, &out, "Paste from Clipboard");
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
    out = click_rendered_label(&mut shell, &ctx, screen, &out, "Paste from Clipboard");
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
        "Import from Browser",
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
        Some("vello-cpu"),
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

}
