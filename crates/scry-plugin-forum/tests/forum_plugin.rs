//! End-to-end integration tests for `ForumPlugin` (`crates/scry-plugin-forum`).
//!
//! Uses only local `127.0.0.1:0` loopback mock HTTP servers and `scry_core::TestSandbox`
//! (zero live network access, zero writes to user profile directories).

use std::collections::HashSet;
use std::sync::Arc;

use scry_core::{
    ArchiveSettings, CardLayoutSettings, CardWidthMode, CustomColors, RetentionPolicy,
    TestSandbox, TimestampDisplayMode,
};
use scry_plugin_forum::core::card_spec::{
    NESTED_CARD_PADDING, ROOT_CARD_PADDING, resolve_forum_nested_tree_widths,
};
use scry_plugin_forum::core::{ForumCore, ForumMessage, ForumScreenshotJob, ForumTabSession};
use scry_plugin_forum::engine::{ForumClient, ForumFetchError, ProbedForumSite};
use scry_plugin_forum::model::forum::ForumThreadState;
use scry_plugin_forum::model::route::ForumRoute;
use scry_plugin_forum::model::settings::ForumSettings;
use scry_plugin_forum::model::site::{ForumEngineKind, ForumRoutePrefixes, ForumSite};
use scry_plugin_forum::store::ForumStore;
use scry_plugin_sdk::plugin::{PluginCore, PluginEvent, PluginStateRef, PluginUpdateContext};
use scry_plugin_sdk::rate_limiter::{EndpointRateLimiter, RequestPriority};
use scry_plugin_sdk::{AgentFetchOptions, AgentSearchOptions, AgentSearchScope, SharedCookieStore};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mock_xenforo_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback mock xenforo server");
    let addr = listener.local_addr().expect("local_addr");
    let base_url = format!("http://{addr}/community");

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");

                let (status_line, extra_headers, body) = if path.starts_with("/403-cloudflare") {
                    (
                        "HTTP/1.1 403 Forbidden",
                        "cf-mitigated: challenge\r\nContent-Type: text/html; charset=utf-8\r\n",
                        "<html><title>Just a moment...</title></html>",
                    )
                } else if path.starts_with("/403-bunny") {
                    (
                        "HTTP/1.1 403 Forbidden",
                        "cdn-challenge: true\r\nServer: BunnyCDN\r\nContent-Type: text/html\r\n",
                        "<html><body data-pow=\"abc\"></body></html>",
                    )
                } else if path.starts_with("/403-fastly") {
                    (
                        "HTTP/1.1 403 Forbidden",
                        "x-served-by: cache-bur-test\r\nContent-Type: text/plain\r\n",
                        "Forbidden",
                    )
                } else if path == "/community/" || path == "/community" {
                    (
                        "HTTP/1.1 200 OK",
                        "Content-Type: text/html; charset=utf-8\r\n",
                        r##"<!DOCTYPE html>
<html id="XF" data-xf="2.3" data-template="forum_list" data-cookie-prefix="xf_">
  <head><title>Mock VI-Control</title></head>
  <body>
    <div class="block block--category">
      <h2 class="block-header"><a href="/community/#general.1">Virtual Instruments</a></h2>
      <div class="block-body">
        <div class="node node--forum">
          <h3 class="node-title"><a href="/community/forums/sample-talk.32/">Sample Talk</a></h3>
          <div class="node-description">Orchestral libraries and mockups</div>
          <div class="node-stats">
            <dl class="pairs"><dt>Threads</dt><dd>4.2K</dd></dl>
            <dl class="pairs"><dt>Messages</dt><dd>98K</dd></dl>
          </div>
        </div>
      </div>
    </div>
  </body>
</html>"##,
                    )
                } else if path.starts_with("/community/forums/sample-talk.32/page-2") {
                    (
                        "HTTP/1.1 200 OK",
                        "Content-Type: text/html; charset=utf-8\r\n",
                        r##"<!DOCTYPE html>
<html id="XF" data-xf="2.3" data-template="forum_view">
  <body>
    <h1 class="p-title-value">Sample Talk</h1>
    <nav class="pageNav">
      <li class="pageNav-page"><a href="/community/forums/sample-talk.32/">1</a></li>
      <li class="pageNav-page"><a href="/community/forums/sample-talk.32/page-2">2</a></li>
    </nav>
    <div class="structItem structItem--thread" data-author="ComposerB">
      <div class="structItem-title">
        <a href="/community/threads/page-two-topic.177999/">Page Two Topic</a>
      </div>
      <div class="structItem-cell--meta">
        <dl class="pairs"><dt>Replies</dt><dd>12</dd></dl>
        <dl class="pairs"><dt>Views</dt><dd>340</dd></dl>
      </div>
    </div>
  </body>
</html>"##,
                    )
                } else if path.starts_with("/community/forums/sample-talk.32")
                    || path.starts_with("/community/whats-new/posts")
                {
                    (
                        "HTTP/1.1 200 OK",
                        "Content-Type: text/html; charset=utf-8\r\n",
                        r##"<!DOCTYPE html>
<html id="XF" data-xf="2.3" data-template="forum_view">
  <body>
    <h1 class="p-title-value">Sample Talk</h1>
    <nav class="pageNav">
      <li class="pageNav-page"><a href="/community/forums/sample-talk.32/">1</a></li>
      <li class="pageNav-page"><a href="/community/forums/sample-talk.32/page-2">2</a></li>
    </nav>
    <div class="structItem structItem--thread is-sticky" data-author="Alice">
      <div class="structItem-title">
        <a class="labelLink" href="#"><span class="label">Review</span></a>
        <a href="/community/threads/vienna-performer.177502/">Vienna Performer Impressions</a>
      </div>
      <div class="structItem-cell--meta">
        <dl class="pairs"><dt>Replies</dt><dd>1.5K</dd></dl>
        <dl class="pairs"><dt>Views</dt><dd>42K</dd></dl>
      </div>
    </div>
  </body>
</html>"##,
                    )
                } else if path.starts_with("/community/threads/vienna-performer.177502/page-2") {
                    (
                        "HTTP/1.1 200 OK",
                        "Content-Type: text/html; charset=utf-8\r\n",
                        r##"<!DOCTYPE html>
<html id="XF" data-xf="2.3" data-template="thread_view">
  <body>
    <h1 class="p-title-value"><span class="label">Review</span>Vienna Performer Impressions</h1>
    <nav class="pageNav">
      <li class="pageNav-page"><a href="?page=1">1</a></li>
      <li class="pageNav-page"><a href="?page=2">2</a></li>
    </nav>
    <article class="message" data-content="post-5003" data-author="Charlie">
      <header class="message-attribution">
        <div class="message-attribution-main"><time data-time="1700000300"></time></div>
        <ul class="message-attribution-opposite"><li><a href="#post-5003">#3</a></li></ul>
      </header>
      <div class="message-body"><div class="bbWrapper">
        <blockquote class="bbCodeBlock bbCodeBlock--quote" data-quote="Bob" data-source="post:5002">
          <div class="bbCodeBlock-expandContent">Totally agree</div>
        </blockquote>
        Page 2 reply referencing Bob on page 1!
      </div></div>
    </article>
  </body>
</html>"##,
                    )
                } else if path.starts_with("/community/threads/vienna-performer.177502") {
                    (
                        "HTTP/1.1 200 OK",
                        "Content-Type: text/html; charset=utf-8\r\n",
                        r##"<!DOCTYPE html>
<html id="XF" data-xf="2.3" data-template="thread_view">
  <body>
    <ul class="p-breadcrumbs">
      <li><a href="/community/forums/sample-talk.32/">Sample Talk</a></li>
    </ul>
    <h1 class="p-title-value"><span class="label">Review</span>Vienna Performer Impressions</h1>
    <nav class="pageNav">
      <li class="pageNav-page"><a href="?page=1">1</a></li>
      <li class="pageNav-page"><a href="?page=2">2</a></li>
    </nav>
    <article class="message" data-content="post-5001" data-author="Alice">
      <header class="message-attribution">
        <div class="message-attribution-main"><time data-time="1700000100"></time></div>
        <ul class="message-attribution-opposite"><li><a href="#post-5001">#1</a></li></ul>
      </header>
      <div class="message-body"><div class="bbWrapper">
        Initial impressions with code:
        <pre><code>let tempo_bpm = 120; // wide monospace line should not wrap prematurely</code></pre>
        <div class="bbCodeSpoiler">
          <button><span class="bbCodeSpoiler-button-title">Patch List</span></button>
          <div class="bbCodeSpoiler-content">Solo Violin, Cello, Horn</div>
        </div>
        <img src="/community/attachments/score.png" alt="score.png" />
        <iframe src="https://soundcloud.com/player/?url=demo"></iframe>
      </div></div>
    </article>
    <article class="message" data-content="post-5002" data-author="Bob">
      <header class="message-attribution">
        <div class="message-attribution-main"><time data-time="1700000200"></time></div>
        <ul class="message-attribution-opposite"><li><a href="#post-5002">#2</a></li></ul>
      </header>
      <div class="message-body"><div class="bbWrapper">
        <blockquote class="bbCodeBlock bbCodeBlock--quote" data-quote="Alice" data-source="post:5001">
          <div class="bbCodeBlock-expandContent">Initial impressions</div>
        </blockquote>
        Totally agree — this reply is much wider than a tiny parent post for bottom-up Tight width testing.
      </div></div>
    </article>
  </body>
</html>"##,
                    )
                } else {
                    (
                        "HTTP/1.1 404 Not Found",
                        "Content-Type: text/plain\r\n",
                        "Not Found",
                    )
                };

                let resp = format!(
                    "{status_line}\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    (base_url, handle)
}

fn mock_site(base_url: &str) -> ForumSite {
    ForumSite {
        site_id: "mock-xf".to_string(),
        name: "Mock XenForo".to_string(),
        base_url: base_url.to_string(),
        engine: ForumEngineKind::XenForo2,
        cookie_prefix: "xf_".to_string(),
        route_prefixes: ForumRoutePrefixes::default(),
        enabled: true,
        is_builtin: false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn xenforo2_full_protocol_multi_page_quotes_cdn_403_and_probe_url() {
    let (base_url, _server) = spawn_mock_xenforo_server().await;
    let site = mock_site(&base_url);
    let client = ForumClient::new(
        Arc::new(EndpointRateLimiter::default()),
        SharedCookieStore::in_memory(),
        false,
    );

    // 1. Site index
    let idx = client
        .fetch_site_index(&site, false)
        .await
        .expect("fetch_site_index");
    assert_eq!(idx.site_title, "Mock VI-Control");
    assert_eq!(idx.categories.len(), 1);
    assert_eq!(idx.categories[0].subforums[0].id, Some(32));
    assert_eq!(idx.categories[0].subforums[0].thread_count, Some(4200));

    // 2. Subforum listing + page 2
    let list_p1 = client
        .fetch_subforum(&site, Some(32), "sample-talk", 1, false)
        .await
        .expect("fetch_subforum p1");
    assert_eq!(list_p1.total_pages, 2);
    assert_eq!(list_p1.threads.len(), 1);
    assert!(list_p1.threads[0].is_sticky);
    assert_eq!(list_p1.threads[0].prefix.as_deref(), Some("Review"));
    assert_eq!(list_p1.threads[0].reply_count, 1500);

    let list_p2 = client
        .fetch_subforum(&site, Some(32), "sample-talk", 2, false)
        .await
        .expect("fetch_subforum p2");
    assert_eq!(list_p2.threads[0].thread_id, 177999);

    // 3. Multi-page thread + cross-page quote reply graph
    let tp1 = client
        .fetch_thread_page(
            &site,
            177502,
            "vienna-performer",
            1,
            false,
            RequestPriority::Interactive,
        )
        .await
        .expect("thread p1");
    let tp2 = client
        .fetch_thread_page(
            &site,
            177502,
            "vienna-performer",
            2,
            false,
            RequestPriority::Interactive,
        )
        .await
        .expect("thread p2");

    let mut thread = ForumThreadState::from_page(tp1);
    assert!(thread.has_next_page());
    thread.merge_page(tp2);
    assert!(!thread.has_next_page());
    assert_eq!(thread.post_count(), 3);

    let graph = thread.build_reply_graph();
    assert_eq!(graph.replies_for(5001), &[5002]);
    assert_eq!(graph.replies_for(5002), &[5003]);

    // 4. Probe unregistered URL auto-detection
    let probed = client
        .probe_unregistered_url(&format!("{base_url}/"), false)
        .await
        .expect("probe_unregistered_url");
    assert_eq!(probed.site.name, "Mock VI-Control");
    assert_eq!(probed.site.cookie_prefix, "xf_");

    // 5. All 3 CDN 403 gates classify as AuthOrChallengeRequired (Cloudflare, Bunny Shield, Fastly)
    let origin = base_url.trim_end_matches("/community");
    for (path, expected_substr) in [
        ("/403-cloudflare", "Cloudflare"),
        ("/403-bunny", "Bunny Shield"),
        ("/403-fastly", "WAF"),
    ] {
        let err = client
            .fetch_html("mock-xf", &format!("{origin}{path}"), false, RequestPriority::Interactive)
            .await
            .expect_err("expected 403 challenge");
        match err {
            ForumFetchError::AuthOrChallengeRequired { status, detail, .. } => {
                assert_eq!(status, 403);
                assert!(
                    detail.contains(expected_substr),
                    "expected '{expected_substr}' in '{detail}'"
                );
            }
            other => panic!("expected AuthOrChallengeRequired, got {other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quote_backlink_recursive_nesting_keybinds_and_tight_width() {
    let (base_url, _server) = spawn_mock_xenforo_server().await;
    let site = mock_site(&base_url);
    let client = ForumClient::new(
        Arc::new(EndpointRateLimiter::default()),
        SharedCookieStore::in_memory(),
        false,
    );
    let tp1 = client
        .fetch_thread_page(
            &site,
            177502,
            "vienna-performer",
            1,
            false,
            RequestPriority::Interactive,
        )
        .await
        .expect("p1");
    let tp2 = client
        .fetch_thread_page(
            &site,
            177502,
            "vienna-performer",
            2,
            false,
            RequestPriority::Interactive,
        )
        .await
        .expect("p2");

    let mut thread = ForumThreadState::from_page(tp1);
    thread.merge_page(tp2);

    let mut settings = ForumSettings::default();
    settings.site_registry.sites.push(site);
    let layout = CardLayoutSettings {
        card_width_mode: CardWidthMode::Tight,
        max_card_width: 820,
        ..CardLayoutSettings::default()
    };

    let mut sess = ForumTabSession::new(
        ForumRoute::Thread {
            site_id: "mock-xf".into(),
            thread_id: 177502,
            slug: "vienna-performer".into(),
            page: 1,
            focus_post_id: None,
        },
        &settings,
    );
    sess.thread = Some(thread);

    // Expand full local subtree on post 5001 (5001 -> 5002 -> 5003)
    assert!(sess.expand_full_flat_subtree_at_path(vec![5001]));

    let tree = sess.project_thread_tree(&settings, layout, TimestampDisplayMode::Relative);
    assert_eq!(tree.len(), 3, "3 top-level chronological posts");
    // Post 5001 nests 5002 inside its children, and 5002 nests 5003!
    assert_eq!(tree[0].spec.post_id, Some(5001));
    assert_eq!(tree[0].children.len(), 1);
    assert_eq!(tree[0].children[0].spec.post_id, Some(5002));
    assert_eq!(tree[0].children[0].children.len(), 1);
    assert_eq!(tree[0].children[0].children[0].spec.post_id, Some(5003));

    // Bottom-up Tight width resolution respects monospace code block & nested children
    let root_oh = scry_core::nested_card_rail_overhead(
        ROOT_CARD_PADDING,
        scry_core::NESTED_CARD_RAIL_INDENT_PX,
    );
    let nested_oh = scry_core::nested_card_rail_overhead(
        NESTED_CARD_PADDING,
        scry_core::NESTED_CARD_RAIL_INDENT_PX,
    );
    let wt = resolve_forum_nested_tree_widths(&tree[0], 1200.0, 6, root_oh, nested_oh, &|spec, pad, avail| {
        let u_spec = spec.to_universal_card_spec(1.0, pad, false);
        scry_core::compute_universal_card_width(&u_spec, avail, spec.max_width_px as f32, None)
    });
    assert!(
        wt.outer_width >= wt.children[0].outer_width + root_oh - 1.0,
        "Parent outer width ({}) must wrap nested child ({}) + rail overhead ({root_oh})",
        wt.outer_width,
        wt.children[0].outer_width
    );

    // Verify monospace code block on post 5001 reserved enough width for the 70-char code line
    let mono_w = tree[0].spec.tight_width_px(1200.0, 1.0);
    assert!(
        mono_w >= 550.0,
        "Post with 70-char monospace code line should reserve >= 550px, got {mono_w}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_tier_sqlite_store_retention_policies_and_private_tab_isolation() {
    let sandbox = TestSandbox::new("forum_store_retention");
    let store = ForumStore::new(sandbox.root());
    let (base_url, _server) = spawn_mock_xenforo_server().await;
    let site = mock_site(&base_url);
    let client = ForumClient::new(
        Arc::new(EndpointRateLimiter::default()),
        SharedCookieStore::in_memory(),
        false,
    );

    let tp = client
        .fetch_thread_page(
            &site,
            177502,
            "vienna-performer",
            1,
            false,
            RequestPriority::Interactive,
        )
        .await
        .expect("fetch thread");
    let thread = ForumThreadState::from_page(tp);

    // 1. ArchivedOnly skips rolling writes without creating forum_store.sqlite
    let archived_only = ArchiveSettings {
        retention_policy: RetentionPolicy::ArchivedOnly,
        ..ArchiveSettings::default()
    };
    store
        .save_thread(&thread, &site.thread_url("vienna-performer", 177502, 1, None), false, &archived_only)
        .expect("save under ArchivedOnly");
    assert!(
        !store.db_path().exists(),
        "ArchivedOnly must not create forum_store.sqlite for unarchived visits"
    );

    // 2. Explicit archive creates DB and survives clear_rolling_cache
    store
        .save_thread(&thread, &site.thread_url("vienna-performer", 177502, 1, None), true, &archived_only)
        .expect("explicit archive");
    assert!(store.db_path().exists());
    assert!(store.is_thread_archived("mock-xf", 177502).expect("check"));

    let rolling_cfg = ArchiveSettings::default();
    let idx = client.fetch_site_index(&site, false).await.expect("index");
    store
        .save_site_index("mock-xf", &idx, &rolling_cfg)
        .expect("save rolling index");
    let cleared = store.clear_rolling_cache().expect("clear rolling");
    assert_eq!(cleared, 1);
    assert!(
        store.is_thread_archived("mock-xf", 177502).expect("still archived"),
        "clear_rolling_cache must preserve explicitly archived threads"
    );

    // 3. Search & list_archived_threads
    let hits = store.search_threads("Vienna", true, 10).expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].thread_id, 177502);
    let listed = store.list_archived_threads(10).expect("list");
    assert_eq!(listed.len(), 1);

    // 4. PrivateTab isolation via ForumCore
    let priv_sandbox = TestSandbox::new("forum_private_isolation");
    let mut core = ForumCore::new();
    let profile = scry_plugin_sdk::ShellProfile::sandboxed("scry", "scry", false, priv_sandbox.root());
    let ctx = profile.plugin_context("forum");
    let mut settings = ForumSettings::default();
    settings.site_registry.sites.push(site);
    let mut tabs = scry_core::PluginTabStore::default();
    let _ = core.init(&ctx, settings, &mut tabs);
    let mut ws = scry_plugin_sdk::ShellWorkspace::new();
    let route = ForumRoute::Thread {
        site_id: "mock-xf".into(),
        thread_id: 177502,
        slug: "vienna-performer".into(),
        page: 1,
        focus_post_id: None,
    };
    let plugin_route =
        scry_plugin_sdk::PluginRoute::from_typed("forum", core.route_meta(&route), &route)
            .expect("encode route");
    let mut tree = scry_core::TabTree::new_private_window();
    let tab_id = tree.add_tab(
        None,
        "Mock Forum Thread".to_string(),
        scry_core::ShellTabKind::View(plugin_route),
    );
    let _ = ws.open_window(
        scry_plugin_sdk::RuntimeWindowId(1),
        tree,
        scry_core::WindowGeometry::default(),
        true,
    );
    let mut media = scry_plugin_sdk::MediaStore::default();
    let topo = scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]);
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: topo,
        media: &mut media,
    };
    let uctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        is_private: true,
        current_window: None,
        window_size: scry_core::Size2D::new(1200.0, 800.0),
        modifiers: scry_core::KeyModifiers::EMPTY,
        ..Default::default()
    };
    let _ = core.on_event(
        uctx,
        state,
        PluginEvent::TabActivated {
            tab_id,
            route,
            is_private: true,
        },
    );
    assert!(
        !core.store().db_path().exists(),
        "PrivateTab must never create or write forum_store.sqlite"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_bridge_and_dual_frontend_offscreen_screenshots() {
    let sandbox = TestSandbox::new("forum_agent_and_shots");
    let (base_url, _server) = spawn_mock_xenforo_server().await;
    let site = mock_site(&base_url);
    let mut settings = ForumSettings::default();
    settings.site_registry.sites.push(site.clone());

    let profile = scry_plugin_sdk::ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let ctx = profile.plugin_context("forum");
    std::fs::create_dir_all(ctx.config_file.parent().expect("parent")).expect("mkdir");
    std::fs::write(
        &ctx.config_file,
        serde_json::to_string_pretty(&settings).expect("json"),
    )
    .expect("write config");

    let mut core = ForumCore::new();
    let mut tabs = scry_core::PluginTabStore::default();
    let _ = core.init(&ctx, settings.clone(), &mut tabs);
    let ops = core.agent_ops().expect("agent_ops");

    let thread_url = site.thread_url("vienna-performer", 177502, 1, None);
    let doc = ops
        .agent_fetch(&ctx, &thread_url, &AgentFetchOptions::default())
        .expect("agent_fetch");
    assert_eq!(doc.route_kind, "thread");
    assert_eq!(doc.items.len(), 2);

    let archived = ops
        .agent_archive_thread(&ctx, &thread_url)
        .expect("agent_archive_thread");
    assert_eq!(archived.thread_id, "177502");

    let search_hits = ops
        .agent_search(
            &ctx,
            &AgentSearchOptions {
                query: "Vienna".to_string(),
                scope: AgentSearchScope::Archive,
                limit: 10,
                plugin: None,
                target: None,
            },
        )
        .expect("agent_search");
    assert_eq!(search_hits.len(), 1);

    // Prepare a ForumScreenshotJob with recursively nested replies
    let client = ForumClient::new(
        Arc::new(EndpointRateLimiter::default()),
        SharedCookieStore::in_memory(),
        false,
    );
    let tp1 = client
        .fetch_thread_page(
            &site,
            177502,
            "vienna-performer",
            1,
            false,
            RequestPriority::Interactive,
        )
        .await
        .expect("tp1");
    let mut sess = ForumTabSession::new(
        ForumRoute::Thread {
            site_id: "mock-xf".into(),
            thread_id: 177502,
            slug: "vienna-performer".into(),
            page: 1,
            focus_post_id: None,
        },
        &settings,
    );
    sess.thread = Some(ForumThreadState::from_page(tp1));
    sess.toggle_flat_replies_at_path(vec![5001]);

    let layout = CardLayoutSettings::default();
    let cards: Vec<_> = sess
        .project_cards(&settings, layout, TimestampDisplayMode::Relative)
        .into_iter()
        .map(|(_, s)| s)
        .collect();
    assert_eq!(cards.len(), 3, "post 5001 + inline nested 5002 + chronological 5002");

    // Verify CatalogGrid tile projection on Subforum listing
    let list_p1 = client
        .fetch_subforum(&site, Some(32), "sample-talk", 1, false)
        .await
        .expect("listing");
    let mut list_sess = ForumTabSession::new(
        ForumRoute::Subforum {
            site_id: "mock-xf".into(),
            subforum_id: Some(32),
            slug: "sample-talk".into(),
            page: 1,
        },
        &settings,
    );
    list_sess.listing = Some(list_p1);
    let empty = HashSet::new();
    let tiles = list_sess.project_catalog_tiles(&settings, TimestampDisplayMode::Relative, &empty);
    assert_eq!(tiles.len(), 1);
    assert!(tiles[0].1.title_normal_weight);

    let job = ForumScreenshotJob {
        tab_id: 1,
        captured_cards: cards,
        expanded_media_urls: std::collections::HashSet::new(),
        settings,
        global_card_layout: layout,
        render_width: 900.0,
        font_scale: 1.0,
        crop_to_content_width: true,
        effective_theme: CustomColors::default(),
    };

    #[cfg(feature = "iced")]
    {
        let shot = scry_plugin_forum::iced_view::render_forum_screenshot_job(&job)
            .expect("iced forum screenshot");
        assert!(shot.width > 0 && shot.height > 0);
        assert!(shot.png_bytes.starts_with(b"\x89PNG"));
    }

    #[cfg(feature = "egui")]
    {
        match scry_plugin_forum::egui_view::render_forum_screenshot_job(&job) {
            Ok(shot) => {
                assert!(shot.width > 0 && shot.height > 0);
                assert!(shot.png_bytes.starts_with(b"\x89PNG"));
            }
            Err(e) if e.contains("requires Cargo feature `wgpu`") => {
                // Standalone `-p scry-plugin-forum --all-features` doesn't enable scry-egui/wgpu;
                // workspace `--all-features` exercises real wgpu PNG rendering.
            }
            Err(e) => panic!("unexpected egui forum screenshot error: {e}"),
        }
    }
}

#[test]
fn idless_subforums_path_post_permalinks_and_op_badge_on_page_2() {
    let mut reg = scry_plugin_forum::model::site::ForumSiteRegistry::default();
    reg.sites.push(ForumSite {
        site_id: "xenforo".to_string(),
        name: "XenForo Community".to_string(),
        base_url: "https://xenforo.com/community".to_string(),
        engine: ForumEngineKind::XenForo2,
        cookie_prefix: "xfcf_".to_string(),
        route_prefixes: ForumRoutePrefixes::default(),
        enabled: true,
        is_builtin: false,
    });
    let xf = reg.by_id("xenforo").expect("xenforo site");

    // ID-less subforum URL portion (xenforo.com/community/forums/announcements/)
    let parsed_sf = ForumRoute::parse("https://xenforo.com/community/forums/announcements/", &reg)
        .expect("parse id-less subforum");
    assert_eq!(
        parsed_sf,
        ForumRoute::Subforum {
            site_id: "xenforo".into(),
            subforum_id: None,
            slug: "announcements".into(),
            page: 1,
        }
    );
    assert_eq!(
        xf.subforum_url("announcements", None, 2),
        "https://xenforo.com/community/forums/announcements/page-2"
    );

    // Path-based post permalink (/threads/slug.123/post-1801960)
    let parsed_post = ForumRoute::parse(
        "https://xenforo.com/community/threads/xf-2-3.222000/post-1801960",
        &reg,
    )
    .expect("parse path post permalink");
    assert_eq!(
        parsed_post,
        ForumRoute::Thread {
            site_id: "xenforo".into(),
            thread_id: 222000,
            slug: "xf-2-3".into(),
            page: 1,
            focus_post_id: Some(1801960),
        }
    );

    // OP badge propagation from page 1 to page 2+ posts by the same author
    let p1_html = r##"<html id="XF" data-xf="2.3"><body>
      <h1 class="p-title-value">Multi-page OP test</h1>
      <article class="message" data-content="post-101" data-author="Alice">
        <div class="message-body"><div class="bbWrapper">Opening post</div></div>
      </article>
    </body></html>"##;
    let p2_html = r##"<html id="XF" data-xf="2.3"><body>
      <h1 class="p-title-value">Multi-page OP test</h1>
      <article class="message" data-content="post-201" data-author="Bob">
        <div class="message-body"><div class="bbWrapper">Reply</div></div>
      </article>
      <article class="message" data-content="post-202" data-author="Alice">
        <div class="message-body"><div class="bbWrapper">OP follow-up on page 2</div></div>
      </article>
    </body></html>"##;
    let tp1 = scry_plugin_forum::engine::xenforo2::parse_thread_page(
        xf, p1_html, 999, "op-test", 1, 1000,
    );
    let tp2 = scry_plugin_forum::engine::xenforo2::parse_thread_page(
        xf, p2_html, 999, "op-test", 2, 1001,
    );
    let mut state = ForumThreadState::from_page(tp1);
    state.merge_page(tp2);
    let posts = state.all_posts();
    assert!(posts[0].is_op, "page 1 OP must be marked is_op");
    assert!(!posts[1].is_op, "non-OP Bob must not be marked is_op");
    assert!(
        posts[2].is_op,
        "page 2 post by OP Alice must be marked is_op after merge_page"
    );
}

#[test]
fn private_tab_probe_isolation_search_status_and_nested_keybinds() {
    let sandbox = TestSandbox::new("forum_probe_search_keybinds");
    let profile = scry_plugin_sdk::ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let ctx = profile.plugin_context("forum");
    let mut core = ForumCore::new();
    let mut tabs = scry_core::PluginTabStore::default();
    let _ = core.init(&ctx, ForumSettings::default(), &mut tabs);
    let initial_site_count = core.settings.site_registry.sites.len();

    let mut ws = scry_plugin_sdk::ShellWorkspace::new();
    let probe_route = ForumRoute::ProbeUrl {
        raw_url: "https://secret-audio.example/community/".to_string(),
    };
    let pr = scry_plugin_sdk::PluginRoute::from_typed(
        "forum",
        core.route_meta(&probe_route),
        &probe_route,
    )
    .expect("encode");
    let mut tree = scry_core::TabTree::new_private_window();
    let tab_id = tree.add_tab(None, "Private Probe".into(), scry_core::ShellTabKind::View(pr));
    let _ = ws.open_window(
        scry_plugin_sdk::RuntimeWindowId(1),
        tree,
        scry_core::WindowGeometry::default(),
        true,
    );
    tabs.insert(
        tab_id,
        ForumTabSession::new(probe_route, &core.settings),
        true,
    );

    let probed_site = ForumSite {
        site_id: "secret-audio".to_string(),
        name: "Secret Audio".to_string(),
        base_url: "https://secret-audio.example/community".to_string(),
        engine: ForumEngineKind::XenForo2,
        cookie_prefix: "xf_".to_string(),
        route_prefixes: ForumRoutePrefixes::default(),
        enabled: true,
        is_builtin: false,
    };
    let thread_html = r##"<html id="XF" data-xf="2.3"><body>
      <h1 class="p-title-value">Private Thread</h1>
      <article class="message" data-content="post-10" data-author="Alice">
        <div class="message-body"><div class="bbWrapper">Hello brass section <img src="/a.png" alt="brass"/></div></div>
      </article>
      <article class="message" data-content="post-11" data-author="Bob">
        <div class="message-body"><div class="bbWrapper">
          <blockquote class="bbCodeBlock bbCodeBlock--quote" data-quote="Alice" data-source="post:10">
            <div class="bbCodeBlock-expandContent">Hello</div>
          </blockquote>
          First reply with brass
        </div></div>
      </article>
      <article class="message" data-content="post-12" data-author="Charlie">
        <div class="message-body"><div class="bbWrapper">
          <blockquote class="bbCodeBlock bbCodeBlock--quote" data-quote="Alice" data-source="post:10">
            <div class="bbCodeBlock-expandContent">Hello</div>
          </blockquote>
          Second reply
        </div></div>
      </article>
    </body></html>"##;

    let mut media = scry_plugin_sdk::MediaStore::default();
    let uctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        is_private: true,
        current_window: None,
        window_size: scry_core::Size2D::new(1200.0, 800.0),
        modifiers: scry_core::KeyModifiers::EMPTY,
        ..Default::default()
    };

    // 1. PrivateTab ProbeCompleted must NOT persist to site_registry or set save_settings
    let topo = scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]);
    let out = core.update(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        ForumMessage::ProbeCompleted {
            tab_id,
            result: Ok(ProbedForumSite {
                site: probed_site,
                final_url: "https://secret-audio.example/community/threads/private.42/".to_string(),
                html: thread_html.to_string(),
            }),
        },
    );
    assert!(!out.save_settings, "PrivateTab probe must not save_settings");
    assert_eq!(
        core.settings.site_registry.sites.len(),
        initial_site_count,
        "PrivateTab probe must not mutate persistent site_registry"
    );
    assert!(
        tabs.get(tab_id).and_then(|s| s.probed_site.as_ref()).is_some(),
        "PrivateTab probe must keep ephemeral site on ForumTabSession"
    );

    // 2. In-page `/` search populates search_status and steps across matches
    let topo = scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]);
    let _ = core.on_event(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        PluginEvent::SearchQueryChanged {
            tab_id,
            query: "brass".to_string(),
        },
    );
    let snap = scry_plugin_sdk::plugin::PluginSnapshot {
        tabs: &tabs,
        topology: scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]),
        media: &media,
    };
    let status = core.search_status(tab_id, "brass", snap);
    assert_eq!(status.match_count, 2, "posts 10 and 11 contain 'brass'");
    assert_eq!(status.current_match_idx, Some(0));

    // 3. Keybind `OpenLightbox` on focused OP (with image) emits MediaLightboxRequest
    let topo = scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]);
    let lb_out = core.on_event(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::SharedStreamAction::OpenLightbox.as_action_id().to_string()),
    );
    assert!(
        lb_out.open_lightbox.is_some(),
        "open_lightbox keybind must emit MediaLightboxRequest when focused card has media"
    );

    // 4. Expand replies on post 10, step into child (`l`), then `NextNested` (`J`) to sibling 12
    let topo = scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]);
    let _ = core.on_event(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::SharedStreamAction::NestChild.as_action_id().to_string()),
    );
    assert_eq!(tabs.get(tab_id).expect("sess").stream.focused_idx, 1);

    let topo = scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]);
    let _ = core.on_event(
        uctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: topo,
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::SharedStreamAction::NextNested.as_action_id().to_string()),
    );
    assert_eq!(
        tabs.get(tab_id).expect("sess").stream.focused_idx,
        2,
        "next_nested must step from nested reply 11 to sibling nested reply 12"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cloudflare_clearance_sends_matching_imported_user_agent_and_cf_cookies() {
    let imported_ua = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36";

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback cf-ua mock");
    let addr = listener.local_addr().expect("local_addr");
    let base_url = format!("http://{addr}/community");
    let expected_ua = imported_ua.to_string();

    let _server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let ua_check = expected_ua.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let mut got_ua = String::new();
                let mut got_cookie = String::new();
                let mut has_title_case_ua = false;
                let mut has_title_case_accept = false;
                for line in req.lines() {
                    if line.starts_with("User-Agent:") {
                        has_title_case_ua = true;
                    }
                    if line.starts_with("Accept:") {
                        has_title_case_accept = true;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("user-agent") {
                            got_ua = v.trim().to_string();
                        } else if k.eq_ignore_ascii_case("cookie") {
                            got_cookie = v.trim().to_string();
                        }
                    }
                }
                let ok = has_title_case_ua
                    && has_title_case_accept
                    && got_ua == ua_check
                    && got_cookie.contains("cf_clearance=valid_token")
                    && got_cookie.contains("__cf_bm=bot_mgmt");
                let (status_line, extra_hdrs, body) = if ok {
                    (
                        "HTTP/1.1 200 OK",
                        "Content-Type: text/html; charset=utf-8\r\nSet-Cookie: xf_csrf=server_csrf; Path=/\r\n",
                        r##"<!DOCTYPE html><html id="XF" data-xf="2.3"><head><title>VI-Control</title></head><body></body></html>"##,
                    )
                } else {
                    (
                        "HTTP/1.1 403 Forbidden",
                        "cf-mitigated: challenge\r\nContent-Type: text/html\r\n",
                        "<html><title>Just a moment...</title></html>",
                    )
                };
                let resp = format!(
                    "{status_line}\r\n{extra_hdrs}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    // Build cookie store using build_forum_cookie_domains (exact production spec)
    let mut reg = scry_plugin_forum::model::site::ForumSiteRegistry::default();
    let site = ForumSite {
        site_id: "cf-mock".to_string(),
        name: "CF Mock".to_string(),
        base_url: base_url.clone(),
        engine: ForumEngineKind::XenForo2,
        cookie_prefix: "xf_".to_string(),
        route_prefixes: ForumRoutePrefixes::default(),
        enabled: true,
        is_builtin: false,
    };
    reg.sites.push(site.clone());
    let specs = scry_plugin_forum::core::build_forum_cookie_domains(&reg);
    let sandbox = TestSandbox::new("forum_cf_ua_match");
    let cookies = SharedCookieStore::load_from_path(
        sandbox.root().join("cookies.json"),
        "127.0.0.1",
        &specs,
    );

    // Simulate browser import providing cf_clearance + __cf_bm + browser User-Agent
    let raw_curl = format!(
        "curl '{base_url}/' -H 'User-Agent: {imported_ua}' -H 'Cookie: cf_clearance=valid_token; __cf_bm=bot_mgmt'"
    );
    let (imported, _batch) =
        cookies.import_from_str(&raw_curl, Some("127.0.0.1"), "cf_clearance", true);
    assert!(
        imported >= 2,
        "expected both cf_clearance and __cf_bm to be imported, got {imported}"
    );

    let client = ForumClient::new(
        Arc::new(EndpointRateLimiter::default()),
        cookies.clone(),
        true,
    );
    let idx = client
        .fetch_site_index(&site, false)
        .await
        .expect("fetch_site_index must succeed when imported UA + cf_clearance + __cf_bm match");
    assert_eq!(idx.site_title, "VI-Control");

    let cookie_hdr = cookies
        .cookie_header_for_url(&format!("{base_url}/"), false, true)
        .unwrap_or_default();
    assert!(
        cookie_hdr.contains("xf_csrf=server_csrf"),
        "expected Set-Cookie xf_csrf to be ingested into SharedCookieStore, got '{cookie_hdr}'"
    );
}

#[test]
fn catalog_grid_navigation_supports_linear_jk_and_vim_grid_hjkl_with_toggle() {
    let sandbox = TestSandbox::new("forum_catalog_nav");
    let profile = scry_plugin_sdk::ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let ctx = profile.plugin_context("forum");
    let mut core = ForumCore::new();
    let mut tabs = scry_core::PluginTabStore::default();
    let _ = core.init(&ctx, ForumSettings::default(), &mut tabs);

    let route = ForumRoute::Subforum {
        site_id: "vi-control".to_string(),
        subforum_id: Some(32),
        slug: "sample-talk".to_string(),
        page: 1,
    };
    let pr = scry_plugin_sdk::PluginRoute::from_typed("forum", core.route_meta(&route), &route)
        .expect("encode");
    let mut ws = scry_plugin_sdk::ShellWorkspace::new();
    let mut tree = scry_core::TabTree::new();
    let tab_id = tree.add_tab(None, "Sample Talk".into(), scry_core::ShellTabKind::View(pr));
    let _ = ws.open_window(
        scry_plugin_sdk::RuntimeWindowId(1),
        tree,
        scry_core::WindowGeometry::default(),
        false,
    );

    let mut sess = ForumTabSession::new(route, &core.settings);
    sess.listing_view_mode_override = Some(scry_core::ListingViewMode::Catalog);
    // Deliberately set viewport_width = 1100 without ever sending CatalogScrolled
    sess.stream.viewport_width = 1100.0;
    let threads = (1..=12)
        .map(|i| scry_plugin_forum::model::forum::ForumThreadSummary {
            thread_id: i,
            slug: format!("t-{i}"),
            title: format!("Thread {i}"),
            prefix: None,
            author: "Alice".to_string(),
            author_id: None,
            reply_count: i,
            view_count: 100,
            created_utc: 1700000000 + i,
            last_post_utc: 1700000000 + i,
            last_poster: None,
            is_sticky: false,
            is_locked: false,
            subforum_id: Some(32),
            subforum_title: Some("Sample Talk".to_string()),
            snippet: None,
        })
        .collect();
    sess.listing = Some(scry_plugin_forum::model::forum::ForumListingPage {
        site_id: "vi-control".to_string(),
        subforum_id: Some(32),
        title: "Sample Talk".to_string(),
        threads,
        current_page: 1,
        total_pages: 2,
        fetched_at_unix: 1700000000,
    });
    tabs.insert(tab_id, sess, false);

    let mut media = scry_plugin_sdk::MediaStore::default();
    let uctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        is_private: false,
        current_window: None,
        window_size: scry_core::Size2D::new(1100.0, 800.0),
        modifiers: scry_core::KeyModifiers::EMPTY,
        ..Default::default()
    };

    let mut dispatch_focus = |action: scry_core::SharedStreamAction| -> usize {
        let topo = scry_plugin_sdk::PluginTopology::new(&ws, "forum", Some(tab_id), &[]);
        let _ = core.on_event(
            uctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: topo,
                media: &mut media,
            },
            PluginEvent::KeybindAction(action.as_action_id().to_string()),
        );
        tabs.get(tab_id).expect("sess").stream.focused_idx
    };

    // 1. Default global CatalogNavigationMode::Linear -> j/k step sequentially by 1
    assert_eq!(
        dispatch_focus(scry_core::SharedStreamAction::Next),
        1,
        "Linear mode j must step 0 -> 1"
    );
    assert_eq!(
        dispatch_focus(scry_core::SharedStreamAction::Prev),
        0,
        "Linear mode k must step 1 -> 0"
    );

    // 2. Toggle to VimGrid (Alt+Shift+g) -> h/j/k/l navigate 2D using live column count
    let _ = dispatch_focus(scry_core::SharedStreamAction::ToggleCatalogNavigationMode);
    let expected_cols = scry_core::compute_uniform_grid_columns(
        (1100.0 - 2.0 * scry_core::GRID_VIEWPORT_PADDING).max(scry_core::CATALOG_CARD_OUTER_WIDTH),
        scry_core::CATALOG_CARD_OUTER_WIDTH,
        scry_core::GRID_CARD_GAP,
    );
    assert!(expected_cols >= 2);

    assert_eq!(
        dispatch_focus(scry_core::SharedStreamAction::NestChild),
        1,
        "VimGrid l must move right 0 -> 1"
    );
    assert_eq!(
        dispatch_focus(scry_core::SharedStreamAction::Next),
        1 + expected_cols,
        "VimGrid j must move down 1 row (1 -> 1 + cols)"
    );
    assert_eq!(
        dispatch_focus(scry_core::SharedStreamAction::NestParent),
        expected_cols,
        "VimGrid h must move left"
    );
    assert_eq!(
        dispatch_focus(scry_core::SharedStreamAction::Prev),
        0,
        "VimGrid k must move up 1 row back to 0"
    );
}
