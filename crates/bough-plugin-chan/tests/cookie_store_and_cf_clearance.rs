use bough_core::{CookieClass, DEFAULT_SHELL_USER_AGENT};
use bough_plugin_chan::{CHAN_PLUGIN_ID, ChanCore};
use bough_runtime::{
    RuntimeRouter, SettingsController, SettingsEvent, ShellProfile, ShellSettingsMessage,
};

#[test]
fn test_chan_plugin_migrates_legacy_flat_cookies_exposes_domain_specs_and_syncs_shell_privacy() {
    let sandbox = bough_core::TestSandbox::new("chan_cookie_slice1");
    let profile = ShellProfile::sandboxed("bough", "bough", false, sandbox.path());

    // 1. Seed a legacy flat `plugins/chan/cookies.json` before `init_all`
    let chan_data_dir = profile.data_dir.join("plugins").join(CHAN_PLUGIN_ID);
    std::fs::create_dir_all(&chan_data_dir).expect("create chan plugin data dir");
    let cookie_file = chan_data_dir.join("cookies.json");
    let legacy_json = r#"{
        "cookies": {
            "4chan_pass": "legacy_verified_email_tok",
            "pass_id": "legacy_pass_id_99",
            "pass_enabled": "1",
            "cf_clearance": "legacy_cf_tok"
        },
        "captcha_ticket": "legacy_tkt_42"
    }"#;
    std::fs::write(&cookie_file, legacy_json).expect("seed legacy cookies.json");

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

    // 4. Verify clean default User-Agent (no `rschan/0.1.0`) and live ShellSettings sync
    assert_eq!(chan.client.default_user_agent(), DEFAULT_SHELL_USER_AGENT);
    assert!(!chan.client.default_user_agent().contains("rschan"));
    assert!(!chan.client.use_account_cookies_in_private_tabs());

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
    assert!(chan_after.client.use_account_cookies_in_private_tabs());
    assert_eq!(chan_after.client.default_user_agent(), custom_ua);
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
    use bough_plugin_chan::model::api::{
        ApiError, ChanClient, ChanSite, ExternalArchiveKind, ExternalArchiveProvider,
        RateLimitConfig,
    };
    use bough_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_PNG};
    use bough_plugin_chan::model::cookie_store::CookieStore;

    let sandbox = bough_core::TestSandbox::new("chan_client_cf_loopback");
    let cookie_file = sandbox.join("cookies.json");
    let storage_dir = sandbox.join("storage");
    let archive_store = ArchiveStore::new(&storage_dir);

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
        name: "LoopbackChan".to_string(),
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

    let mut cookies = CookieStore::load_from_path_with_site(&cookie_file, &site, &archives);
    cookies.set("4chan_pass", "chan_account_secret");
    cookies.set("cf_clearance", "chan_access_ok");
    cookies.save().expect("save initial cookies");

    let mut client = ChanClient::new_with_rate_limits(
        site.clone(),
        RateLimitConfig {
            enforce_rate_limits: false,
            ..RateLimitConfig::default()
        },
    );
    client.set_is_sandboxed(true);
    client.set_cookie_store(cookies.shared().clone());
    client.set_external_archives(archives.clone());

    // A. Multi-archive fallback: Archive #1 (127.0.0.2) returns 403 CF challenge -> marks 127.0.0.2 challenged
    //    AND continues to Archive #2 (127.0.0.3), returning 200 OK for thread 777002!
    let fallback_thread = client
        .fetch_thread("g", 777002, Some(&archive_store))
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
    let blocked_err = client
        .fetch_thread("g", 777001, Some(&archive_store))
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
    let wrong_ua_err = client
        .fetch_thread("g", 777001, Some(&archive_store))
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
    let priv_client = client.for_tab(true);
    let priv_desu_thread = priv_client
        .fetch_thread("g", 777001, None)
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
    let media_key = priv_client
        .download_thread_post_original_with_fallback(
            "g",
            777001,
            op_post.time,
            &op_post,
            true,
            None,
        )
        .await
        .expect("download full media from separate CDN");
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
    let _ = priv_client
        .fetch_thread("g", 888001, None)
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
            .contains("rschan"),
        "User-Agent must never contain rschan/0.1.0"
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
    client.set_use_account_cookies_in_private_tabs(true);
    let _ = priv_client
        .fetch_thread("g", 888001, None)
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

    // Normal tab (`auto_archive == false`, `store == None`, `is_private == false`) sends AccountCookies AND persists 200 Set-Cookie!
    client.set_use_account_cookies_in_private_tabs(false);
    let _ = client
        .fetch_thread("g", 888001, None)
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
    use bough_plugin_chan::model::api::{
        ChanSite, ExternalArchiveKind, ExternalArchiveProvider,
    };
    use bough_plugin_chan::model::archive_store::VALID_1X1_PNG;
    use bough_plugin_chan::model::cookie_store::CookieStore;
    use bough_plugin_chan::model::settings::AppSettings;
    use bough_plugin_chan::{CHAN_CLI_SUBCOMMAND_SPECS, CHAN_CLI_SUBCOMMANDS, execute_plugin_cli};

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

    let sandbox = bough_core::TestSandbox::new("chan_cli_cookies");
    let profile = ShellProfile::sandboxed("bough", "bough", false, sandbox.path());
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
    settings.bind_default_dirs(
        chan_ctx.default_data_subdir("storage"),
        chan_ctx.default_data_subdir("screenshots"),
    );
    settings.site = ChanSite {
        name: "LoopbackChan".to_string(),
        api_base: chan_server.base_url(),
        image_base: chan_server.base_url(),
        static_base: chan_server.base_url(),
        sys_base: chan_server.base_url(),
    };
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

    let reloaded = CookieStore::load_from_path_with_site(
        &cookie_json_path,
        &settings.site,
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


