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
    let profile = ShellProfile::sandboxed("scry", "Scry", false, &sandbox);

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
    let multi_profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.join("multi"));
    let standalone_profile =
        ShellProfile::sandboxed("scry-x", "Scry X", true, sandbox.join("standalone"));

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
