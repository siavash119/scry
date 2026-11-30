use scry_plugin_x::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XEntityUrl, XPlugin, XRoute,
    X_PLUGIN_ID, unwrap_tco_urls,
};
use scry_runtime::{PluginCore, RuntimeRouter};

#[test]
fn x_plugin_claims_mirrors_normalizes_canonical_routes_and_unwraps_tco_links() {
    let mut router = RuntimeRouter::new();
    router.register_plugin(XPlugin::new());
    assert!(router.plugin::<XPlugin>(X_PLUGIN_ID).is_some());

    let mut plugin = XPlugin::new();

    // 1. ConversationThread across x.com, twitter.com, mobile.*, fxtwitter, vxtwitter, fixupx, and /i/web/status
    let thread_cases = [
        (
            "https://x.com/rustlang/status/1860000000000000001",
            XRoute::ConversationThread {
                status_id: 1_860_000_000_000_000_001,
                author_hint: Some("rustlang".to_string()),
            },
            "https://x.com/rustlang/status/1860000000000000001",
        ),
        (
            "https://www.twitter.com/RustLang/status/1860000000000000001?s=20&t=xyz",
            XRoute::ConversationThread {
                status_id: 1_860_000_000_000_000_001,
                author_hint: Some("RustLang".to_string()),
            },
            "https://x.com/RustLang/status/1860000000000000001",
        ),
        (
            "https://mobile.twitter.com/rustlang/statuses/1860000000000000001/photo/1",
            XRoute::ConversationThread {
                status_id: 1_860_000_000_000_000_001,
                author_hint: Some("rustlang".to_string()),
            },
            "https://x.com/rustlang/status/1860000000000000001",
        ),
        (
            "https://mobile.x.com/i/status/1860000000000000002",
            XRoute::ConversationThread {
                status_id: 1_860_000_000_000_000_002,
                author_hint: None,
            },
            "https://x.com/i/status/1860000000000000002",
        ),
        (
            "https://fxtwitter.com/alice_dev/status/1860000000000000003",
            XRoute::ConversationThread {
                status_id: 1_860_000_000_000_000_003,
                author_hint: Some("alice_dev".to_string()),
            },
            "https://x.com/alice_dev/status/1860000000000000003",
        ),
        (
            "https://vxtwitter.com/bob/status/1860000000000000004",
            XRoute::ConversationThread {
                status_id: 1_860_000_000_000_000_004,
                author_hint: Some("bob".to_string()),
            },
            "https://x.com/bob/status/1860000000000000004",
        ),
        (
            "https://fixupx.com/carol/status/1860000000000000005",
            XRoute::ConversationThread {
                status_id: 1_860_000_000_000_000_005,
                author_hint: Some("carol".to_string()),
            },
            "https://x.com/carol/status/1860000000000000005",
        ),
    ];

    for (raw_url, expected_route, expected_canonical) in thread_cases {
        let (nav, _) = plugin
            .parse_url(raw_url, None, false)
            .unwrap_or_else(|| panic!("expected XPlugin to claim {raw_url}"));
        let route = nav.route().clone();
        assert_eq!(route, expected_route, "mismatch for {raw_url}");
        assert_eq!(
            plugin.route_meta(&route).canonical_uri.as_deref(),
            Some(expected_canonical)
        );
    }

    // 2. HomeTimeline, UserProfile, Search, Bookmarks, List, Trends, and internal x:// schemes
    let other_cases = [
        (
            "https://x.com/home",
            XRoute::HomeTimeline {
                mode: HomeTimelineMode::Following,
            },
            "https://x.com/home",
        ),
        (
            "https://twitter.com/",
            XRoute::HomeTimeline {
                mode: HomeTimelineMode::Following,
            },
            "https://x.com/home",
        ),
        (
            "https://x.com/rustlang/with_replies",
            XRoute::UserProfile {
                handle: "rustlang".to_string(),
                tab: UserProfileTab::Replies,
            },
            "https://x.com/rustlang/with_replies",
        ),
        (
            "https://vxtwitter.com/rustlang/media",
            XRoute::UserProfile {
                handle: "rustlang".to_string(),
                tab: UserProfileTab::Media,
            },
            "https://x.com/rustlang/media",
        ),
        (
            "https://x.com/search?q=rust+lang&f=live",
            XRoute::Search {
                query: "rust lang".to_string(),
                tab: SearchTab::Latest,
            },
            "https://x.com/search?q=rust%20lang&f=live",
        ),
        (
            "x://bookmarks",
            XRoute::Bookmarks,
            "https://x.com/i/bookmarks",
        ),
        (
            "https://x.com/i/lists/987654321",
            XRoute::List {
                list_id: 987_654_321,
            },
            "https://x.com/i/lists/987654321",
        ),
        (
            "x://trends",
            XRoute::Trends {
                woeid: 1,
                explore_tab: None,
            },
            "https://x.com/explore/tabs/trending",
        ),
        (
            "https://x.com/explore/tabs/news",
            XRoute::Trends {
                woeid: 1,
                explore_tab: Some(ExploreCategory::News),
            },
            "https://x.com/explore/tabs/news",
        ),
    ];

    for (raw_url, expected_route, expected_canonical) in other_cases {
        let (nav, _) = plugin
            .parse_url(raw_url, None, false)
            .unwrap_or_else(|| panic!("expected XPlugin to claim {raw_url}"));
        let route = nav.route().clone();
        assert_eq!(route, expected_route, "mismatch for {raw_url}");
        assert_eq!(
            plugin.route_meta(&route).canonical_uri.as_deref(),
            Some(expected_canonical)
        );
    }

    // Non-X URLs must NOT be claimed
    assert!(plugin.parse_url("https://boards.4chan.org/g/", None, false).is_none());
    assert!(plugin.parse_url("https://example.com/status/123", None, false).is_none());
    assert!(plugin.parse_url("notes://welcome", None, false).is_none());

    // 3. t.co unwrapping with multi-byte UTF-8 CJK/emoji text and HTML entities
    let raw_body = "🚀 新リリース Check https://t.co/abc123XYZ &amp; thread https://t.co/def456UVW!";
    let entities = vec![
        XEntityUrl {
            short_url: "https://t.co/abc123XYZ".to_string(),
            expanded_url: "https://boards.4chan.org/g/thread/110203754".to_string(),
            display_url: "boards.4chan.org/g/thread/11020...".to_string(),
        },
        XEntityUrl {
            short_url: "https://t.co/def456UVW".to_string(),
            expanded_url: "https://x.com/rustlang/status/1860000000000000001".to_string(),
            display_url: "x.com/rustlang/statu...".to_string(),
        },
    ];
    let unwrapped = unwrap_tco_urls(raw_body, &entities);
    assert_eq!(
        unwrapped,
        "🚀 新リリース Check https://boards.4chan.org/g/thread/110203754 & thread https://x.com/rustlang/status/1860000000000000001!"
    );
}

#[test]
fn x_cookie_store_enforces_allowlist_subdomain_sharing_ct0_rotation_private_withholding_and_cli_import() {
    use scry_core::TestSandbox;
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::XCookieStore;
    use scry_runtime::{ShellProfile, resolve_and_dispatch_cli};

    let sandbox = TestSandbox::new("x_cookie_hygiene_and_cli");

    // Seed a sandboxed Firefox/Gecko SQLite profile with:
    // - `.twitter.com` kdt & twid (alias migration)
    // - host-only `x.com` ct0 AND `.x.com` ct0 (duplicate ct0 hazard!)
    // - `.x.com` auth_token & lang
    // - `.x.com` cf_clearance & __cf_bm (stale Cloudflare cookies that trigger error 226 if forwarded!)
    // - unrelated `.example.com` secret cookie
    let ff_profile = sandbox.join("ff_root/test1234.default-release");
    std::fs::create_dir_all(&ff_profile).expect("mkdir ff_profile");
    std::fs::write(
        ff_profile.join("compatibility.ini"),
        "[Compatibility]\nLastVersion=136.0.2_20250318120000/20250318120000\nLastOSABI=Linux_x86_64-gcc3\n",
    )
    .expect("write compatibility.ini");

    let db_path = ff_profile.join("cookies.sqlite");
    let conn = rusqlite::Connection::open(&db_path).expect("open sqlite");
    conn.execute_batch(
        "CREATE TABLE moz_cookies (
             id INTEGER PRIMARY KEY,
             name TEXT,
             value TEXT,
             host TEXT,
             path TEXT,
             expiry INTEGER,
             isSecure INTEGER
         );
         INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure) VALUES
             ('auth_token', 'deadbeef0123456789abcdef0123456789abcdef', 'x.com', '/', 2100000000, 1),
             ('ct0', 'initial_csrf_token_12345', 'x.com', '/', 2100000000, 1),
             ('kdt', 'known_device_tok_99', '.twitter.com', '/', 2100000000, 1),
             ('twid', 'u%3D42424242', '.x.com', '/', 2100000000, 1),
             ('lang', 'en', 'x.com', '/', 2100000000, 0),
             ('cf_clearance', 'stale_cf_clearance_triggers_226', '.x.com', '/', 2100000000, 1),
             ('__cf_bm', 'stale_cf_bm_bot_cookie', '.x.com', '/', 2100000000, 1),
             ('guest_id', 'v1%3A999999', '.x.com', '/', 2100000000, 1),
             ('other_site', 'do_not_import', '.example.com', '/', 2100000000, 1);",
    )
    .expect("seed moz_cookies");
    drop(conn);

    // 1. Run `scry x import-cookies --from-browser <ff_root>` through RuntimeRouter CLI seam
    let mut router = RuntimeRouter::new();
    router.register_plugin(XPlugin::new());
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    let args = vec![
        "x".to_string(),
        "import-cookies".to_string(),
        "--from-browser".to_string(),
        sandbox.join("ff_root").to_string_lossy().to_string(),
    ];
    let cli_res = resolve_and_dispatch_cli(&router, profile.clone(), &args);
    assert!(cli_res.is_ok(), "CLI import-cookies failed: {cli_res:?}");

    let cookie_file = profile
        .plugin_context("x")
        .plugin_data_dir
        .join("cookies.json");
    assert!(cookie_file.is_file(), "cookies.json must exist in plugin_data_dir");

    // 2. Load XCookieStore from persisted cookies.json and inspect outgoing headers
    let store = XCookieStore::load_from_path(&cookie_file);
    let endpoints = XEndpoints::default();

    // Verify GraphQL request headers: strictly allowlisted {auth_token, ct0, kdt, twid, lang}, zero cf_clearance/__cf_bm/guest_id!
    let gql_headers = store
        .session_headers_for_url(
            "https://x.com/i/api/graphql/abc/TweetDetail",
            &endpoints,
            false,
        )
        .expect("authenticated session headers on x.com");
    assert_eq!(
        gql_headers.csrf_token.as_deref(),
        Some("initial_csrf_token_12345")
    );
    assert!(gql_headers.cookie_header.contains("auth_token=deadbeef0123456789abcdef0123456789abcdef"));
    assert!(gql_headers.cookie_header.contains("ct0=initial_csrf_token_12345"));
    assert!(gql_headers.cookie_header.contains("kdt=known_device_tok_99"));
    assert!(gql_headers.cookie_header.contains("twid=u%3D42424242"));
    assert!(gql_headers.cookie_header.contains("lang=en"));
    assert!(!gql_headers.cookie_header.contains("cf_clearance"));
    assert!(!gql_headers.cookie_header.contains("__cf_bm"));
    assert!(!gql_headers.cookie_header.contains("guest_id"));
    assert_eq!(
        gql_headers.cookie_header.matches("ct0=").count(),
        1,
        "ct0 must never be duplicated"
    );
    assert_eq!(store.logged_in_twid(false).as_deref(), Some("42424242"));
    assert!(
        gql_headers.user_agent.contains("Firefox/136.0"),
        "expected imported Firefox UA, got {}",
        gql_headers.user_agent
    );

    // 3. Subdomain sharing (`host_only = false` normalization): `upload.x.com` & `api.x.com` receive the exact session cookies,
    //    even though `auth_token` and `ct0` were originally host-only `x.com` in moz_cookies!
    let upload_headers = store
        .session_headers_for_url(
            "https://upload.x.com/i/media/upload.json?command=INIT",
            &endpoints,
            false,
        )
        .expect("upload.x.com must receive normalized .x.com session cookies");
    assert!(upload_headers.cookie_header.contains("auth_token=deadbeef0123456789abcdef0123456789abcdef"));
    assert_eq!(
        upload_headers.csrf_token.as_deref(),
        Some("initial_csrf_token_12345")
    );

    // Defense-in-depth: twimg.com CDN URLs must NEVER receive session cookies!
    assert!(
        store
            .session_headers_for_url("https://pbs.twimg.com/media/123?format=jpg&name=small", &endpoints, false)
            .is_none()
    );

    // 4. Set-Cookie `ct0` rotation (`Domain=.x.com` vs existing `x.com`) deduplicates `ct0` and updates `x-csrf-token` immediately
    store.ingest_response_set_cookies(
        "https://x.com/i/api/graphql/abc/TweetDetail",
        &[
            "ct0=rotated_csrf_token_99999; Domain=.x.com; Path=/; Secure".to_string(),
            "cf_clearance=new_cf_do_not_forward; Domain=.x.com; Path=/; Secure".to_string(),
        ],
        true,
        false,
        true,
    );
    let rotated = store
        .session_headers_for_url(
            "https://x.com/i/api/graphql/abc/TweetDetail",
            &endpoints,
            false,
        )
        .expect("rotated session headers");
    assert_eq!(
        rotated.csrf_token.as_deref(),
        Some("rotated_csrf_token_99999")
    );
    assert!(rotated.cookie_header.contains("ct0=rotated_csrf_token_99999"));
    assert!(!rotated.cookie_header.contains("initial_csrf_token_12345"));
    assert!(!rotated.cookie_header.contains("cf_clearance"));
    assert_eq!(rotated.cookie_header.matches("ct0=").count(), 1);

    // 5. PrivateTab (`is_private = true`) withholds AccountCookies by default!
    assert!(
        store
            .session_headers_for_url(
                "https://x.com/i/api/graphql/abc/TweetDetail",
                &endpoints,
                true,
            )
            .is_none(),
        "PrivateTab must withhold AccountCookies by default"
    );
}

#[test]
fn x_cli_help_and_subcommand_usage_use_scry_and_scry_x_naming() {
    use scry_core::TestSandbox;
    use scry_plugin_x::XPlugin;
    use scry_plugin_x::cli::{parse_import_cookies_args, parse_post_cli_args};
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::client::trends::execute_trends_cli_command;
    use scry_runtime::{RuntimeCliOutcome, RuntimeRouter, ShellProfile, resolve_and_dispatch_cli};

    let sandbox = TestSandbox::new("x_cli_scry_usage_naming");
    let multi_profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.join("multi"));
    let standalone_profile =
        ShellProfile::sandboxed("scry-x", "scry-x", true, sandbox.join("standalone"));

    let mut router = RuntimeRouter::new();
    router.register_plugin(XPlugin::new());

    // Shell-level `--help` in multi-plugin `scry` vs standalone `scry-x`
    let multi_help = match resolve_and_dispatch_cli(&router, multi_profile.clone(), &["--help".into()])
    {
        Ok(RuntimeCliOutcome::Help(txt)) => txt,
        other => panic!("expected multi-plugin Help outcome, got {other:?}"),
    };
    assert!(multi_help.contains("scry x import-cookies"));
    assert!(multi_help.contains("scry x download"));
    assert!(multi_help.contains("scry x post"));
    assert!(multi_help.contains("scry x trends"));

    let standalone_help =
        match resolve_and_dispatch_cli(&router, standalone_profile.clone(), &["--help".into()]) {
            Ok(RuntimeCliOutcome::Help(txt)) => txt,
            other => panic!("expected standalone Help outcome, got {other:?}"),
        };
    assert!(standalone_help.contains("scry-x import-cookies"));
    assert!(standalone_help.contains("scry-x download"));
    assert!(standalone_help.contains("scry-x post"));
    assert!(standalone_help.contains("scry-x trends"));

    // Subcommand `--help` usage strings use `scry x` / `scry-x` naming cleanly
    let import_help = parse_import_cookies_args(&["--help".to_string()])
        .expect_err("import-cookies --help returns usage string");
    assert!(
        import_help.starts_with("Usage: scry x import-cookies")
            && import_help.contains("scry-x import-cookies"),
        "unexpected import-cookies usage: {import_help}"
    );

    let post_help =
        parse_post_cli_args(&["--help".to_string()]).expect_err("post --help returns usage string");
    assert!(
        post_help.starts_with("Usage: scry x post") && post_help.contains("scry-x post"),
        "unexpected post usage: {post_help}"
    );

    let endpoints = XEndpoints::default();
    let multi_trends_help = execute_trends_cli_command(
        &multi_profile.plugin_context("x"),
        &endpoints,
        1,
        &["--help".to_string()],
    )
    .expect_err("trends --help returns usage string");
    assert_eq!(multi_trends_help, "Usage: scry x trends [<LOCATION_OR_WOEID>]");

    let standalone_trends_help = execute_trends_cli_command(
        &standalone_profile.plugin_context("x"),
        &endpoints,
        1,
        &["--help".to_string()],
    )
    .expect_err("standalone trends --help returns usage string");
    assert_eq!(
        standalone_trends_help,
        "Usage: scry-x trends [<LOCATION_OR_WOEID>]"
    );
}

#[test]
fn global_session_and_privacy_import_enforces_x_cookie_domain_spec_allowlist_and_consolidation() {
    use scry_core::{CookieStore, TestSandbox};
    use scry_plugin_x::model::cookie_store::x_cookie_domain_specs;
    use scry_plugin_x::{X_PLUGIN_ID, XPlugin};
    use scry_runtime::{
        ALL_PLUGINS_COOKIE_SCOPE, RuntimeRouter, SettingsController, SettingsEvent, ShellProfile,
        ShellSettingsMessage, SettingsStatus, seed_sandbox_gecko_profile,
    };

    // 0. Declarative `x_cookie_domain_specs()` must declare allowed_cookie_names & consolidate_to_primary_domain,
    //    and `CookieStore` itself (without XPlugin wrapper) must enforce both invariants!
    let x_specs = x_cookie_domain_specs();
    assert_eq!(x_specs.len(), 1);
    assert!(x_specs[0].consolidate_to_primary_domain);
    assert!(x_specs[0].allowed_cookie_names.is_some());

    let mut raw_store = CookieStore::new();
    let (raw_cnt, _) = raw_store.import_from_str(
        "curl 'https://twitter.com/home' -H 'Cookie: auth_token=tok1; ct0=csrf1; cf_clearance=bad_cf; guest_id=bad_guest'",
        Some("x.com"),
        "auth_token",
        &x_specs,
        true,
    );
    assert_eq!(raw_cnt, 2, "CookieStore must count and keep only allowlisted cookies");
    assert!(!raw_store.origins.contains_key("twitter.com"));
    let raw_x_jar = raw_store.origins.get("x.com").expect("x.com consolidated jar");
    assert_eq!(raw_x_jar.cookies.len(), 2);
    assert!(!raw_x_jar.cookies["auth_token"].host_only);
    assert_eq!(raw_x_jar.cookies["auth_token"].domain, "x.com");
    assert!(!raw_x_jar.cookies.contains_key("cf_clearance"));

    let sandbox = TestSandbox::new("global_settings_x_cookie_hygiene");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let mut settings = SettingsController::load(profile);
    let mut router = RuntimeRouter::new();
    router.register_plugin(XPlugin::new());
    let _ = router.init_all(settings.profile(), settings.shell_settings());

    // 1. Seed a browser profile containing allowlisted (.twitter.com + host-only x.com) AND
    //    disallowed (.x.com cf_clearance, __cf_bm, guest_id) cookies, then import globally via
    //    SettingsController (`ALL_PLUGINS_COOKIE_SCOPE`).
    let gecko_dir = sandbox.join("ff_global/abcd.default-release");
    seed_sandbox_gecko_profile(
        &gecko_dir,
        "137.0",
        &[
            ("auth_token", "glob_auth_tok", "x.com", "/home", 2_100_000_000, true),
            ("ct0", "glob_csrf_tok", "x.com", "/", 2_100_000_000, true),
            ("kdt", "glob_kdt_tok", ".twitter.com", "/", 2_100_000_000, true),
            ("twid", "u%3D777", ".twitter.com", "/", 2_100_000_000, true),
            ("lang", "en", "x.com", "/", 2_100_000_000, false),
            ("cf_clearance", "leak_226_cf", ".x.com", "/", 2_100_000_000, true),
            ("__cf_bm", "leak_226_bm", ".x.com", "/", 2_100_000_000, true),
            ("guest_id", "v1%3Aleak_guest", ".x.com", "/", 2_100_000_000, true),
        ],
    )
    .expect("seed gecko profile");

    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectCookieImportScope(ALL_PLUGINS_COOKIE_SCOPE.to_string()),
            false,
        ),
        &mut router,
    );
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::ImportCookiesFromBrowserDirs(vec![gecko_dir]),
            false,
        ),
        &mut router,
    );

    let shared = router
        .plugin_cookie_store(X_PLUGIN_ID)
        .expect("x cookie store");
    let snap = shared.snapshot();
    assert!(
        !snap.origins.contains_key("twitter.com"),
        "twitter.com alias must consolidate into canonical x.com jar"
    );
    let x_jar = snap.origins.get("x.com").expect("x.com jar must exist");
    assert!(
        !x_jar.cookies.contains_key("cf_clearance")
            && !x_jar.cookies.contains_key("__cf_bm")
            && !x_jar.cookies.contains_key("guest_id"),
        "CookieStore itself must strip cf_clearance/__cf_bm/guest_id on global Session & Privacy import, got: {:?}",
        x_jar.cookies.keys().collect::<Vec<_>>()
    );
    for expected in ["auth_token", "ct0", "kdt", "twid", "lang"] {
        let c = x_jar
            .cookies
            .get(expected)
            .unwrap_or_else(|| panic!("missing allowlisted cookie {expected}"));
        assert_eq!(c.domain, "x.com");
        assert!(
            !c.host_only,
            "{expected} must consolidate with host_only=false so subdomains (upload.x.com) receive it"
        );
        assert_eq!(c.path, "/");
    }

    // Persisted `plugins/x/cookies.json` written by SettingsController BEFORE notify_plugin_cookies_updated
    // MUST also never contain `cf_clearance` or `guest_id`!
    let persisted_json = std::fs::read_to_string(
        settings
            .profile()
            .plugin_context(X_PLUGIN_ID)
            .plugin_data_dir
            .join("cookies.json"),
    )
    .expect("persisted cookies.json");
    assert!(!persisted_json.contains("cf_clearance"));
    assert!(!persisted_json.contains("guest_id"));

    // 2. Importing ONLY disallowed cookies (`cf_clearance` + `guest_id`) for `x.com` via SettingsController
    //    must import 0 cookies (returning Error status, not falsely succeeding)!
    shared.clear_all();
    let cf_only = "curl 'https://x.com/home' -H 'Cookie: cf_clearance=bad_cf; guest_id=bad_guest'";
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetCookieImportText(cf_only.to_string()),
            false,
        ),
        &mut router,
    );
    let _ = settings.handle(
        SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromText, false),
        &mut router,
    );
    assert!(
        matches!(settings.status(), Some(SettingsStatus::Error(_))),
        "Disallowed-only cookie paste on x.com must report 0 matching cookies, got: {:?}",
        settings.status()
    );
    assert!(shared.snapshot().origins.is_empty());
}

#[test]
fn cookie_import_source_auto_newest_timestamp_profile_picker_custom_dir_and_browser_launch() {
    use scry_core::{BrowserKind, CookieImportSource, ShellSettings, TestSandbox};
    use scry_plugin_x::{X_PLUGIN_ID, XPlugin};
    use scry_runtime::{
        ALL_PLUGINS_COOKIE_SCOPE, RuntimeRouter, SettingsController, SettingsEvent, ShellProfile,
        ShellSettingsMessage, seed_sandbox_chromium_profile_with_timestamps,
        seed_sandbox_gecko_profile_with_timestamps,
    };

    let sandbox = TestSandbox::new("cookie_import_source_and_launch");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);

    // Stage Firefox root with TWO profiles (`default-release` and `work`) + Brave root (`Default`)
    let ff_root = sandbox.join(".mozilla/firefox");
    let ff_def = ff_root.join("1111aaaa.default-release");
    let ff_work = ff_root.join("2222bbbb.work");
    std::fs::create_dir_all(&ff_root).expect("mkdir ff_root");
    std::fs::write(
        ff_root.join("profiles.ini"),
        "[Profile0]\nName=default-release\nIsRelative=1\nPath=1111aaaa.default-release\nDefault=1\n\n[Profile1]\nName=work\nIsRelative=1\nPath=2222bbbb.work\n",
    )
    .expect("write profiles.ini");

    // Firefox `default-release`: OLDER creation_us (1_700_000_000s), LONGER expiry (2_200_000_000)
    seed_sandbox_gecko_profile_with_timestamps(
        &ff_def,
        "136.0",
        &[(
            "auth_token",
            "old_ff_token",
            ".x.com",
            "/",
            2_200_000_000,
            true,
            1_700_000_000_000_000,
            1_700_000_000_000_000,
        )],
    )
    .expect("seed ff default-release");

    // Firefox `work`: MIDDLE creation_us (1_720_000_000s)
    seed_sandbox_gecko_profile_with_timestamps(
        &ff_work,
        "136.0",
        &[(
            "auth_token",
            "work_ff_token",
            ".x.com",
            "/",
            2_150_000_000,
            true,
            1_720_000_000_000_000,
            1_720_000_000_000_000,
        )],
    )
    .expect("seed ff work");

    // Brave `Default`: NEWEST creation_us (1_750_000_000s), SHORTER expiry (2_050_000_000)
    // Put Firefox FIRST in sandbox_browser_dirs so fixed discovery order or expiry-only logic would fail!
    let brave_root = sandbox.join("BraveSoftware/Brave-Browser");
    seed_sandbox_chromium_profile_with_timestamps(
        &brave_root,
        "134.0.0.0",
        &[(
            ".x.com",
            "auth_token",
            "newest_brave_token",
            "/",
            2_050_000_000,
            true,
            1_750_000_000_000_000,
            1_750_000_000_000_000,
        )],
    )
    .expect("seed brave default");

    // Also stage a standalone custom directory
    let custom_dir = sandbox.join("isolated_custom_profile");
    seed_sandbox_gecko_profile_with_timestamps(
        &custom_dir,
        "138.0",
        &[(
            "auth_token",
            "custom_dir_token",
            ".x.com",
            "/",
            2_100_000_000,
            true,
            1_690_000_000_000_000,
            1_690_000_000_000_000,
        )],
    )
    .expect("seed custom_dir");

    let mut settings = SettingsController::load(profile.clone());
    settings.set_sandbox_browser_dirs(vec![ff_root.clone(), brave_root.clone()]);

    let mut router = RuntimeRouter::new();
    router.register_plugin(XPlugin::new());
    let _ = router.init_all(settings.profile(), settings.shell_settings());
    let shared = router.plugin_cookie_store(X_PLUGIN_ID).expect("x store");

    // 1. Detected source options include Auto, Firefox (+ profiles), and Brave, and omit uninstalled Zen/Vivaldi
    let opts = settings.available_cookie_import_sources();
    assert!(opts.iter().any(|o| o.source == CookieImportSource::Auto));
    assert!(opts.iter().any(|o| o.source == CookieImportSource::Browser(BrowserKind::Firefox)));
    assert!(opts.iter().any(|o| {
        o.source
            == CookieImportSource::BrowserProfile {
                kind: BrowserKind::Firefox,
                profile: "default-release".to_string(),
            }
    }));
    assert!(opts.iter().any(|o| {
        o.source
            == CookieImportSource::BrowserProfile {
                kind: BrowserKind::Firefox,
                profile: "work".to_string(),
            }
    }));
    assert!(opts.iter().any(|o| o.source == CookieImportSource::Browser(BrowserKind::Brave)));
    assert!(!opts.iter().any(|o| o.source.browser_kind() == Some(BrowserKind::Zen)));

    // 2. Default `Auto` resolves conflict by NEWEST cookie timestamp -> `newest_brave_token` + Chrome UA!
    assert_eq!(settings.cookie_import_source(), &CookieImportSource::Auto);
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectCookieImportScope(ALL_PLUGINS_COOKIE_SCOPE.to_string()),
            false,
        ),
        &mut router,
    );
    let _ = settings.handle(
        SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromLocalBrowser, false),
        &mut router,
    );
    let snap_auto = shared.snapshot();
    assert_eq!(
        snap_auto.origins["x.com"].cookies["auth_token"].value,
        "newest_brave_token",
        "Auto must pick newest cookie creation/update timestamp over discovery order or expiry"
    );
    assert!(
        snap_auto.origins["x.com"]
            .user_agent
            .as_deref()
            .unwrap_or("")
            .contains("Chrome/134"),
        "Auto must pair winning newest cookie with its browser's User-Agent"
    );

    // 3. Select `firefox:default-release` -> persists in `shell.json` & imports `old_ff_token` + Firefox UA
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::parse_spec(
                "firefox:default-release",
            )),
            false,
        ),
        &mut router,
    );
    let reloaded_shell =
        ShellSettings::load_from(&settings.profile().shell_settings_path()).expect("shell.json");
    assert_eq!(
        reloaded_shell.cookie_import_source,
        CookieImportSource::BrowserProfile {
            kind: BrowserKind::Firefox,
            profile: "default-release".to_string(),
        }
    );

    let _ = settings.handle(
        SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromLocalBrowser, false),
        &mut router,
    );
    let snap_ff_def = shared.snapshot();
    assert_eq!(
        snap_ff_def.origins["x.com"].cookies["auth_token"].value,
        "old_ff_token"
    );
    assert!(
        snap_ff_def.origins["x.com"]
            .user_agent
            .as_deref()
            .unwrap_or("")
            .contains("Firefox/136")
    );

    // 4. Select `firefox:work` -> imports `work_ff_token`
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::parse_spec(
                "firefox:work",
            )),
            false,
        ),
        &mut router,
    );
    let _ = settings.handle(
        SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromLocalBrowser, false),
        &mut router,
    );
    assert_eq!(
        shared.snapshot().origins["x.com"].cookies["auth_token"].value,
        "work_ff_token"
    );

    // 5. Configure `CustomDir` via Session & Privacy PathRow -> imports `custom_dir_token`
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::CustomBrowserProfileDirChanged(
                custom_dir.to_string_lossy().into_owned(),
            ),
            false,
        ),
        &mut router,
    );
    let _ = settings.handle(
        SettingsEvent::ui(ShellSettingsMessage::SaveCustomBrowserProfileDir, false),
        &mut router,
    );
    assert_eq!(
        settings.cookie_import_source(),
        &CookieImportSource::CustomDir(custom_dir.clone())
    );
    let _ = settings.handle(
        SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromLocalBrowser, false),
        &mut router,
    );
    assert_eq!(
        shared.snapshot().origins["x.com"].cookies["auth_token"].value,
        "custom_dir_token"
    );

    // 6. Browser launch resolution on `$PATH` (hermetic sandbox bin dir, zero real OS processes spawned):
    let fake_bin = sandbox.join("fake_bin");
    std::fs::create_dir_all(&fake_bin).expect("mkdir fake_bin");
    let brave_exec = fake_bin.join("brave-browser");
    std::fs::write(&brave_exec, "#!/bin/sh\nexit 0\n").expect("write brave-browser");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&brave_exec, std::fs::Permissions::from_mode(0o755))
            .expect("chmod +x");
    }
    settings.set_sandbox_path_dirs(Some(vec![fake_bin]));

    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::Browser(
                BrowserKind::Brave,
            )),
            false,
        ),
        &mut router,
    );
    settings.launch_auth_recovery_url("https://x.com/i/flow/login");
    assert_eq!(
        settings
            .external_launches()
            .last()
            .and_then(|l| l.browser_command.as_deref()),
        Some("brave-browser"),
        "Selected Brave source with brave-browser on $PATH must launch brave-browser"
    );

    // Uninstalled browser on `$PATH` falls back to OS default opener (`None`)
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::Browser(
                BrowserKind::Zen,
            )),
            false,
        ),
        &mut router,
    );
    settings.launch_auth_recovery_url("https://x.com/i/flow/login");
    assert_eq!(
        settings
            .external_launches()
            .last()
            .and_then(|l| l.browser_command.as_deref()),
        None,
        "Selected browser missing from $PATH must fall back cleanly to OS default opener"
    );

    // Explicit `fallback_browser_command` takes precedence over `CookieImportSource`
    let _ = settings.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetFallbackBrowser("custom-launcher --incognito".to_string()),
            false,
        ),
        &mut router,
    );
    settings.launch_auth_recovery_url("https://x.com/i/flow/login");
    assert_eq!(
        settings
            .external_launches()
            .last()
            .and_then(|l| l.browser_command.as_deref()),
        Some("custom-launcher --incognito")
    );
}

#[tokio::test]
async fn shell_core_orchestrates_four_action_auth_recovery_banner_feedback_launch_and_auto_retry() {
    use scry_core::{
        AuthRecoveryAction, AuthRecoveryKind, BrowserKind, CookieImportSource,
    };
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::{X_PLUGIN_ID, XMessage, XPlugin};
    use scry_runtime::{
        ClipboardPayload, RouterMessage, RuntimeRouter, ShellAction, ShellCore,
        seed_sandbox_chromium_profile,
    };

    let mut router = RuntimeRouter::new();
    router.register_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(
        "http://127.0.0.1:9",
    )));
    let (sandbox, mut shell) = ShellCore::sandboxed("shell_core_auth_recovery_flow", router);
    let _ = shell.settle().await;

    // Open x.com/home without session cookies -> surfaces MissingSession AuthRecoveryState!
    let _ = shell.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://x.com/home".to_string()),
    });
    let _ = shell.settle().await;
    let wid = shell.workspace().focused_id().expect("wid");
    let tab_id = shell
        .workspace()
        .window(wid)
        .and_then(|w| w.active_tab_id())
        .expect("tab_id");

    let get_recovery = |shell: &ShellCore<RuntimeRouter>| {
        shell
            .router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|st| st.auth_recovery.clone())
    };

    assert_eq!(
        get_recovery(&shell).map(|r| r.kind),
        Some(AuthRecoveryKind::MissingSession)
    );

    // 1. Empty browser import (`ImportFromBrowser` against an empty profile dir) keeps banner active and sets concise inline status_feedback!
    let empty_ff = sandbox.join("empty_ff/abcd.default-release");
    scry_runtime::seed_sandbox_gecko_profile(&empty_ff, "136.0", &[]).expect("seed empty ff");
    shell.set_sandbox_browser_dirs(vec![empty_ff]);
    let _ = shell.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::AuthRecovery {
            tab_id: Some(tab_id),
            is_private: false,
            action: AuthRecoveryAction::ImportFromBrowser,
        },
    )));
    let _ = shell.settle().await;
    let rec_after_empty = get_recovery(&shell).expect("banner remains active on 0-cookie import");
    assert!(
        rec_after_empty
            .status_feedback
            .as_deref()
            .unwrap_or("")
            .contains("No matching cookies found"),
        "Expected concise status feedback on 0-cookie import, got: {:?}",
        rec_after_empty.status_feedback
    );

    // 2. SelectSource(Brave) + OpenBrowser resolves brave-browser on sandboxed $PATH!
    let fake_bin = sandbox.join("bin");
    std::fs::create_dir_all(&fake_bin).expect("mkdir bin");
    let brave_bin = fake_bin.join("brave-browser");
    std::fs::write(&brave_bin, "#!/bin/sh\nexit 0\n").expect("write brave-browser");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&brave_bin, std::fs::Permissions::from_mode(0o755))
            .expect("chmod +x");
    }
    shell.set_sandbox_path_dirs(Some(vec![fake_bin]));

    let _ = shell.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::AuthRecovery {
            tab_id: Some(tab_id),
            is_private: false,
            action: AuthRecoveryAction::SelectSource(CookieImportSource::Browser(
                BrowserKind::Brave,
            )),
        },
    )));
    let _ = shell.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::AuthRecovery {
            tab_id: Some(tab_id),
            is_private: false,
            action: AuthRecoveryAction::OpenBrowser,
        },
    )));
    let _ = shell.settle().await;
    assert_eq!(
        shell
            .external_launches()
            .last()
            .and_then(|l| l.browser_command.as_deref()),
        Some("brave-browser")
    );

    // 3. Disallowed-only clipboard paste (`cf_clearance` + `guest_id`) imports 0 cookies & keeps banner active!
    shell.set_sandbox_clipboard(Some(ClipboardPayload::Text(
        "curl 'https://x.com/home' -H 'Cookie: cf_clearance=bad_cf; guest_id=bad_guest'"
            .to_string(),
    )));
    let _ = shell.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::AuthRecovery {
            tab_id: Some(tab_id),
            is_private: false,
            action: AuthRecoveryAction::PasteCookies,
        },
    )));
    let _ = shell.settle().await;
    assert!(get_recovery(&shell).is_some());
    assert!(
        shell
            .router()
            .plugin_cookie_store(X_PLUGIN_ID)
            .expect("x store")
            .snapshot()
            .origins
            .is_empty()
    );

    // 4. Seed Brave profile with valid `auth_token` + `ct0` -> click `ImportFromBrowser` -> imports into CookieStore & clears banner!
    let brave_dir = sandbox.join("BraveSoftware/Brave-Browser");
    seed_sandbox_chromium_profile(
        &brave_dir,
        "135.0.0.0",
        &[
            (".x.com", "auth_token", "valid_brave_auth", "/", 2_100_000_000, true),
            (".x.com", "ct0", "valid_brave_ct0", "/", 2_100_000_000, true),
            (".x.com", "cf_clearance", "must_strip_cf", "/", 2_100_000_000, true),
        ],
    )
    .expect("seed brave");
    shell.set_sandbox_browser_dirs(vec![brave_dir]);

    let _ = shell.dispatch(ShellAction::PluginMessage(RouterMessage::new(
        X_PLUGIN_ID,
        XMessage::AuthRecovery {
            tab_id: Some(tab_id),
            is_private: false,
            action: AuthRecoveryAction::ImportFromBrowser,
        },
    )));
    // Note: without a loopback X server, the auto-triggered retry hits network/sandbox error,
    // which is NOT MissingSession — proving AuthRecoveryState(MissingSession) was cleared and route load re-fired!
    let _ = shell.settle().await;
    assert_ne!(
        get_recovery(&shell).map(|r| r.kind),
        Some(AuthRecoveryKind::MissingSession),
        "Valid cookie import via AuthRecoveryBanner must clear MissingSession and auto-retry!"
    );
    let final_snap = shell
        .router()
        .plugin_cookie_store(X_PLUGIN_ID)
        .expect("x store")
        .snapshot();
    assert_eq!(
        final_snap.origins["x.com"].cookies["auth_token"].value,
        "valid_brave_auth"
    );
    assert!(!final_snap.origins["x.com"].cookies.contains_key("cf_clearance"));
}
