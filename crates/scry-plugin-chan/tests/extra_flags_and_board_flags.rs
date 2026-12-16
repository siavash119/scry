use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use scry_core::TestSandbox;
use scry_plugin_chan::model::api::board::Board;
use scry_plugin_chan::model::api::post::Post;
use scry_plugin_chan::model::api::posting::{PostSubmissionRequest, build_multipart_post_form};
use scry_plugin_chan::model::db::ArchiveDatabase;
use scry_plugin_chan::model::draft::PostDraft;
use scry_plugin_chan::model::extra_flags::{
    DEFAULT_EXTRA_FLAGS_API_BASE, DEFAULT_EXTRA_FLAGS_ASSETS_BASE, ExtraFlagsBackoff,
    build_flag_list_url, build_flag_png_url, format_submit_regions,
    is_extra_flags_supported_board, parse_flag_list_txt, parse_get_flags_api2_response,
    validate_extra_flags_base_url,
};
use scry_plugin_chan::model::filter::{
    FilterField, evaluate_post_filter_rules, parse_filter_line,
};
use scry_plugin_chan::model::repository::ScopedChanRepo;
use scry_plugin_chan::model::settings::AppSettings;

/// Minimal single-shot loopback HTTP responder recording the raw HTTP request.
fn spawn_loopback_http(
    status_line: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
) -> (String, Arc<Mutex<String>>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let captured = Arc::new(Mutex::new(String::new()));
    let cap_clone = Arc::clone(&captured);
    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            if let Ok(mut g) = cap_clone.lock() {
                *g = req;
            }
            let header = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{}", addr.port()), captured, handle)
}

#[test]
fn extra_flags_db_round_trip_and_sanitization() {
    let sb = TestSandbox::new("extra_flags_db_round_trip");
    let db = ArchiveDatabase::open(&sb.root().join("archive.db")).expect("open db");

    db.upsert_extra_flags(
        "4chan",
        "pol",
        &[
            (1001, "California||Los Angeles".to_string()),
            (1002, "Bavaria".to_string()),
            (1003, "../evil||bad".to_string()),
        ],
    )
    .expect("upsert");

    let loaded = db.get_extra_flags_for_posts("4chan", "pol", &[1001, 1002, 1003, 9999]);
    assert_eq!(
        loaded.get(&1001),
        Some(&vec!["California".to_string(), "Los Angeles".to_string()])
    );
    assert_eq!(loaded.get(&1002), Some(&vec!["Bavaria".to_string()]));
    assert!(!loaded.contains_key(&1003));
    assert!(!loaded.contains_key(&9999));

    // Upsert overwrites cleanly
    db.upsert_extra_flags("4chan", "pol", &[(1002, "Berlin".to_string())])
        .expect("upsert overwrite");
    let reloaded = db.get_extra_flags_for_posts("4chan", "pol", &[1002]);
    assert_eq!(reloaded.get(&1002), Some(&vec!["Berlin".to_string()]));
}

#[test]
fn filter_field_flag_matches_extra_flag_regions() {
    let post = Post {
        no: 42,
        country: Some("US".to_string()),
        country_name: Some("United States".to_string()),
        extra_flag_regions: vec!["California".to_string(), "Los Angeles".to_string()],
        ..Default::default()
    };

    let rule = parse_filter_line("/california/i;highlight", FilterField::Flag).expect("rule");
    let outcome = evaluate_post_filter_rules(&post, "pol", &[rule]);
    assert!(
        outcome.is_some(),
        "Flag filter should match ExtraFlag region"
    );

    let non_matching = parse_filter_line("/texas/i;highlight", FilterField::Flag).expect("rule2");
    let outcome2 = evaluate_post_filter_rules(&post, "pol", &[non_matching]);
    assert!(outcome2.is_none());
}

#[test]
fn extra_flags_supported_boards_and_https_enforcement() {
    for b in ["int", "sp", "pol", "bant", "/POL/"] {
        assert!(is_extra_flags_supported_board("4chan", b));
    }
    assert!(!is_extra_flags_supported_board("4chan", "g"));
    assert!(!is_extra_flags_supported_board("8chan", "pol"));

    assert!(validate_extra_flags_base_url(DEFAULT_EXTRA_FLAGS_API_BASE, false).is_ok());
    assert!(validate_extra_flags_base_url(DEFAULT_EXTRA_FLAGS_ASSETS_BASE, false).is_ok());
    assert!(validate_extra_flags_base_url("http://api.flagtism.com", false).is_err());
    assert!(validate_extra_flags_base_url("http://127.0.0.1:8080", true).is_ok());
    assert!(validate_extra_flags_base_url("http://127.0.0.1:8080", false).is_err());

    assert_eq!(
        format_submit_regions(&[
            "United States".into(),
            "California".into(),
            "Los Angeles".into()
        ]),
        Some("California||Los Angeles".to_string())
    );
    assert_eq!(format_submit_regions(&["United States".into()]), None);

    let png_url = build_flag_png_url(
        DEFAULT_EXTRA_FLAGS_ASSETS_BASE,
        "United States",
        &["California".into(), "Los Angeles".into()],
        1,
    )
    .expect("png url");
    assert!(png_url.ends_with("/United%20States/California/Los%20Angeles.png"));

    let list_url = build_flag_list_url(
        DEFAULT_EXTRA_FLAGS_ASSETS_BASE,
        &["United States".into(), "California".into()],
    )
    .expect("list url");
    assert!(list_url.ends_with("/United%20States/California/flag_list.txt"));

    let parsed_list = parse_flag_list_txt("California\n../escape\nTexas\nCalifornia\n");
    assert_eq!(parsed_list, vec!["California", "Texas"]);

    let rows = parse_get_flags_api2_response(
        r#"[{"post_nr":"123","region":"California||Los Angeles"},{"post_nr":456,"region":"Bavaria"}]"#,
    )
    .expect("parse api2");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].post_no, 123);
    assert_eq!(rows[0].region_chain, vec!["California", "Los Angeles"]);
    assert_eq!(rows[1].post_no, 456);
    assert_eq!(rows[1].region_chain, vec!["Bavaria"]);

    let mut bo = ExtraFlagsBackoff::default();
    let now = std::time::Instant::now();
    assert!(bo.can_request(now));
    bo.record_failure(now);
    assert!(!bo.can_request(now));
    bo.record_success();
    assert!(bo.can_request(now));
}

#[tokio::test]
async fn extra_flags_loopback_batch_submit_png_and_list() {
    // 1. Batch fetch (cookie-less, form-urlencoded)
    let (base, captured, handle) = spawn_loopback_http(
        "200 OK",
        "application/json",
        br#"[{"post_nr":"555","region":"California||San Diego"}]"#.to_vec(),
    );
    let rows = ScopedChanRepo::fetch_extra_flags_batch(&base, "pol", &[555, 556], true)
        .await
        .expect("batch fetch");
    let _ = handle.join();
    assert_eq!(
        rows,
        vec![(555, vec!["California".to_string(), "San Diego".to_string()])]
    );
    let raw_req = captured.lock().expect("lock").clone();
    assert!(raw_req.starts_with("POST /int/get_flags_api2.php "));
    assert!(
        !raw_req.to_ascii_lowercase().contains("\ncookie:"),
        "ExtraFlags requests must be cookie-less"
    );
    assert!(
        raw_req.to_ascii_lowercase().contains("\nuser-agent:"),
        "ExtraFlags batch requests must include a User-Agent header (api.flagtism.com drops UA-less connections): {raw_req}"
    );

    // 2. Submit (cookie-less, regions[1..])
    let (base2, cap2, h2) = spawn_loopback_http("200 OK", "text/plain", b"OK".to_vec());
    ScopedChanRepo::submit_extra_flag(
        &base2,
        "int",
        777,
        &["United States".into(), "Texas".into(), "Austin".into()],
        true,
    )
    .await
    .expect("submit");
    let _ = h2.join();
    let raw2 = cap2.lock().expect("lock").clone();
    assert!(raw2.starts_with("POST /int/post_flag_api2.php "));
    assert!(!raw2.to_ascii_lowercase().contains("\ncookie:"));
    assert!(
        raw2.to_ascii_lowercase().contains("\nuser-agent:"),
        "ExtraFlags submit requests must include a User-Agent header: {raw2}"
    );
    assert!(raw2.contains("post_nr=777"));
    assert!(raw2.contains("board=int"));

    // 3. PNG fetch (valid PNG cached on disk, 404 returns Ok(None))
    let png_bytes = vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
    ];
    let sb = TestSandbox::new("extra_flags_loopback_cache");
    let cache_dir = sb.root().join("extra_flags_cache");
    let (base3, _cap3, h3) = spawn_loopback_http("200 OK", "image/png", png_bytes.clone());
    let saved = ScopedChanRepo::fetch_extra_flag_png(
        &base3,
        &cache_dir,
        "United States",
        &["Texas".into()],
        0,
        true,
    )
    .await
    .expect("png fetch")
    .expect("Some path");
    let _ = h3.join();
    assert!(saved.is_file());
    assert_eq!(std::fs::read(&saved).expect("read png"), png_bytes);

    let (base4, _cap4, h4) = spawn_loopback_http("404 Not Found", "text/plain", b"nope".to_vec());
    let missing = ScopedChanRepo::fetch_extra_flag_png(
        &base4,
        &cache_dir,
        "United States",
        &["Nonexistent".into()],
        0,
        true,
    )
    .await
    .expect("404 should be Ok(None)");
    let _ = h4.join();
    assert!(missing.is_none());

    // 4. flag_list.txt fetch & 404 leaf
    let (base5, _cap5, h5) = spawn_loopback_http(
        "200 OK",
        "text/plain",
        b"United States\nGermany\n".to_vec(),
    );
    let countries = ScopedChanRepo::fetch_extra_flag_list(&base5, &cache_dir, &[], true)
        .await
        .expect("list fetch");
    let _ = h5.join();
    assert_eq!(countries, vec!["United States", "Germany"]);

    let (base6, _cap6, h6) = spawn_loopback_http("404 Not Found", "text/plain", Vec::new());
    let leaf = ScopedChanRepo::fetch_extra_flag_list(
        &base6,
        &cache_dir,
        &["United States".into(), "Texas".into()],
        true,
    )
    .await
    .expect("404 leaf");
    let _ = h6.join();
    assert!(leaf.is_empty());
}

#[test]
fn native_board_flags_sorting_multipart_and_extra_flag_interaction() {
    let board: Board = serde_json::from_str(
        r#"{
            "board": "pol",
            "title": "Politically Incorrect",
            "country_flags": 1,
            "board_flags": {
                "TR": "Tree Hugger",
                "AC": "Anarcho-Capitalist",
                "GN": "Gadsden"
            }
        }"#,
    )
    .expect("board json");

    let opts = PostDraft::sorted_board_flag_options(&board);
    assert_eq!(opts[0], (String::new(), "Geographic Location".to_string()));
    assert_eq!(opts[1], ("AC".to_string(), "Anarcho-Capitalist".to_string()));
    assert_eq!(opts[2], ("GN".to_string(), "Gadsden".to_string()));
    assert_eq!(opts[3], ("TR".to_string(), "Tree Hugger".to_string()));

    // ExtraFlag interaction: geo flag ("0" or "") allows ExtraFlag; troll flag ("AC") suppresses it.
    let mut draft = PostDraft::default();
    assert!(draft.is_geo_flag_selected());
    assert!(draft.should_send_extra_flag());

    draft.selected_board_flag = "AC".to_string();
    assert!(!draft.is_geo_flag_selected());
    assert!(!draft.should_send_extra_flag());

    draft.selected_board_flag = "0".to_string();
    assert!(draft.is_geo_flag_selected());
    assert!(draft.should_send_extra_flag());

    draft.suppress_extra_flag = true;
    assert!(!draft.should_send_extra_flag());

    // Multipart body emits `flag=AC` when non-empty and omits when empty
    let req_with_flag = PostSubmissionRequest {
        board: "pol".to_string(),
        resto: 12345,
        name: String::new(),
        options: String::new(),
        subject: String::new(),
        comment: "hello".to_string(),
        password: "pass".to_string(),
        spoiler: false,
        sage: false,
        randomize_filename: false,
        flag: "AC".to_string(),
        file_path: None,
        clipboard_image_png: None,
        attachments: Vec::new(),
        captcha_challenge: String::new(),
        captcha_response: String::new(),
        captcha_pre_solved: false,
    };
    let capture_form_body = |req: &PostSubmissionRequest| -> String {
        let form = build_multipart_post_form(req).expect("multipart");
        let rt = tokio::runtime::Runtime::new().expect("rt");
        rt.block_on(async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("addr");
            let srv = tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut raw = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut expected_total: Option<usize> = None;
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&chunk[..n]);
                    if expected_total.is_none()
                        && let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        let hdrs = String::from_utf8_lossy(&raw[..hdr_end]);
                        let cl: usize = hdrs
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.trim()
                                    .eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        expected_total = Some(hdr_end + 4 + cl);
                    }
                    if let Some(total) = expected_total
                        && raw.len() >= total
                    {
                        break;
                    }
                }
                let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
                String::from_utf8_lossy(&raw).into_owned()
            });
            let _ = reqwest::Client::new()
                .post(format!("http://{addr}/post"))
                .multipart(form)
                .send()
                .await
                .expect("send");
            srv.await.expect("join")
        })
    };

    let body_str = capture_form_body(&req_with_flag);
    assert!(body_str.contains("name=\"flag\"\r\n\r\nAC\r\n"), "got: {body_str}");

    let req_geo = PostSubmissionRequest {
        flag: String::new(),
        ..req_with_flag
    };
    let body_geo = capture_form_body(&req_geo);
    assert!(!body_geo.contains("name=\"flag\""), "got: {body_geo}");
}

#[test]
fn app_settings_extra_flags_and_board_flags_defaults_and_round_trip() {
    let mut s = AppSettings::default();
    assert!(!s.extra_flags_enabled);
    assert!(!s.extra_flags_submit_enabled);
    assert!(s.extra_flags_region.is_empty());
    assert_eq!(s.extra_flags_api_base, DEFAULT_EXTRA_FLAGS_API_BASE);
    assert_eq!(s.extra_flags_assets_base, DEFAULT_EXTRA_FLAGS_ASSETS_BASE);
    assert!(s.board_selected_flags.is_empty());

    s.extra_flags_enabled = true;
    s.extra_flags_region = vec!["United States".into(), "California".into()];
    s.board_selected_flags
        .insert("pol".to_string(), "AC".to_string());

    let json = serde_json::to_string(&s).expect("serialize");
    let back: AppSettings = serde_json::from_str(&json).expect("deserialize");
    assert!(back.extra_flags_enabled);
    assert_eq!(back.extra_flags_region, s.extra_flags_region);
    assert_eq!(
        back.board_selected_flags.get("pol").map(String::as_str),
        Some("AC")
    );
}

#[test]
fn extra_flags_settings_shows_all_saved_region_levels_before_loading_countries() {
    use scry_plugin_chan::model::settings::{
        ChanSettingsState, chan_settings_section_spec_with_global_archive,
    };
    use scry_runtime::SettingsControlSpec;

    let settings = AppSettings {
        extra_flags_enabled: true,
        extra_flags_region: vec![
            "United States".to_string(),
            "California".to_string(),
            "Los Angeles County".to_string(),
        ],
        ..Default::default()
    };
    let state = ChanSettingsState::new(&settings);
    assert!(
        state.extra_flags_level_options.is_empty(),
        "fresh ChanSettingsState starts with no fetched country lists"
    );

    let spec = chan_settings_section_spec_with_global_archive(
        "external_archives",
        &state,
        &settings,
        std::path::Path::new("/tmp/storage"),
        std::path::Path::new("/tmp/rolling"),
        scry_core::ArchiveSettings::default(),
    );

    let dropdowns: Vec<(String, Option<String>, Vec<String>)> = spec
        .cards
        .iter()
        .flat_map(|c| c.controls.iter())
        .filter_map(|ctrl| match ctrl {
            SettingsControlSpec::Dropdown {
                id,
                selected,
                options,
                ..
            } if id.starts_with("chan_extra_flags_level_") => {
                Some((id.clone(), selected.clone(), options.clone()))
            }
            _ => None,
        })
        .collect();

    assert_eq!(
        dropdowns,
        vec![
            (
                "chan_extra_flags_level_0".to_string(),
                Some("United States".to_string()),
                vec!["United States".to_string()],
            ),
            (
                "chan_extra_flags_level_1".to_string(),
                Some("California".to_string()),
                vec!["California".to_string()],
            ),
            (
                "chan_extra_flags_level_2".to_string(),
                Some("Los Angeles County".to_string()),
                vec!["Los Angeles County".to_string()],
            ),
        ]
    );
}

#[test]
fn test_show_flag_names_setting_roundtrip_and_toggle() {
    use scry_core::TestSandbox;
    use scry_plugin_chan::model::cookie_store::ChanCookieStore;
    use scry_plugin_chan::model::settings::{
        AppSettings, ChanSettingsState, SettingsMessage,
    };

    let sb = TestSandbox::new("chan_show_flag_names_settings");
    let mut settings = AppSettings::default();
    assert!(!settings.show_flag_names);

    let mut state = ChanSettingsState::new(&settings);
    let mut cookies = ChanCookieStore::default();
    let _ = state.apply_message(
        &mut settings,
        &mut cookies,
        sb.path(),
        SettingsMessage::ToggleShowFlagNames,
    );
    assert!(settings.show_flag_names);

    let json = serde_json::to_string(&settings).expect("serialize settings");
    let loaded: AppSettings = serde_json::from_str(&json).expect("deserialize settings");
    assert!(loaded.show_flag_names);
}

#[cfg(feature = "egui")]
#[test]
fn test_egui_show_flag_names_renders_country_and_extra_flag_regions_inline() {
    use scry_core::TestSandbox;
    use scry_egui::AppPalette;
    use scry_plugin_chan::egui_view::media::render_post_flag_badge;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::settings::AppSettings;
    use scry_plugin_chan::ChanCore;
    use scry_runtime::MediaStore;

    let sb = TestSandbox::new("chan_show_flag_names_egui");
    let settings = AppSettings {
        storage_directory: sb.join("archive"),
        ..Default::default()
    };
    let core = ChanCore::with_settings(settings);
    let repo = &core.repo;
    let media = MediaStore::new();
    let palette = AppPalette::default();
    let post = Post {
        no: 12345,
        country: Some("US".to_string()),
        country_name: Some("United States".to_string()),
        extra_flag_regions: vec!["California".to_string(), "Los Angeles".to_string()],
        ..Default::default()
    };

    let collect_texts = |show_flag_names: bool| -> Vec<String> {
        let ctx = egui::Context::default();
        let mut texts = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    render_post_flag_badge(
                        ui,
                        None,
                        repo,
                        false,
                        &media,
                        &post,
                        1.0,
                        show_flag_names,
                        &palette,
                    );
                });
            });
        });
        fn walk(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk(s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in &out.shapes {
            walk(&cs.shape, &mut texts);
        }
        out.textures_delta.clear();
        texts
    };

    let hidden = collect_texts(false);
    assert!(
        !hidden.iter().any(|t| t.contains("United States") || t.contains("California")),
        "Flag names must stay hidden when show_flag_names is false: {hidden:?}"
    );

    let shown = collect_texts(true);
    assert!(
        shown.iter().any(|t| t.contains("United States"))
            && shown.iter().any(|t| t.contains("California"))
            && shown.iter().any(|t| t.contains("Los Angeles")),
        "Flag country and Extra Flag region names must render inline when show_flag_names is true: {shown:?}"
    );
}
