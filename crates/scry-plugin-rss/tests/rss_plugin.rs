//! Integration tests for `scry-plugin-rss` covering:
//! - End-to-end loopback HTTP RSS 2.0, Atom 1.0, JSON Feed 1.1, and HTML `<link rel="alternate">`
//!   autodiscovery via `RssCore` + `RuntimeRouter`.
//! - OPML import/export, subscriptions, and download CLI subcommands inside `TestSandbox`.
//! - Two-tier SQLite archiving (`Ctrl+Alt+a` / `agent_archive_thread`), `RssAgentOps`
//!   (`agent_list_archives`, `agent_search`, `agent_fetch`, `delete_archive_entry`), and
//!   `PrivateTab` zero-disk-write isolation.
//! - `UnifiedFeed` `feed_items_for_tab` projection and `SharedStreamAction` / plugin keybinds
//!   (`j`, `k`, `m`, `u`, `r`).
//! - Headless `RssIcedView` (`#[cfg(feature = "iced")]`) and `RssEguiView`
//!   (`#[cfg(feature = "egui")]`) instantiation & rendering smoke tests.

use scry_core::{
    PluginTabStore, STREAM_ACTION_NEXT, STREAM_ACTION_PREV, STREAM_ACTION_REFRESH,
    STREAM_ACTION_TOGGLE_ARCHIVE_THREAD, ShellSettings, TabId, TestSandbox,
};
use scry_plugin_rss::{
    RSS_PLUGIN_ID, RssAgentOps, RssCore, RssEntry, RssFeed, RssMessage, RssRoute, RssSettings,
    RssStore, RssTabSession, compute_entry_key, parse_opml,
};
use scry_runtime::{
    AgentFetchOptions, AgentSearchOptions, MediaStore, PluginAgentOps,
    PluginCore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext, RuntimeRouter,
    ScrollAlignMode, ScrollOp, SettingsStatus, ShellProfile, ShellWorkspace,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const FIXTURE_RSS2_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Loopback RSS 2.0 Feed</title>
    <link>http://127.0.0.1/blog</link>
    <description>Sample RSS 2.0 fixture</description>
    <item>
      <guid>rss-item-1</guid>
      <title>First RSS Post</title>
      <link>http://127.0.0.1/posts/1</link>
      <author>alice@example.com</author>
      <pubDate>Mon, 01 Jan 2024 12:00:00 GMT</pubDate>
      <description><![CDATA[<p>Hello from <b>RSS 2.0</b> with rust systems notes.</p>]]></description>
    </item>
    <item>
      <guid>rss-item-2</guid>
      <title>Second RSS Post</title>
      <link>http://127.0.0.1/posts/2</link>
      <pubDate>Tue, 02 Jan 2024 12:00:00 GMT</pubDate>
      <description>Second entry summary text.</description>
    </item>
  </channel>
</rss>"#;

const FIXTURE_ATOM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Loopback Atom Feed</title>
  <id>urn:uuid:atom-feed-1</id>
  <updated>2024-01-03T10:00:00Z</updated>
  <entry>
    <id>atom-entry-1</id>
    <title>Atom Release Notes</title>
    <link href="http://127.0.0.1/atom/1"/>
    <author><name>Bob</name></author>
    <updated>2024-01-03T10:00:00Z</updated>
    <summary>Atom summary for integration testing.</summary>
  </entry>
</feed>"#;

const FIXTURE_JSON_FEED: &str = r#"{
  "version": "https://jsonfeed.org/version/1.1",
  "title": "Loopback JSON Feed",
  "home_page_url": "http://127.0.0.1/",
  "items": [
    {
      "id": "json-item-1",
      "url": "http://127.0.0.1/json/1",
      "title": "JSON Feed Article",
      "content_text": "Plain text body from JSON Feed 1.1.",
      "date_published": "2024-01-04T08:00:00Z",
      "authors": [{"name": "Carol"}]
    }
  ]
}"#;

const FIXTURE_HTML_DISCOVERY: &str = r#"<!doctype html>
<html>
  <head>
    <title>Autodiscovery Blog</title>
    <link rel="alternate" type="application/rss+xml" title="Blog RSS" href="/rss.xml" />
  </head>
  <body><h1>Welcome</h1></body>
</html>"#;

async fn spawn_loopback_rss_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");

                let (status, content_type, body) = match path {
                    "/rss.xml" => ("200 OK", "application/rss+xml; charset=utf-8", FIXTURE_RSS2_XML),
                    "/atom.xml" => ("200 OK", "application/atom+xml; charset=utf-8", FIXTURE_ATOM_XML),
                    "/feed.json" => ("200 OK", "application/feed+json; charset=utf-8", FIXTURE_JSON_FEED),
                    "/blog" => ("200 OK", "text/html; charset=utf-8", FIXTURE_HTML_DISCOVERY),
                    _ => ("404 Not Found", "text/plain", "not found"),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });

    format!("http://127.0.0.1:{}", addr.port())
}

fn sandbox_plugin_context(sandbox: &TestSandbox) -> scry_runtime::PluginContext {
    let profile = ShellProfile::sandboxed("scry-rss-test", "scry-rss-test", true, sandbox.root());
    profile.plugin_context(RSS_PLUGIN_ID)
}

fn sample_entries(feed_url: &str) -> (RssFeed, Vec<RssEntry>) {
    let feed = RssFeed {
        url: feed_url.to_string(),
        title: "Sample Rust Feed".to_string(),
        site_url: Some("https://example.test/".to_string()),
        description: Some("Feed description".to_string()),
        icon_url: None,
        last_fetched_ts: Some(1_704_067_200),
        is_archived: false,
        is_full_media: false,
        etag: None,
        last_modified: None,
    };
    let entries = vec![
        RssEntry {
            key: compute_entry_key(feed_url, "e1"),
            feed_url: feed_url.to_string(),
            entry_id: "e1".to_string(),
            title: "First Entry Title".to_string(),
            author: Some("Alice".to_string()),
            link: Some("https://example.test/1".to_string()),
            published_ts: Some(1_704_067_200),
            summary: "First summary about Rust async.".to_string(),
            content_text: "Full article body for first entry.".to_string(),
            media_url: Some("https://example.test/img1.jpg".to_string()),
            is_read: false,
        },
        RssEntry {
            key: compute_entry_key(feed_url, "e2"),
            feed_url: feed_url.to_string(),
            entry_id: "e2".to_string(),
            title: "Second Entry Title".to_string(),
            author: Some("Bob".to_string()),
            link: Some("https://example.test/2".to_string()),
            published_ts: Some(1_704_153_600),
            summary: "Second summary about SQLite.".to_string(),
            content_text: "Full article body for second entry.".to_string(),
            media_url: None,
            is_read: true,
        },
    ];
    (feed, entries)
}

#[tokio::test]
async fn test_loopback_http_rss2_atom_json_and_html_autodiscovery_via_runtime_router() {
    let base = spawn_loopback_rss_server().await;
    let sandbox = TestSandbox::new("rss-loopback-router");
    let profile =
        ShellProfile::sandboxed("scry-rss-loopback", "scry-rss-loopback", true, sandbox.root());
    let shell_settings = ShellSettings::default();

    // Register RssCore in RuntimeRouter to verify URL claiming & routing end-to-end.
    let mut router = RuntimeRouter::new();
    router.register_plugin(RssCore::new());
    let _ = router.init_all(&profile, &shell_settings);

    // 1. Direct RSS 2.0, Atom 1.0, JSON Feed 1.1, and rss:<blog> URL claiming via RuntimeRouter
    let rss_url = format!("{base}/rss.xml");
    let atom_url = format!("{base}/atom.xml");
    let json_url = format!("{base}/feed.json");
    let blog_url = format!("{base}/blog");

    assert!(router.parse_url(&rss_url, None, false, &shell_settings, false).is_some());
    assert!(router.parse_url(&atom_url, None, false, &shell_settings, false).is_some());
    assert!(router.parse_url(&json_url, None, false, &shell_settings, false).is_some());
    assert!(
        router
            .parse_url(&format!("rss:{blog_url}"), None, false, &shell_settings, false)
            .is_some()
    );

    // 2. Fetch all four formats through a sandboxed RssCore (loopback allowed in sandbox)
    let mut core = RssCore::new();
    let ctx = profile.plugin_context(RSS_PLUGIN_ID);
    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, RssSettings::default(), &mut tabs);
    let ua = core.effective_user_agent();

    let (rss_feed, rss_entries) = core
        .client
        .fetch_feed(&rss_url, &ua)
        .await
        .expect("fetch rss 2.0");
    assert_eq!(rss_feed.title, "Loopback RSS 2.0 Feed");
    assert_eq!(rss_entries.len(), 2);
    assert_eq!(rss_entries[0].title, "First RSS Post");
    assert!(rss_entries[0].summary.contains("RSS 2.0"));

    let (atom_feed, atom_entries) = core
        .client
        .fetch_feed(&atom_url, &ua)
        .await
        .expect("fetch atom 1.0");
    assert_eq!(atom_feed.title, "Loopback Atom Feed");
    assert_eq!(atom_entries.len(), 1);
    assert_eq!(atom_entries[0].author.as_deref(), Some("Bob"));

    let (json_feed, json_entries) = core
        .client
        .fetch_feed(&json_url, &ua)
        .await
        .expect("fetch json feed 1.1");
    assert_eq!(json_feed.title, "Loopback JSON Feed");
    assert_eq!(json_entries.len(), 1);
    assert_eq!(json_entries[0].title, "JSON Feed Article");

    // 3. HTML <link rel="alternate"> autodiscovery (/blog -> /rss.xml)
    let (disc_feed, disc_entries) = core
        .client
        .fetch_feed(&blog_url, &ua)
        .await
        .expect("autodiscover from html");
    assert_eq!(disc_feed.title, "Loopback RSS 2.0 Feed");
    assert_eq!(disc_entries.len(), 2);

    // 4. FeedFetched updates tab session and emits tab title update
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let tab_id: TabId = 10;
    let route = RssRoute::Feed {
        url: rss_url.clone(),
    };
    let out = core.update(
        PluginUpdateContext {
            active_tab: Some(tab_id),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
            media: &mut media,
        },
        RssMessage::FeedFetched {
            tab_id,
            route,
            result: Box::new(Ok((rss_feed, rss_entries))),
        },
    );
    assert_eq!(
        out.title_updates,
        vec![(tab_id, "Loopback RSS 2.0 Feed".to_string())]
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.entries.len()), Some(2));
}

#[tokio::test]
async fn test_cli_opml_import_export_subscriptions_and_download_in_sandbox() {
    let base = spawn_loopback_rss_server().await;
    let sandbox = TestSandbox::new("rss-cli-opml");
    let ctx = sandbox_plugin_context(&sandbox);
    let core = RssCore::new();

    let opml_in = sandbox.root().join("in.opml");
    let opml_out = sandbox.root().join("out.opml");
    let opml_content = r#"<?xml version="1.0" encoding="UTF-8"?>
<opml version="2.0">
  <head><title>Test Feeds</title></head>
  <body>
    <outline text="Tech">
      <outline type="rss" text="Rust Blog" xmlUrl="https://blog.rust-lang.org/feed.xml" htmlUrl="https://blog.rust-lang.org/"/>
      <outline type="rss" text="LWN" xmlUrl="https://lwn.net/headlines/rss"/>
    </outline>
  </body>
</opml>"#;
    std::fs::write(&opml_in, opml_content).expect("write opml");

    // import-opml
    core.execute_cli(&ctx, "import-opml", &[opml_in.display().to_string()])
        .expect("import-opml");

    // subscriptions
    core.execute_cli(&ctx, "subscriptions", &[])
        .expect("subscriptions");

    // export-opml
    core.execute_cli(&ctx, "export-opml", &[opml_out.display().to_string()])
        .expect("export-opml");
    let exported = std::fs::read_to_string(&opml_out).expect("read exported opml");
    let parsed = parse_opml(&exported);
    assert_eq!(parsed.len(), 2);
    assert!(parsed.iter().any(|o| o.xml_url == "https://blog.rust-lang.org/feed.xml"));
    assert!(parsed.iter().any(|o| o.xml_url == "https://lwn.net/headlines/rss"));

    // download against loopback server
    let feed_url = format!("{base}/rss.xml");
    let feed_url_clone = feed_url.clone();
    let ctx_clone = ctx.clone();
    tokio::task::spawn_blocking(move || {
        let cli_core = RssCore::new();
        cli_core.execute_cli(&ctx_clone, "download", &[feed_url_clone])
    })
    .await
    .expect("join blocking")
    .expect("download cli");

    let store = RssStore::new_with_rolling_dir(
        ctx.plugin_data_dir.clone(),
        ctx.rolling_cache_dir.clone(),
    );
    let loaded = store
        .load_feed_and_entries(&feed_url)
        .expect("load downloaded")
        .expect("feed persisted");
    assert!(loaded.0.is_archived);
    assert_eq!(loaded.1.len(), 2);
}

#[tokio::test]
async fn test_gui_opml_import_and_export_offload_to_async_plugin_task() {
    let sandbox = TestSandbox::new("rss-gui-opml-async");
    let ctx = sandbox_plugin_context(&sandbox);

    let mut core = RssCore::new();
    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, RssSettings::default(), &mut tabs);

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();

    let opml_in = sandbox.root().join("gui_in.opml");
    let opml_out = sandbox.root().join("gui_out.opml");
    let opml_content = r#"<?xml version="1.0" encoding="UTF-8"?>
<opml version="2.0">
  <head><title>GUI OPML Test</title></head>
  <body>
    <outline text="News">
      <outline type="rss" text="Rust Blog" xmlUrl="https://blog.rust-lang.org/feed.xml" htmlUrl="https://blog.rust-lang.org/"/>
      <outline type="rss" text="LWN" xmlUrl="https://lwn.net/headlines/rss"/>
    </outline>
  </body>
</opml>"#;
    std::fs::write(&opml_in, opml_content).expect("write opml");

    // 1. ImportOpmlFromPath must offload to an async PluginTask rather than blocking GUI update.
    let import_out = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, None, &[]),
            media: &mut media,
        },
        RssMessage::ImportOpmlFromPath(Some(opml_in.clone())),
    );
    assert!(
        import_out.settings_status.is_none(),
        "GUI thread should not synchronously set completion status"
    );
    assert!(
        !import_out.tasks.is_empty(),
        "ImportOpmlFromPath must return a non-empty async PluginTask"
    );
    let (ready, mut futs) = import_out.tasks.into_parts();
    assert!(ready.is_empty());
    assert_eq!(futs.len(), 1);
    let import_msg = futs.remove(0).await;
    assert!(
        matches!(import_msg, RssMessage::OpmlImportCompleted(Ok((2, 2)))),
        "Expected OpmlImportCompleted(Ok((2, 2))), got {import_msg:?}"
    );

    let completed_import = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, None, &[]),
            media: &mut media,
        },
        import_msg,
    );
    assert!(matches!(
        completed_import.settings_status,
        Some(SettingsStatus::Success(ref msg)) if msg.contains("2 feed(s)")
    ));
    assert!(
        !completed_import.tasks.is_empty(),
        "Successful import must schedule store stats refresh task"
    );

    // 2. Missing OPML file completes with OpmlImportCompleted(Err(_)).
    let missing_out = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, None, &[]),
            media: &mut media,
        },
        RssMessage::ImportOpmlFromPath(Some(sandbox.root().join("does_not_exist.opml"))),
    );
    let (_, mut missing_futs) = missing_out.tasks.into_parts();
    assert_eq!(missing_futs.len(), 1);
    let missing_msg = missing_futs.remove(0).await;
    assert!(matches!(missing_msg, RssMessage::OpmlImportCompleted(Err(_))));
    let missing_done = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, None, &[]),
            media: &mut media,
        },
        missing_msg,
    );
    assert!(matches!(
        missing_done.settings_status,
        Some(SettingsStatus::Error(_))
    ));

    // 3. ExportOpmlToPath must offload to an async PluginTask and write atomically.
    let export_out = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, None, &[]),
            media: &mut media,
        },
        RssMessage::ExportOpmlToPath(Some(opml_out.clone())),
    );
    assert!(export_out.settings_status.is_none());
    assert!(
        !export_out.tasks.is_empty(),
        "ExportOpmlToPath must return a non-empty async PluginTask"
    );
    let (export_ready, mut export_futs) = export_out.tasks.into_parts();
    assert!(export_ready.is_empty());
    assert_eq!(export_futs.len(), 1);
    let export_msg = export_futs.remove(0).await;
    assert!(
        matches!(export_msg, RssMessage::OpmlExportCompleted(Ok((2, ref p))) if *p == opml_out),
        "Expected OpmlExportCompleted(Ok((2, opml_out))), got {export_msg:?}"
    );

    let completed_export = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, None, &[]),
            media: &mut media,
        },
        export_msg,
    );
    assert!(matches!(
        completed_export.settings_status,
        Some(SettingsStatus::Success(ref msg)) if msg.contains("2 subscription(s)")
    ));

    let exported = std::fs::read_to_string(&opml_out).expect("read exported opml");
    let parsed = parse_opml(&exported);
    assert_eq!(parsed.len(), 2);
}

#[test]
fn test_two_tier_archiving_agent_ops_and_private_tab_zero_disk_write() {
    let sandbox = TestSandbox::new("rss-archive-private");
    let ctx = sandbox_plugin_context(&sandbox);

    let mut core = RssCore::new();
    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, RssSettings::default(), &mut tabs);

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();

    // 1. PrivateTab: fetching & pressing Ctrl+Alt+a must write NOTHING to SQLite on disk
    let priv_tab: TabId = 99;
    let priv_url = "https://private.example.test/feed.xml";
    let (priv_feed, priv_entries) = sample_entries(priv_url);
    tabs.entry_or_default(priv_tab, true).route = RssRoute::Feed {
        url: priv_url.to_string(),
    };
    let _ = core.update(
        PluginUpdateContext {
            active_tab: Some(priv_tab),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(priv_tab), &[]),
            media: &mut media,
        },
        RssMessage::FeedFetched {
            tab_id: priv_tab,
            route: RssRoute::Feed {
                url: priv_url.to_string(),
            },
            result: Box::new(Ok((priv_feed, priv_entries))),
        },
    );
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(priv_tab),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(priv_tab), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(
        !core.store().db_path().exists(),
        "PrivateTab must never create or write rss_store.sqlite on disk"
    );

    // 2. Regular tab: persist + archive + verify RssAgentOps end-to-end
    let pub_url = "https://public.example.test/feed.xml";
    let (pub_feed, pub_entries) = sample_entries(pub_url);
    core.store()
        .save_feed_and_entries(&pub_feed, &pub_entries)
        .expect("save public feed");

    let agent = RssAgentOps::new(RssSettings::default());
    let archived = agent
        .agent_archive_thread(&ctx, pub_url)
        .expect("agent_archive_thread");
    assert_eq!(archived.plugin_id, RSS_PLUGIN_ID);
    assert_eq!(archived.thread_id, pub_url);
    assert_eq!(archived.replies_count, 2);

    let list = agent
        .agent_list_archives(&ctx, &scry_runtime::PluginArchiveScanOptions::default())
        .expect("agent_list_archives");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].url, pub_url);

    let hits = agent
        .agent_search(
            &ctx,
            &AgentSearchOptions {
                query: "SQLite".to_string(),
                scope: scry_runtime::AgentSearchScope::Archive,
                plugin: None,
                target: None,
                limit: 10,
            },
        )
        .expect("agent_search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "Second Entry Title");

    let doc = agent
        .agent_fetch(&ctx, pub_url, &AgentFetchOptions::default())
        .expect("agent_fetch feed");
    assert_eq!(doc.route_kind, "feed");
    assert_eq!(doc.total_items, 2);
    assert!(doc.is_archived);

    let article_uri = RssRoute::Article {
        feed_url: pub_url.to_string(),
        entry_id: "e1".to_string(),
    }
    .canonical_url();
    let article_doc = agent
        .agent_fetch(&ctx, &article_uri, &AgentFetchOptions::default())
        .expect("agent_fetch article");
    assert_eq!(article_doc.route_kind, "article");
    assert_eq!(article_doc.total_items, 1);

    agent
        .delete_archive_entry(&ctx, "rss", "public.example.test", pub_url)
        .expect("delete_archive_entry");
    let after_delete = agent
        .agent_list_archives(&ctx, &scry_runtime::PluginArchiveScanOptions::default())
        .expect("list after delete");
    assert!(after_delete.is_empty());
}

#[test]
fn test_unified_feed_projection_and_stream_keybinds() {
    let mut core = RssCore::new();
    let tab_id: TabId = 7;
    let feed_url = "https://feeds.example.test/rust.xml";
    let (feed, entries) = sample_entries(feed_url);

    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = RssRoute::Feed {
        url: feed_url.to_string(),
    };
    sess.feed = Some(feed);
    sess.entries = entries;
    sess.stream.viewport_height = 600.0;

    // UnifiedFeed projection
    let items = core.feed_items_for_tab(tab_id, tabs.get(tab_id).expect("sess"));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].plugin_id, RSS_PLUGIN_ID);
    assert_eq!(items[0].title.as_deref(), Some("First Entry Title"));
    assert_eq!(items[0].media.len(), 1);
    assert_eq!(items[1].title.as_deref(), Some("Second Entry Title"));

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // j -> focus index 1 + FocusStep { is_down: true }
    let out_j = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_NEXT.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));
    assert!(matches!(
        out_j.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            mode: ScrollAlignMode::FocusStep { is_down: true },
            ..
        })
    ));

    // k -> focus index 0 + FocusStep { is_down: false }
    let out_k = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_PREV.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(0));
    assert!(matches!(
        out_k.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            mode: ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));

    // m -> toggle_entry_read on focused entry (e1: false -> true)
    assert!(!tabs.get(tab_id).expect("sess").entries[0].is_read);
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction("toggle_entry_read".to_string()),
    );
    assert!(tabs.get(tab_id).expect("sess").entries[0].is_read);

    // u -> toggle_unread_only
    assert!(!tabs.get(tab_id).expect("sess").unread_only);
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction("toggle_unread_only".to_string()),
    );
    assert!(tabs.get(tab_id).expect("sess").unread_only);
    assert!(tabs.get(tab_id).expect("sess").visible_entry_indices().is_empty());

    // r -> refresh
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_REFRESH.to_string()),
    );
}

#[cfg(feature = "iced")]
#[test]
fn test_headless_rss_iced_view_smoke() {
    use std::collections::HashSet;

    use scry_core::{ImageScalingMode, TimestampDisplayMode};
    use scry_iced::{
        AppPalette, IntoRegisteredPlugin, MediaCache, PluginView, PluginViewContext, ViewRouter,
    };
    use scry_plugin_rss::FeedSubscription;
    use scry_plugin_rss::iced_view::RssIcedView;

    // Verify IntoRegisteredPlugin registration in Iced ViewRouter
    let mut vrouter = ViewRouter::new();
    vrouter.register_plugin(RssCore::new().into_registered_plugin());

    let core = RssCore::new();
    let mut view = RssIcedView::new();
    view.on_shell_settings_changed(&scry_core::ShellSettings::default());

    let feed_url = "https://feeds.example.test/iced.xml";
    let (feed, entries) = sample_entries(feed_url);

    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let media_cache = MediaCache::default();

    let routes = [
        (1 as TabId, RssRoute::Subscriptions, false),
        (
            2 as TabId,
            RssRoute::Feed {
                url: feed_url.to_string(),
            },
            false,
        ),
        (
            3 as TabId,
            RssRoute::Article {
                feed_url: feed_url.to_string(),
                entry_id: "e1".to_string(),
            },
            false,
        ),
        (
            4 as TabId,
            RssRoute::Feed {
                url: feed_url.to_string(),
            },
            true,
        ),
    ];

    for (tab_id, route, is_private) in &routes {
        let sess = tabs.entry_or_default(*tab_id, *is_private);
        sess.route = route.clone();
        sess.feed = Some(feed.clone());
        sess.entries = entries.clone();
        sess.subscriptions = vec![FeedSubscription {
            feed_url: feed_url.to_string(),
            title: "Sample Rust Feed".to_string(),
            site_url: None,
            category: Some("Tech".to_string()),
            last_fetched_ts: Some(1_704_067_200),
            etag: None,
            last_modified: None,
        }];
        sess.last_refreshed_unix = Some(1_704_067_200);

        let snap = scry_iced::PluginSnapshot {
            tabs: &tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(*tab_id), &[]),
            media: &media_cache,
        };
        let vctx = PluginViewContext {
            is_private: *is_private,
            search: None,
            hint_mode: None,
            palette: AppPalette::default(),
            window_size: iced::Size::new(1280.0, 800.0),
            sidebar_width: 240.0,
            scale_factor: 1.0,
            ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
            post_font_size: scry_core::DEFAULT_POST_FONT_SIZE_PT,
            image_scaling_mode: ImageScalingMode::default(),
            timestamp_display_mode: TimestampDisplayMode::Relative,
            scroll: scry_core::ScrollPrefs::default(),
            smooth_wheel_scrolling: false,
            smooth_keyboard_scrolling: false,
            quote_hover_preview: true,
            modifiers: iced::keyboard::Modifiers::empty(),
        };
        let _el = view.view(&core, *tab_id, route, snap, vctx);
    }

    assert!(view.layout_cache(2).is_some());
    view.on_all_private_closed();
    assert!(view.layout_cache(4).is_none());
    view.on_tab_reset(2);
    view.on_tab_closed(1);
    view.on_prune_closed(&HashSet::new());
}

#[cfg(feature = "egui")]
#[test]
fn test_headless_rss_egui_view_smoke() {
    use std::collections::HashSet;

    use scry_core::{ImageScalingMode, KeyModifiers, ScrollPrefs, TimestampDisplayMode};
    use scry_egui::{
        AppPalette, EguiViewContext, IntoRegisteredPlugin, PluginSnapshot, PluginView, ViewRouter,
    };
    use scry_plugin_rss::FeedSubscription;
    use scry_plugin_rss::egui_view::RssEguiView;

    // Verify IntoRegisteredPlugin registration in egui ViewRouter
    let mut vrouter = ViewRouter::new();
    vrouter.register_plugin(RssCore::new().into_registered_plugin());

    let core = RssCore::new();
    let mut view = RssEguiView::new();

    let feed_url = "https://feeds.example.test/egui.xml";
    let (feed, entries) = sample_entries(feed_url);

    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let media = MediaStore::new();

    let routes = [
        (1 as TabId, RssRoute::Subscriptions, false),
        (
            2 as TabId,
            RssRoute::Feed {
                url: feed_url.to_string(),
            },
            false,
        ),
        (
            3 as TabId,
            RssRoute::Article {
                feed_url: feed_url.to_string(),
                entry_id: "e1".to_string(),
            },
            false,
        ),
        (
            4 as TabId,
            RssRoute::Feed {
                url: feed_url.to_string(),
            },
            true,
        ),
    ];

    let egui_ctx = egui::Context::default();
    for (tab_id, route, is_private) in &routes {
        let sess = tabs.entry_or_default(*tab_id, *is_private);
        sess.route = route.clone();
        sess.feed = Some(feed.clone());
        sess.entries = entries.clone();
        sess.subscriptions = vec![FeedSubscription {
            feed_url: feed_url.to_string(),
            title: "Sample Rust Feed".to_string(),
            site_url: None,
            category: Some("Tech".to_string()),
            last_fetched_ts: Some(1_704_067_200),
            etag: None,
            last_modified: None,
        }];
        sess.last_refreshed_unix = Some(1_704_067_200);

        let snap = PluginSnapshot {
            tabs: &tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(*tab_id), &[]),
            media: &media,
        };
        let mut emitted = Vec::new();
        let mut out = egui_ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let vctx = EguiViewContext {
                    is_private: *is_private,
                    search: None,
                    hint_mode: None,
                    palette: AppPalette::default(),
                    window_size: egui::Vec2::new(1280.0, 800.0),
                    sidebar_width: 240.0,
                    scale_factor: 1.0,
                    post_font_size: scry_core::DEFAULT_POST_FONT_SIZE_PT,
                    image_scaling_mode: ImageScalingMode::default(),
                    timestamp_display_mode: TimestampDisplayMode::Relative,
                    scroll: ScrollPrefs::default(),
                    smooth_wheel_scrolling: false,
                    smooth_keyboard_scrolling: false,
                    quote_hover_preview: true,
                    modifiers: KeyModifiers::EMPTY,
                };
                view.ui(ui, &core, *tab_id, route, snap, &vctx, &mut |m| {
                    emitted.push(m);
                });
            });
        });
        out.textures_delta.clear();
    }

    assert!(view.stream_state(2).is_some());
    view.on_all_private_closed();
    assert!(view.stream_state(4).is_none());
    view.on_tab_reset(2);
    view.on_tab_closed(1);
    view.on_prune_closed(&HashSet::new());
}

#[test]
fn rss_stream_selection_on_subscriptions_and_feed_ignores_article() {
    use scry_core::{
        STREAM_ACTION_CLEAR_SELECTION, STREAM_ACTION_TOGGLE_SELECTED_ONLY,
        STREAM_ACTION_TOGGLE_SELECTION,
    };

    let mut core = RssCore::new();
    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let feed_url = "https://feeds.example.test/selection.xml";
    let (feed, entries) = sample_entries(feed_url);
    assert_eq!(entries.len(), 2);

    // 1. Feed stream: Alt+s marks focused card, Alt+Shift+v filters to selected only, Ctrl+Alt+s clears.
    let feed_tab: TabId = 10;
    let feed_route = RssRoute::Feed {
        url: feed_url.to_string(),
    };
    {
        let sess = tabs.entry_or_default(feed_tab, false);
        sess.route = feed_route.clone();
        sess.feed = Some(feed.clone());
        sess.entries = entries.clone();
    }

    let dispatch = |core: &mut RssCore,
                    tabs: &mut PluginTabStore<RssTabSession>,
                    media: &mut MediaStore,
                    tab_id: TabId,
                    action: &str| {
        let state = PluginStateRef {
            tabs,
            topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
            media,
        };
        let ctx = PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private: false,
            ..PluginUpdateContext::default()
        };
        core.on_event(ctx, state, PluginEvent::KeybindAction(action.to_string()))
    };

    // Focus entry 1 and mark it with Alt+s
    dispatch(&mut core, &mut tabs, &mut media, feed_tab, STREAM_ACTION_NEXT);
    assert_eq!(tabs.get(feed_tab).unwrap().stream.focused_idx, 1);
    dispatch(
        &mut core,
        &mut tabs,
        &mut media,
        feed_tab,
        STREAM_ACTION_TOGGLE_SELECTION,
    );
    {
        let sess = tabs.get(feed_tab).unwrap();
        assert_eq!(sess.stream.selected_count(), 1);
        assert!(sess.stream.is_card_selected(entries[1].key));
        assert_eq!(sess.visible_entry_indices(), vec![0, 1]);
    }

    // Alt+Shift+v filters visible entries to only the marked card
    dispatch(
        &mut core,
        &mut tabs,
        &mut media,
        feed_tab,
        STREAM_ACTION_TOGGLE_SELECTED_ONLY,
    );
    {
        let sess = tabs.get(feed_tab).unwrap();
        assert!(sess.stream.is_selected_only());
        assert_eq!(sess.visible_entry_indices(), vec![1]);
    }

    // Ctrl+Alt+s clears selection and restores all visible entries
    dispatch(
        &mut core,
        &mut tabs,
        &mut media,
        feed_tab,
        STREAM_ACTION_CLEAR_SELECTION,
    );
    {
        let sess = tabs.get(feed_tab).unwrap();
        assert_eq!(sess.stream.selected_count(), 0);
        assert!(!sess.stream.is_selected_only());
        assert_eq!(sess.visible_entry_indices(), vec![0, 1]);
    }

    // 2. Subscriptions stream also supports StreamSelection
    let subs_tab: TabId = 11;
    {
        let sess = tabs.entry_or_default(subs_tab, false);
        sess.route = RssRoute::Subscriptions;
        sess.entries = entries.clone();
    }
    dispatch(
        &mut core,
        &mut tabs,
        &mut media,
        subs_tab,
        STREAM_ACTION_TOGGLE_SELECTION,
    );
    assert_eq!(tabs.get(subs_tab).unwrap().stream.selected_count(), 1);
    dispatch(
        &mut core,
        &mut tabs,
        &mut media,
        subs_tab,
        STREAM_ACTION_TOGGLE_SELECTED_ONLY,
    );
    assert_eq!(
        tabs.get(subs_tab).unwrap().visible_entry_indices(),
        vec![0]
    );

    // 3. Article route ignores StreamSelection actions
    let art_tab: TabId = 12;
    let art_route = RssRoute::Article {
        feed_url: feed_url.to_string(),
        entry_id: entries[0].entry_id.clone(),
    };
    {
        let sess = tabs.entry_or_default(art_tab, false);
        sess.route = art_route;
        sess.entries = vec![entries[0].clone()];
    }
    dispatch(
        &mut core,
        &mut tabs,
        &mut media,
        art_tab,
        STREAM_ACTION_TOGGLE_SELECTION,
    );
    assert_eq!(tabs.get(art_tab).unwrap().stream.selected_count(), 0);
}

#[test]
fn rss_core_screenshot_keybinds_and_prepare_screenshot() {
    use scry_core::{
        CustomColors, STREAM_ACTION_SCREENSHOT_SAVE_AS, STREAM_ACTION_SCREENSHOT_SELECTED,
        STREAM_ACTION_SCREENSHOT_STREAM, ScreenshotCaptureScope, ScreenshotFilenameConfig,
    };
    use scry_runtime::StreamScreenshotIntent;

    let mut core = RssCore::new();
    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let feed_url = "https://feeds.example.test/rust.xml";
    let (feed, entries) = sample_entries(feed_url);

    let feed_tab: TabId = 20;
    {
        let sess = tabs.entry_or_default(feed_tab, false);
        sess.route = RssRoute::Feed {
            url: feed_url.to_string(),
        };
        sess.feed = Some(feed.clone());
        sess.entries = entries.clone();
        sess.stream.focused_idx = 1;
    }

    // 1. Keybind intents: S, Ctrl+Shift+s, Alt+Shift+s
    for (action, expected) in [
        (
            STREAM_ACTION_SCREENSHOT_SELECTED,
            StreamScreenshotIntent::Capture {
                tab_id: feed_tab,
                scope: ScreenshotCaptureScope::SelectedOrFocused,
            },
        ),
        (
            STREAM_ACTION_SCREENSHOT_STREAM,
            StreamScreenshotIntent::Capture {
                tab_id: feed_tab,
                scope: ScreenshotCaptureScope::FullStream,
            },
        ),
        (
            STREAM_ACTION_SCREENSHOT_SAVE_AS,
            StreamScreenshotIntent::SaveAs { tab_id: feed_tab },
        ),
    ] {
        let out = core.on_event(
            PluginUpdateContext {
                active_tab: Some(feed_tab),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(feed_tab), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(action.to_string()),
        );
        assert_eq!(out.stream_screenshot_intents, vec![expected]);
    }

    // 2. prepare_screenshot on Feed (focused, selected subset, full stream)
    let prepared_focused = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(feed_tab),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(feed_tab), &[]),
                media: &mut media,
            },
            feed_tab,
            ScreenshotCaptureScope::SelectedOrFocused,
            Some(880),
            CustomColors::default(),
        )
        .expect("prepare focused feed screenshot");
    assert_eq!(prepared_focused.plugin_id, RSS_PLUGIN_ID);
    assert!(!prepared_focused.is_private);
    let job_focused = prepared_focused
        .payload
        .downcast_ref::<scry_core::StandardScreenshotJob>()
        .expect("StandardScreenshotJob payload");
    assert_eq!(job_focused.cards.len(), 1);
    assert_eq!(job_focused.cards[0].item_key, entries[1].key);
    assert_eq!(job_focused.render_width, 880.0);
    let fname = ScreenshotFilenameConfig::default()
        .format_filename_utc(&prepared_focused.metadata, 1_704_067_200);
    assert!(
        fname.contains("feed-sample-rust-feed") && fname.ends_with(".png"),
        "unexpected default filename: {fname}"
    );
    let custom_cfg = ScreenshotFilenameConfig {
        thread_template: "{plugin}-{site}-{collection}-{stream}-{target}".to_string(),
        ..ScreenshotFilenameConfig::default()
    };
    let custom_fname = custom_cfg.format_filename_utc(&prepared_focused.metadata, 1_704_067_200);
    assert!(
        custom_fname.starts_with("rss-feeds-example-test-feed-sample-rust-feed-"),
        "unexpected custom filename: {custom_fname}"
    );

    // Mark entry 0, then SelectedOrFocused should capture entry 0 (selection overrides focus)
    tabs.get_mut(feed_tab)
        .unwrap()
        .stream
        .toggle_card_selected(entries[0].key);
    let prepared_selected = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(feed_tab),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(feed_tab), &[]),
                media: &mut media,
            },
            feed_tab,
            ScreenshotCaptureScope::SelectedOrFocused,
            None,
            CustomColors::default(),
        )
        .expect("prepare selected feed screenshot");
    let job_selected = prepared_selected
        .payload
        .downcast_ref::<scry_core::StandardScreenshotJob>()
        .expect("StandardScreenshotJob payload");
    assert_eq!(job_selected.cards.len(), 1);
    assert_eq!(job_selected.cards[0].item_key, entries[0].key);

    // FullStream captures both visible entries
    let prepared_full = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(feed_tab),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(feed_tab), &[]),
                media: &mut media,
            },
            feed_tab,
            ScreenshotCaptureScope::FullStream,
            None,
            CustomColors::default(),
        )
        .expect("prepare full stream screenshot");
    let job_full = prepared_full
        .payload
        .downcast_ref::<scry_core::StandardScreenshotJob>()
        .expect("StandardScreenshotJob payload");
    assert_eq!(job_full.cards.len(), 2);

    // 3. Article route: both SelectedOrFocused and FullStream capture the full article card
    let art_tab: TabId = 21;
    {
        let sess = tabs.entry_or_default(art_tab, true);
        sess.route = RssRoute::Article {
            feed_url: feed_url.to_string(),
            entry_id: entries[0].entry_id.clone(),
        };
        sess.feed = Some(feed);
        sess.entries = vec![entries[0].clone()];
    }
    for scope in [
        ScreenshotCaptureScope::SelectedOrFocused,
        ScreenshotCaptureScope::FullStream,
    ] {
        let prepared_art = core
            .prepare_screenshot(
                PluginUpdateContext {
                    active_tab: Some(art_tab),
                    is_private: true,
                    ..PluginUpdateContext::default()
                },
                PluginStateRef {
                    tabs: &mut tabs,
                    topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(art_tab), &[]),
                    media: &mut media,
                },
                art_tab,
                scope,
                None,
                CustomColors::default(),
            )
            .expect("prepare article screenshot");
        assert!(prepared_art.is_private);
        assert!(prepared_art.archive_screenshots_dir.is_none());
        let job_art = prepared_art
            .payload
            .downcast_ref::<scry_core::StandardScreenshotJob>()
            .expect("StandardScreenshotJob payload");
        assert_eq!(job_art.width_mode, scry_core::CardWidthMode::Expand);
        assert_eq!(job_art.cards.len(), 1);
    }
}

#[cfg(feature = "iced")]
#[test]
fn rss_iced_offscreen_screenshot_and_private_tab_disk_suppression() {
    use scry_core::{
        CustomColors, DomainKeyCode, KeyPressInput, ScreenshotCaptureScope, ShellCommand,
    };
    use scry_iced::{
        BrowserShell, CustomColorsExt, PluginView, SharedPrivateBytes, ShellMessage,
        SidebarMessage, ViewRouter,
    };
    use scry_plugin_rss::iced_view::RssIcedView;

    let mut core = RssCore::new();
    let view = RssIcedView::new();
    let renderer = view
        .render_screenshot()
        .expect("RssIcedView should provide an OffscreenScreenshotRenderer");

    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let feed_url = "https://feeds.example.test/iced-shot.xml";
    let (feed, entries) = sample_entries(feed_url);

    let tab_id: TabId = 30;
    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = RssRoute::Feed {
            url: feed_url.to_string(),
        };
        sess.feed = Some(feed.clone());
        sess.entries = entries.clone();
    }

    let prepared_one = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            tab_id,
            ScreenshotCaptureScope::SelectedOrFocused,
            Some(820),
            CustomColors::default(),
        )
        .expect("prepare single card screenshot");

    let prepared_all = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            tab_id,
            ScreenshotCaptureScope::FullStream,
            Some(820),
            CustomColors::default(),
        )
        .expect("prepare full stream screenshot");

    let priv_bytes = SharedPrivateBytes::default();
    let fallback_pal = CustomColors::default().to_palette();
    let shot_one = renderer(prepared_one.payload.as_ref(), &priv_bytes, fallback_pal)
        .expect("render single RSS card PNG");
    let shot_all = renderer(prepared_all.payload.as_ref(), &priv_bytes, fallback_pal)
        .expect("render full RSS stream PNG");

    assert!(shot_one.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(shot_all.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(shot_one.width > 0 && shot_one.height > 0);
    assert!(
        shot_all.height > shot_one.height,
        "full stream ({}) should be taller than single card ({})",
        shot_all.height,
        shot_one.height
    );

    // Article route render
    let art_tab: TabId = 31;
    {
        let sess = tabs.entry_or_default(art_tab, false);
        sess.route = RssRoute::Article {
            feed_url: feed_url.to_string(),
            entry_id: entries[0].entry_id.clone(),
        };
        sess.feed = Some(feed.clone());
        sess.entries = vec![entries[0].clone()];
    }
    let prepared_art = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(art_tab),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(art_tab), &[]),
                media: &mut media,
            },
            art_tab,
            ScreenshotCaptureScope::SelectedOrFocused,
            Some(820),
            CustomColors::default(),
        )
        .expect("prepare article screenshot");
    let shot_art = renderer(prepared_art.payload.as_ref(), &priv_bytes, fallback_pal)
        .expect("render article PNG");
    assert!(shot_art.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(shot_art.width > 0 && shot_art.height > 0);

    // PrivateTab disk suppression via BrowserShell
    let sandbox = TestSandbox::new("rss-iced-private-shot");
    let profile = scry_iced::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let mut router = ViewRouter::new();
    router.register_plugin(RssCore::new());
    let (mut shell, _) = BrowserShell::new(profile, router);

    let open_url = |shell: &mut BrowserShell, url: &str| -> TabId {
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            url.to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("active tab id")
    };
    let count_pngs = |dir: &std::path::Path| -> usize {
        std::fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("png"))
            .count()
    };

    let shots_dir = shell.settings_mut().effective_screenshots_directory();

    let pub_tab = open_url(&mut shell, &format!("rss:{feed_url}"));
    let _ = shell.send_plugin_message::<RssCore>(
        RSS_PLUGIN_ID,
        RssMessage::FeedFetched {
            tab_id: pub_tab,
            route: RssRoute::Feed {
                url: feed_url.to_string(),
            },
            result: Box::new(Ok((feed.clone(), entries.clone()))),
        },
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("P", DomainKeyCode::KeyP).with_shift(),
        is_input_focused: false,
    });
    assert!(shell.wait_for_pending_screenshots(std::time::Duration::from_secs(10)));
    assert_eq!(
        count_pngs(&shots_dir),
        1,
        "public RSS tab screenshot should save 1 PNG to disk"
    );

    // Now open a PrivateTab and trigger screenshot: disk count must remain 1!
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateTab));
    let priv_tab = open_url(&mut shell, &format!("rss:{feed_url}"));
    let _ = shell.send_plugin_message::<RssCore>(
        RSS_PLUGIN_ID,
        RssMessage::FeedFetched {
            tab_id: priv_tab,
            route: RssRoute::Feed {
                url: feed_url.to_string(),
            },
            result: Box::new(Ok((feed, entries))),
        },
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("P", DomainKeyCode::KeyP).with_shift(),
        is_input_focused: false,
    });
    assert!(shell.wait_for_pending_screenshots(std::time::Duration::from_secs(10)));
    assert_eq!(
        count_pngs(&shots_dir),
        1,
        "PrivateTab RSS screenshot must NOT write a PNG to disk"
    );
}

#[cfg(feature = "egui")]
#[test]
fn rss_egui_offscreen_screenshot_and_selection_ui() {
    use scry_core::{CustomColors, ScreenshotCaptureScope};
    use scry_egui::PluginView;
    use scry_plugin_rss::egui_view::RssEguiView;
    use scry_runtime::SharedPrivateBytes;

    let mut core = RssCore::new();
    let view = RssEguiView::new();
    let renderer = view
        .render_screenshot()
        .expect("RssEguiView should provide an OffscreenScreenshotRenderer");

    let mut tabs: PluginTabStore<RssTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let feed_url = "https://feeds.example.test/egui-shot.xml";
    let (feed, entries) = sample_entries(feed_url);

    let tab_id: TabId = 40;
    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = RssRoute::Feed {
            url: feed_url.to_string(),
        };
        sess.feed = Some(feed.clone());
        sess.entries = entries.clone();
    }

    let prepared_one = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            tab_id,
            ScreenshotCaptureScope::SelectedOrFocused,
            Some(820),
            CustomColors::default(),
        )
        .expect("prepare single card screenshot");

    let prepared_all = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..PluginUpdateContext::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&workspace, RSS_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            tab_id,
            ScreenshotCaptureScope::FullStream,
            Some(820),
            CustomColors::default(),
        )
        .expect("prepare full stream screenshot");

    let priv_bytes = SharedPrivateBytes::default();
    match renderer(prepared_one.payload.as_ref(), &priv_bytes) {
        Ok(shot_one) => {
            assert!(shot_one.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(shot_one.width > 0 && shot_one.height > 0);
            let shot_all = renderer(prepared_all.payload.as_ref(), &priv_bytes)
                .expect("render full RSS stream PNG via egui");
            assert!(shot_all.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(
                shot_all.height > shot_one.height,
                "egui full stream ({}) should be taller than single card ({})",
                shot_all.height,
                shot_one.height
            );
        }
        Err(msg) => {
            let lower = msg.to_ascii_lowercase();
            assert!(
                lower.contains("wgpu") || lower.contains("adapter") || lower.contains("gpu"),
                "unexpected egui offscreen screenshot error: {msg}"
            );
        }
    }
}

#[tokio::test]
async fn rss_cli_screenshot_and_top_level_dispatch() {
    #[cfg(any(feature = "iced", feature = "egui"))]
    use scry_runtime::RuntimeCliOutcome;
    use scry_runtime::resolve_and_dispatch_cli;

    let core = RssCore::new();
    assert!(
        core.cli_subcommands().iter().any(|c| c.name == "screenshot"),
        "RssCore::cli_subcommands() must expose 'screenshot'"
    );

    let base_url = spawn_loopback_rss_server().await;
    let feed_url = format!("{base_url}/rss.xml");
    let sandbox = TestSandbox::new("rss-cli-screenshot");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let mut router = RuntimeRouter::new();
    router.register_plugin(RssCore::new());

    let out_png = sandbox.root().join("rss_top_level.png");
    let raw_args = vec![
        "screenshot".to_string(),
        format!("rss:{feed_url}"),
        "--width".to_string(),
        "800".to_string(),
        "-o".to_string(),
        out_png.display().to_string(),
    ];

    let res = tokio::task::spawn_blocking(move || {
        resolve_and_dispatch_cli(&router, profile, &raw_args)
    })
    .await
    .expect("spawn_blocking join");

    #[cfg(feature = "iced")]
    {
        assert!(
            matches!(res, Ok(RuntimeCliOutcome::SubcommandExecuted)),
            "expected top-level `scry screenshot <rss-url>` to succeed under iced, got: {res:?}"
        );
        let bytes = std::fs::read(&out_png).expect("read rendered PNG");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        // Also test `scry rss screenshot` on an Article route
        let art_png = sandbox.root().join("rss_article.png");
        let article_uri = RssRoute::Article {
            feed_url: feed_url.clone(),
            entry_id: "rss-item-1".to_string(),
        }
        .canonical_url();
        let profile2 = ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
        let mut router2 = RuntimeRouter::new();
        router2.register_plugin(RssCore::new());
        let art_args = vec![
            "rss".to_string(),
            "screenshot".to_string(),
            article_uri,
            "-o".to_string(),
            art_png.display().to_string(),
        ];
        let art_res = tokio::task::spawn_blocking(move || {
            resolve_and_dispatch_cli(&router2, profile2, &art_args)
        })
        .await
        .expect("spawn_blocking join");
        assert!(
            matches!(art_res, Ok(RuntimeCliOutcome::SubcommandExecuted)),
            "expected `scry rss screenshot <article-uri>` to succeed, got: {art_res:?}"
        );
        let art_bytes = std::fs::read(&art_png).expect("read article PNG");
        assert!(art_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[cfg(all(feature = "egui", not(feature = "iced")))]
    {
        match res {
            Ok(RuntimeCliOutcome::SubcommandExecuted) => {
                let bytes = std::fs::read(&out_png).expect("read egui rendered PNG");
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
            Err((1, ref msg)) if msg.is_empty() => {
                // Expected when `scry-egui` is compiled without `wgpu` or no GPU adapter exists.
                assert!(!out_png.exists());
            }
            other => panic!("unexpected egui-only CLI screenshot outcome: {other:?}"),
        }
    }

    #[cfg(not(any(feature = "iced", feature = "egui")))]
    {
        assert!(
            matches!(res, Err((1, ref msg)) if msg.is_empty()),
            "expected plugin capability diagnostic Err((1, \"\")) without UI renderer features, got: {res:?}"
        );
        assert!(!out_png.exists());
    }
}

#[test]
fn rss_tab_restored_undo_close_emits_scroll_to_y() {
    use scry_core::{ShellTabKind, TabTree, WindowGeometry};
    use scry_runtime::{
        MediaStore, PluginEvent, PluginRoute, PluginUpdateContext, RuntimeRouter, RuntimeWindowId,
        ScrollIntent, ScrollOp, ShellWorkspace, StreamScrollerKind,
    };

    let mut router = RuntimeRouter::new();
    router.register_plugin(RssCore::new());

    let typed_route = RssRoute::Feed {
        url: "https://example.org/feed.xml".to_string(),
    };
    let route = PluginRoute::from_typed(
        RSS_PLUGIN_ID,
        scry_runtime::PluginRouteMeta {
            canonical_uri: Some(typed_route.canonical_url()),
            default_title: typed_route.default_title(),
            icon: String::new(),
            display_type: "Feed".to_string(),
        },
        &typed_route,
    )
    .expect("encode rss route");

    let mut tree = TabTree::new();
    let tab_id = tree.add_tab(
        None,
        "Example Feed".to_string(),
        ShellTabKind::View(route.clone()),
    );
    let (ws, _) =
        ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, WindowGeometry::default());

    {
        let sess = router
            .plugin_tabs_mut::<RssCore>(RSS_PLUGIN_ID)
            .expect("rss tabs")
            .entry_or_default(tab_id, false);
        sess.route = typed_route;
        sess.entries = vec![RssEntry {
            key: 1,
            feed_url: "https://example.org/feed.xml".to_string(),
            entry_id: "entry-1".to_string(),
            title: "First Entry".to_string(),
            link: Some("https://example.org/1".to_string()),
            author: Some("Author".to_string()),
            published_ts: Some(1_700_000_000),
            summary: "Summary text".to_string(),
            content_text: "Body text".to_string(),
            media_url: None,
            is_read: false,
        }];
        sess.stream.scroll_y = 345.0;
    }

    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..PluginUpdateContext::default()
    };

    // 1. TabActivated restores scroll_y = 345.0 via PluginCore::tab_scroll_restore
    let out_act = router.dispatch_event(
        &ws,
        RSS_PLUGIN_ID,
        ctx,
        &mut media,
        PluginEvent::TabActivated {
            tab_id,
            route: route.clone(),
            is_private: false,
        },
    );
    assert_eq!(
        out_act.scroll_intents,
        vec![ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::ScrollToY(345.0),
        }]
    );

    // 2. Stash (close) then TabRestored (undo-close) automatically restores scroll_y = 345.0
    router
        .plugin_tabs_mut::<RssCore>(RSS_PLUGIN_ID)
        .expect("rss tabs")
        .stash_tab(tab_id, false);
    let out_rest = router.dispatch_event(
        &ws,
        RSS_PLUGIN_ID,
        ctx,
        &mut media,
        PluginEvent::TabRestored {
            tab_id,
            route: route.clone(),
            is_private: false,
        },
    );
    assert_eq!(
        out_rest.scroll_intents,
        vec![ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::ScrollToY(345.0),
        }]
    );
}
