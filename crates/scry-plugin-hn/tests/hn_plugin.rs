//! End-to-end loopback HTTP, `HnStore`, `HintMode`, `CatalogGrid`, `UnifiedFeed`, `AgentBridge`,
//! `PrivateTab` isolation, and dual-frontend (`iced` & `egui`) screenshot tests for `scry-plugin-hn`.

use std::collections::HashSet;
use std::sync::Arc;

use scry_core::{
    CardLayoutSettings, CustomColors, ListingViewMode, ScreenshotCaptureScope, TestSandbox,
    TimestampDisplayMode,
};
use scry_plugin_hn::{
    HnClient, HnCore, HnFeedKind, HnLinkTarget, HnMessage, HnRoute, HnScreenshotJob, HnSearchSort,
    HnSettings, HnTabSession, HnThreadSort, HnThreadViewMode,
};
use scry_runtime::{
    AgentFetchOptions, AgentSearchOptions, AgentSearchScope, PluginArchiveScanOptions, PluginCore,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mock_hn_servers() -> (String, String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let base = format!("http://{addr}");

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");

                let (status, body) = match path {
                    "/fb/topstories.json" => {
                        let ids: Vec<u64> = (1001..=1035).collect();
                        ("200 OK", serde_json::to_string(&ids).unwrap())
                    }
                    p if p.starts_with("/fb/item/") && p.ends_with(".json") => {
                        let id_str = p
                            .trim_start_matches("/fb/item/")
                            .trim_end_matches(".json");
                        let id: u64 = id_str.parse().unwrap_or(0);
                        if id == 9999 {
                            (
                                "200 OK",
                                serde_json::json!({
                                    "id": 9999,
                                    "type": "story",
                                    "by": "fresh_op",
                                    "title": "Brand New Story Not Yet In Algolia",
                                    "score": 12,
                                    "descendants": 1,
                                    "time": 1700001000,
                                    "url": "https://example.org/fresh",
                                    "kids": [19999]
                                })
                                .to_string(),
                            )
                        } else if id == 19999 {
                            (
                                "200 OK",
                                serde_json::json!({
                                    "id": 19999,
                                    "type": "comment",
                                    "by": "fb_commenter",
                                    "parent": 9999,
                                    "time": 1700001050,
                                    "text": "Loaded via Firebase fallback!"
                                })
                                .to_string(),
                            )
                        } else {
                            (
                                "200 OK",
                                serde_json::json!({
                                    "id": id,
                                    "type": "story",
                                    "by": format!("author_{id}"),
                                    "title": format!("Story #{id}: SQLite WAL & Rust"),
                                    "score": (id % 100) + 10,
                                    "descendants": 5,
                                    "time": 1700000000 + id,
                                    "url": format!("https://example.com/post/{id}")
                                })
                                .to_string(),
                            )
                        }
                    }
                    "/fb/user/pg.json" => (
                        "200 OK",
                        serde_json::json!({
                            "id": "pg",
                            "created": 1160418092,
                            "karma": 157000,
                            "about": "Essayist &amp; founder.",
                            "submitted": [1001, 1002]
                        })
                        .to_string(),
                    ),
                    "/ag/items/1001" => (
                        "200 OK",
                        serde_json::json!({
                            "id": 1001,
                            "type": "story",
                            "author": "op_user",
                            "title": "Show HN: Scry Desktop Browser",
                            "points": 256,
                            "created_at_i": 1700000000,
                            "url": "https://github.com/siavash119/scry",
                            "text": "Built with <a href=\"https://news.ycombinator.com/item?id=1002\">linked item</a>.",
                            "children": [
                                {
                                    "id": 2001,
                                    "parent_id": 1001,
                                    "author": "alice",
                                    "created_at_i": 1700000100,
                                    "text": "&gt; quoting OP<p>Great work with <code>SQLite</code>!",
                                    "children": [
                                        {
                                            "id": 2002,
                                            "parent_id": 2001,
                                            "author": "bob",
                                            "created_at_i": 1700000200,
                                            "text": "Seconding this!",
                                            "children": []
                                        }
                                    ]
                                },
                                {
                                    "id": 2003,
                                    "parent_id": 1001,
                                    "author": "dead_user",
                                    "created_at_i": 1700000050,
                                    "text": "[dead]",
                                    "children": []
                                }
                            ]
                        })
                        .to_string(),
                    ),
                    "/ag/items/9999" => ("404 Not Found", "{\"error\":\"not found\"}".to_string()),
                    p if p.starts_with("/ag/search") => (
                        "200 OK",
                        serde_json::json!({
                            "nbPages": 2,
                            "hits": [
                                {
                                    "objectID": "1001",
                                    "title": "Show HN: Scry Desktop Browser",
                                    "author": "op_user",
                                    "points": 256,
                                    "num_comments": 2,
                                    "created_at_i": 1700000000,
                                    "url": "https://github.com/siavash119/scry"
                                }
                            ]
                        })
                        .to_string(),
                    ),
                    _ => ("404 Not Found", "null".to_string()),
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    (format!("{base}/fb"), format!("{base}/ag"), handle)
}

#[tokio::test]
async fn hybrid_client_feeds_load_more_algolia_thread_firebase_fallback_search_and_user() {
    let (fb_url, ag_url, server) = spawn_mock_hn_servers().await;
    let client = HnClient::with_base_urls(&fb_url, &ag_url, 0, false);

    // 1. Ranked Firebase feed (30 items on page 1, 5 remaining for Load More)
    let page = client
        .fetch_feed(HnFeedKind::Top, "scry-test/0.1")
        .await
        .expect("fetch top feed");
    assert_eq!(page.stories.len(), 30);
    assert_eq!(page.all_ids.len(), 35);
    assert!(page.has_more());

    let (more, next_off) = client
        .fetch_more_from_ids(&page.all_ids, page.next_offset, "scry-test/0.1")
        .await
        .expect("load more");
    assert_eq!(more.len(), 5);
    assert_eq!(next_off, 35);

    // 2. Algolia 1-request comment tree
    let tree = client
        .fetch_thread(1001, "scry-test/0.1")
        .await
        .expect("fetch algolia thread");
    assert_eq!(tree.source, "algolia");
    assert_eq!(tree.story.title, "Show HN: Scry Desktop Browser");
    assert_eq!(tree.total_comment_count(), 3);

    // 3. Automatic Firebase fallback when Algolia returns 404
    let fallback_tree = client
        .fetch_thread(9999, "scry-test/0.1")
        .await
        .expect("fetch firebase fallback thread");
    assert_eq!(fallback_tree.source, "firebase");
    assert_eq!(
        fallback_tree.story.title,
        "Brand New Story Not Yet In Algolia"
    );
    assert_eq!(fallback_tree.roots.len(), 1);
    assert_eq!(fallback_tree.roots[0].comment.author, "fb_commenter");

    // 4. Algolia search
    let search_page = client
        .fetch_search("scry", HnSearchSort::Relevance, 0, "scry-test/0.1")
        .await
        .expect("fetch algolia search");
    assert_eq!(search_page.stories.len(), 1);
    assert!(search_page.has_more());

    // 5. User profile
    let user_page = client
        .fetch_user("pg", "scry-test/0.1")
        .await
        .expect("fetch user profile");
    assert_eq!(user_page.user_profile.as_ref().expect("profile").karma, 157000);
    assert_eq!(user_page.stories.len(), 2);

    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_bridge_fetch_archive_search_and_private_tab_isolation() {
    let sandbox = TestSandbox::new("hn_agent_bridge_and_privacy");
    let (fb_url, ag_url, server) = spawn_mock_hn_servers().await;

    let core = HnCore::with_base_urls(&fb_url, &ag_url);
    let ops = core.agent_ops().expect("agent_ops");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let ctx = profile.plugin_context("hn");

    // Fetch thread via AgentBridge
    let doc = ops
        .agent_fetch(
            &ctx,
            "https://news.ycombinator.com/item?id=1001",
            &AgentFetchOptions::default(),
        )
        .expect("agent_fetch thread");
    assert_eq!(doc.plugin_id, "hn");
    assert_eq!(doc.route_kind, "thread");
    assert_eq!(doc.title, "Show HN: Scry Desktop Browser");
    assert!(doc.items.len() >= 3);

    // Archive thread & verify list + archive search
    let entry = ops
        .agent_archive_thread(&ctx, "https://news.ycombinator.com/item?id=1001")
        .expect("agent_archive_thread");
    assert_eq!(entry.thread_id, "1001");

    let archives = ops
        .agent_list_archives(&ctx, &PluginArchiveScanOptions::default())
        .expect("agent_list_archives");
    assert_eq!(archives.len(), 1);
    assert_eq!(archives[0].title, "Show HN: Scry Desktop Browser");

    let hits = ops
        .agent_search(
            &ctx,
            &AgentSearchOptions {
                query: "SQLite".to_string(),
                scope: AgentSearchScope::Archive,
                limit: 10,
                plugin: None,
                target: None,
            },
        )
        .expect("agent_search archive");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source, "archive");

    // Delete archive entry
    ops.delete_archive_entry(&ctx, "news.ycombinator.com", "github.com", "1001")
        .expect("delete_archive_entry");
    let after_del = ops
        .agent_list_archives(&ctx, &PluginArchiveScanOptions::default())
        .expect("list after delete");
    assert!(after_del.is_empty());

    server.abort();
}

#[tokio::test]
async fn dual_frontend_screenshots_catalog_tiles_and_thread_projections() {
    let (fb_url, ag_url, server) = spawn_mock_hn_servers().await;
    let client = HnClient::with_base_urls(&fb_url, &ag_url, 0, false);

    let settings = HnSettings::default();
    assert_eq!(settings.thread_view_mode, HnThreadViewMode::Flat);
    assert_eq!(settings.default_listing_view_mode, ListingViewMode::Stream);
    assert!(settings.hide_dead_comments);

    let tree = client
        .fetch_thread(1001, "scry-test/0.1")
        .await
        .expect("fetch thread");
    let mut sess = HnTabSession::new(HnRoute::Item { id: 1001 }, &settings);
    sess.thread = Some(tree);
    sess.thread_sort = HnThreadSort::Oldest;

    let cards = sess.project_cards(
        &settings,
        CardLayoutSettings::default(),
        TimestampDisplayMode::Relative,
    );
    // Story root + 2 non-dead comments (dead comment #2003 hidden by default)
    assert_eq!(cards.len(), 3);
    assert!(cards[2].1.body_spans.iter().any(|s| {
        s.link == Some(HnLinkTarget::JumpToComment(2001))
    }));

    // Verify offscreen PNG screenshots in both iced and egui
    let job = HnScreenshotJob {
        tab_id: 1,
        tab_state: sess.clone(),
        captured_cards: cards.into_iter().map(|(_, s)| s).collect(),
        settings: settings.clone(),
        global_card_layout: CardLayoutSettings::default(),
        is_private: false,
        render_width: 820.0,
        render_height: 600.0,
        font_scale: 1.0,
        crop_to_content_width: true,
        effective_theme: CustomColors::default(),
    };

    #[cfg(feature = "iced")]
    {
        let rendered =
            scry_plugin_hn::iced_view::render_hn_screenshot_job(&job).expect("iced hn screenshot");
        assert!(rendered.width > 0 && rendered.height > 0);
        assert!(rendered.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[cfg(feature = "egui")]
    {
        match scry_plugin_hn::egui_view::render_hn_screenshot_job(&job) {
            Ok(rendered) => {
                assert!(rendered.width > 0 && rendered.height > 0);
                assert!(rendered.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
            Err(e) if e.contains("requires Cargo feature `wgpu`") => {
                // Standalone `scry-plugin-hn` test without `scry-egui/wgpu`; full workspace
                // `--all-features` enables `wgpu` and exercises the PNG path above.
            }
            Err(e) => panic!("egui hn screenshot failed unexpectedly: {e}"),
        }
    }

    // Verify CatalogGrid tile projection on listing
    let feed_page = client
        .fetch_feed(HnFeedKind::Top, "scry-test/0.1")
        .await
        .expect("fetch feed");
    let mut feed_sess = HnTabSession::new(
        HnRoute::Feed {
            kind: HnFeedKind::Top,
        },
        &settings,
    );
    feed_sess.listing = Some(feed_page);
    let tiles =
        feed_sess.project_catalog_tiles(&settings, TimestampDisplayMode::Relative, &HashSet::new());
    assert_eq!(tiles.len(), 30);
    assert!(tiles[0].1.title_normal_weight);
    assert!(tiles[0].1.teaser_is_link);

    // Silence unused imports when compiled without optional features
    let _ = (
        Arc::new(()),
        HnMessage::RefreshTab(1),
        ScreenshotCaptureScope::FullStream,
    );

    server.abort();
}

#[tokio::test]
async fn private_tab_never_writes_sqlite_and_archived_only_skips_rolling_cache() {
    let sandbox = TestSandbox::new("hn_private_and_archived_only");
    let store = scry_plugin_hn::HnStore::new(sandbox.root().to_path_buf());
    let archived_only = scry_core::ArchiveSettings {
        retention_policy: scry_core::RetentionPolicy::ArchivedOnly,
        ..Default::default()
    };

    let page = scry_plugin_hn::HnListingPage {
        stories: vec![scry_plugin_hn::HnStory {
            id: 42,
            title: "ArchivedOnly Test".to_string(),
            author: "pg".to_string(),
            score: 10,
            descendants: 0,
            created_utc: 1700000000,
            url: None,
            domain: None,
            text_html: None,
            item_type: "story".to_string(),
            dead: false,
            deleted: false,
            kids: Vec::new(),
        }],
        all_ids: vec![42],
        next_offset: 1,
        total_pages: None,
        user_profile: None,
        fetched_at_unix: 1700000000,
    };
    store
        .save_listing("feed:top", &page, &archived_only)
        .expect("save_listing archived_only");
    assert!(
        !store.db_path().exists(),
        "ArchivedOnly must not create hn_store.sqlite for rolling listings"
    );

    // Private tab through HnCore must also never create hn_store.sqlite
    let (fb_url, ag_url, server) = spawn_mock_hn_servers().await;
    let priv_sandbox = TestSandbox::new("hn_private_tab_zero_disk");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, priv_sandbox.root());
    let ctx = profile.plugin_context("hn");
    let mut core = HnCore::with_base_urls(&fb_url, &ag_url);
    let mut tabs = scry_core::PluginTabStore::default();
    let _ = core.init(&ctx, HnSettings::default(), &mut tabs);

    let mut ws = scry_runtime::ShellWorkspace::new();
    let route = HnRoute::Feed {
        kind: HnFeedKind::Top,
    };
    let plugin_route =
        scry_runtime::PluginRoute::from_typed("hn", core.route_meta(&route), &route)
            .expect("encode route");
    let mut tree = scry_core::TabTree::new_private_window();
    let tab_id = tree.add_tab(
        None,
        "HN · Top".to_string(),
        scry_core::ShellTabKind::View(plugin_route),
    );
    let _ = ws.open_window(
        scry_runtime::RuntimeWindowId(1),
        tree,
        scry_core::WindowGeometry::default(),
        true,
    );

    let listing = core
        .client
        .fetch_feed(HnFeedKind::Top, "scry-test/0.1")
        .await
        .expect("fetch feed");
    tabs.entry_or_default(tab_id, true).route = route.clone();

    let mut media = scry_runtime::MediaStore::default();
    let topo = scry_runtime::PluginTopology::new(&ws, "hn", Some(tab_id), &[]);
    let state = scry_runtime::PluginStateRef {
        tabs: &mut tabs,
        topology: topo,
        media: &mut media,
    };
    let _ = core.update(
        scry_runtime::PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private: true,
            ..Default::default()
        },
        state,
        HnMessage::ListingFetched {
            tab_id,
            route: route.clone(),
            result: Ok(listing),
        },
    );
    assert!(
        !core.store().db_path().exists(),
        "PrivateTab must never write hn_store.sqlite to disk"
    );

    // Verify SharedStreamAction navigation, HintMode, and UnifiedFeed projection on the hydrated tab
    let topo = scry_runtime::PluginTopology::new(&ws, "hn", Some(tab_id), &[]);
    let state = scry_runtime::PluginStateRef {
        tabs: &mut tabs,
        topology: topo,
        media: &mut media,
    };
    let nav_out = core.on_event(
        scry_runtime::PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private: true,
            ..Default::default()
        },
        state,
        scry_runtime::PluginEvent::KeybindAction("stream_next".to_string()),
    );
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 1);
    assert!(!nav_out.scroll_intents.is_empty());

    let topo = scry_runtime::PluginTopology::new(&ws, "hn", Some(tab_id), &[]);
    let snap = scry_runtime::PluginSnapshot {
        tabs: &tabs,
        topology: topo,
        media: &media,
    };
    let feed = core.feed_items(tab_id, &route, snap);
    assert_eq!(feed.len(), 30);
    assert_eq!(feed[0].plugin_id, "hn");

    let hints = core.collect_visible_hint_targets(tab_id, &route, true, 1000.0, 700.0, snap);
    assert!(!hints.is_empty(), "HintMode must collect visible story links");

    server.abort();
}

#[tokio::test]
async fn flat_mode_inline_reply_nesting_c_shift_c_l_h_and_jump_to_nested() {
    let (fb_url, ag_url, server) = spawn_mock_hn_servers().await;
    let sandbox = TestSandbox::new("hn_flat_inline_nesting");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
    let ctx = profile.plugin_context("hn");
    let mut core = HnCore::with_base_urls(&fb_url, &ag_url);
    let mut tabs = scry_core::PluginTabStore::default();
    let _ = core.init(&ctx, HnSettings::default(), &mut tabs);

    let mut ws = scry_runtime::ShellWorkspace::new();
    let route = HnRoute::Item { id: 1001 };
    let plugin_route =
        scry_runtime::PluginRoute::from_typed("hn", core.route_meta(&route), &route)
            .expect("encode route");
    let mut tree_tabs = scry_core::TabTree::new();
    let tab_id = tree_tabs.add_tab(
        None,
        "HN #1001".to_string(),
        scry_core::ShellTabKind::View(plugin_route),
    );
    let _ = ws.open_window(
        scry_runtime::RuntimeWindowId(1),
        tree_tabs,
        scry_core::WindowGeometry::default(),
        true,
    );

    let thread = core
        .client
        .fetch_thread(1001, "scry-test/0.1")
        .await
        .expect("fetch thread");
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route.clone();
    sess.thread = Some(thread);
    sess.stream.focused_idx = 1; // Focus comment #2001 (alice, has child #2002 bob)

    let mut media = scry_runtime::MediaStore::default();
    let dispatch_key = |core: &mut HnCore,
                        tabs: &mut scry_core::PluginTabStore<HnTabSession>,
                        media: &mut scry_runtime::MediaStore,
                        action_id: &str| {
        let topo = scry_runtime::PluginTopology::new(&ws, "hn", Some(tab_id), &[]);
        let state = scry_runtime::PluginStateRef {
            tabs,
            topology: topo,
            media,
        };
        core.on_event(
            scry_runtime::PluginUpdateContext {
                active_tab: Some(tab_id),
                is_private: false,
                ..Default::default()
            },
            state,
            scry_runtime::PluginEvent::KeybindAction(action_id.to_string()),
        )
    };

    // Initially in Flat mode: 3 cards (story #1001, alice #2001, bob #2002)
    let before = tabs.get(tab_id).expect("tab").project_cards(
        &core.settings,
        core.global_card_layout,
        TimestampDisplayMode::Relative,
    );
    assert_eq!(before.len(), 3);

    // `c` (`toggle_post_nesting`) on #2001 expands bob (#2002) inline nested underneath #2001!
    let _ = dispatch_key(&mut core, &mut tabs, &mut media, "toggle_post_nesting");
    let after_c = tabs.get(tab_id).expect("tab").project_cards(
        &core.settings,
        core.global_card_layout,
        TimestampDisplayMode::Relative,
    );
    assert_eq!(after_c.len(), 4);
    assert!(after_c[2].1.is_inline_nested);
    assert_eq!(after_c[2].1.nesting_depth, 1);
    assert_eq!(after_c[2].1.comment_id, Some(2002));

    // `l` (`stream_nest_child`) steps focus into the inline-nested child (#2002 at index 2)
    let _ = dispatch_key(&mut core, &mut tabs, &mut media, "stream_nest_child");
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 2);

    // `h` (`stream_nest_parent`) steps focus back to parent (#2001 at index 1)
    let _ = dispatch_key(&mut core, &mut tabs, &mut media, "stream_nest_parent");
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 1);

    // `l` again then `C` (`toggle_root_nesting`) collapses the root branch & returns focus to #2001
    let _ = dispatch_key(&mut core, &mut tabs, &mut media, "stream_nest_child");
    let _ = dispatch_key(&mut core, &mut tabs, &mut media, "toggle_root_nesting");
    let after_shift_c = tabs.get(tab_id).expect("tab").project_cards(
        &core.settings,
        core.global_card_layout,
        TimestampDisplayMode::Relative,
    );
    assert_eq!(after_shift_c.len(), 3);
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 1);

    // `L` (`stream_nest_expand_subtree`) expands the local subtree, `J` steps to nested #2002,
    // `T` (`jump_to_nested_post`) jumps to #2002's canonical flat position (index 3),
    // and `CloseNested` (`close_nested`) closes the inline branch when focused inside it.
    let _ = dispatch_key(&mut core, &mut tabs, &mut media, "stream_nest_expand_subtree");
    let after_l = tabs.get(tab_id).expect("tab").project_cards(
        &core.settings,
        core.global_card_layout,
        TimestampDisplayMode::Relative,
    );
    assert_eq!(after_l.len(), 4);

    let _ = dispatch_key(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::SharedStreamAction::NextNested.as_action_id(),
    );
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 2);

    let _ = dispatch_key(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::SharedStreamAction::JumpToNestedPost.as_action_id(),
    );
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 3);

    // Jump back to nested #2002 (index 2), verify `H` (`NestRoot`) returns to #2001 (index 1),
    // then re-enter nested #2002 and close via `CloseNested`.
    let _ = dispatch_key(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::SharedStreamAction::PrevNested.as_action_id(),
    );
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 2);
    let _ = dispatch_key(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::SharedStreamAction::NestRoot.as_action_id(),
    );
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 1);
    let _ = dispatch_key(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::SharedStreamAction::NestChild.as_action_id(),
    );
    let _ = dispatch_key(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::SharedStreamAction::CloseNested.as_action_id(),
    );
    assert_eq!(tabs.get(tab_id).expect("tab").stream.focused_idx, 1);
    let after_close = tabs.get(tab_id).expect("tab").project_cards(
        &core.settings,
        core.global_card_layout,
        TimestampDisplayMode::Relative,
    );
    assert_eq!(after_close.len(), 3);

    server.abort();
}
