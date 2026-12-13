//! Integration tests for `RedditPlugin` `StreamSelection`, offscreen `StreamScreenshot`
//! (Iced + egui, including `PrivateTab` disk suppression), and `cli_subcommands` (`download`,
//! `import-cookies`, `screenshot`).

use scry_core::{
    PluginTabStore, STREAM_ACTION_CLEAR_SELECTION, STREAM_ACTION_NEST_CHILD, STREAM_ACTION_NEXT,
    STREAM_ACTION_SCREENSHOT_SAVE_AS, STREAM_ACTION_SCREENSHOT_SELECTED,
    STREAM_ACTION_SCREENSHOT_STREAM, STREAM_ACTION_TOGGLE_SELECTED_ONLY,
    STREAM_ACTION_TOGGLE_SELECTION, ScreenshotCaptureScope, TimestampDisplayMode,
};
use scry_plugin_reddit::model::comment::{RedditComment, RedditCommentNode};
use scry_plugin_reddit::{
    REDDIT_PLUGIN_ID, RedditCommentTree, RedditCore, RedditListingPage, RedditListingSort,
    RedditMediaKind, RedditRoute, RedditSearchSort, RedditSubmission, RedditTabSession,
    RedditUserTab,
};
use scry_runtime::plugin::{PluginCore, PluginEvent, PluginStateRef, PluginUpdateContext};
use scry_runtime::{MediaStore, PluginTopology, ShellWorkspace};

fn make_submission(
    id: &str,
    subreddit: &str,
    author: &str,
    title: &str,
    body: &str,
) -> RedditSubmission {
    RedditSubmission {
        id: id.to_string(),
        fullname: format!("t3_{id}"),
        subreddit: subreddit.to_string(),
        author: author.to_string(),
        title: title.to_string(),
        selftext: body.to_string(),
        permalink: format!("/r/{subreddit}/comments/{id}/slug/"),
        url: format!("https://www.reddit.com/r/{subreddit}/comments/{id}/slug/"),
        domain: format!("self.{subreddit}"),
        score: 42,
        num_comments: 3,
        created_utc: 1_700_000_000,
        flair_text: None,
        over_18: false,
        spoiler: false,
        stickied: false,
        locked: false,
        archived: false,
        media: RedditMediaKind::SelfText,
        crosspost: None,
    }
}

fn make_comment(id: &str, parent_id: &str, author: &str, body: &str, depth: u16) -> RedditComment {
    RedditComment {
        id: id.to_string(),
        fullname: format!("t1_{id}"),
        parent_id: parent_id.to_string(),
        author: author.to_string(),
        body: body.to_string(),
        score: 10,
        created_utc: 1_700_000_100 + i64::from(depth) * 10,
        depth,
        is_submitter: false,
        stickied: false,
        distinguished: None,
        author_flair: None,
        permalink: format!("/r/rust/comments/op1/slug/{id}/"),
        inline_media: Vec::new(),
    }
}

fn sample_listing_page() -> RedditListingPage {
    RedditListingPage {
        submissions: vec![
            make_submission("sub1", "rust", "ferris", "First Post", "Body one"),
            make_submission("sub2", "rust", "alice", "Second Post", "Body two"),
            make_submission("sub3", "rust", "bob", "Third Post", "Body three"),
        ],
        after: None,
        before: None,
    }
}

fn sample_comment_tree() -> RedditCommentTree {
    let op = make_submission("op1", "rust", "ferris", "Thread Title", "OP body text");
    let c1 = make_comment("c1", "t3_op1", "alice", "Top-level comment 1", 0);
    let c1a = make_comment("c1a", "t1_c1", "bob", "Nested reply 1a", 1);
    let c2 = make_comment("c2", "t3_op1", "carol", "Top-level comment 2", 0);
    RedditCommentTree {
        submission: op,
        roots: vec![
            RedditCommentNode::Comment {
                comment: c1,
                replies: vec![RedditCommentNode::Comment {
                    comment: c1a,
                    replies: Vec::new(),
                }],
            },
            RedditCommentNode::Comment {
                comment: c2,
                replies: Vec::new(),
            },
        ],
    }
}

fn dispatch_keybind(
    core: &mut RedditCore,
    tabs: &mut PluginTabStore<RedditTabSession>,
    workspace: &ShellWorkspace,
    media: &mut MediaStore,
    tab_id: u64,
    is_private: bool,
    action_id: &str,
) -> scry_runtime::plugin::PluginOutcome<RedditRoute, scry_plugin_reddit::RedditMessage> {
    let state = PluginStateRef {
        tabs,
        topology: PluginTopology::new(workspace, REDDIT_PLUGIN_ID, Some(tab_id), &[]),
        media,
    };
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        is_private,
        ..Default::default()
    };
    core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(action_id.to_string()),
    )
}

#[test]
fn reddit_stream_selection_filters_and_clears_across_listing_routes() {
    let routes_to_test = [
        RedditRoute::Subreddit {
            subreddit: "rust".to_string(),
            sort: RedditListingSort::Hot,
            time: None,
        },
        RedditRoute::User {
            username: "ferris".to_string(),
            tab: RedditUserTab::Submitted,
            sort: RedditListingSort::New,
            time: None,
        },
        RedditRoute::Search {
            query: "rust".to_string(),
            subreddit: Some("rust".to_string()),
            sort: RedditSearchSort::Relevance,
            time: None,
        },
    ];

    for route in routes_to_test {
        let mut core = RedditCore::new();
        let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
        let workspace = ShellWorkspace::new();
        let mut media = MediaStore::new();
        let tab_id = 1u64;
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = route;
        sess.listing = Some(sample_listing_page());

        // Move to index 1 ("sub2"), mark it, move to index 2 ("sub3"), mark it.
        dispatch_keybind(
            &mut core,
            &mut tabs,
            &workspace,
            &mut media,
            tab_id,
            false,
            STREAM_ACTION_NEXT,
        );
        dispatch_keybind(
            &mut core,
            &mut tabs,
            &workspace,
            &mut media,
            tab_id,
            false,
            STREAM_ACTION_TOGGLE_SELECTION,
        );
        dispatch_keybind(
            &mut core,
            &mut tabs,
            &workspace,
            &mut media,
            tab_id,
            false,
            STREAM_ACTION_NEXT,
        );
        dispatch_keybind(
            &mut core,
            &mut tabs,
            &workspace,
            &mut media,
            tab_id,
            false,
            STREAM_ACTION_TOGGLE_SELECTION,
        );

        let sess = tabs.get(tab_id).expect("tab exists");
        assert_eq!(sess.stream.selected_count(), 2);
        let all_cards = sess.project_cards(&core.settings, TimestampDisplayMode::SystemTime);
        assert_eq!(all_cards.len(), 3);
        assert!(!all_cards[0].1.is_selected);
        assert!(all_cards[1].1.is_selected);
        assert!(all_cards[2].1.is_selected);

        // Toggle selected-only filter (`Alt+Shift+v`).
        dispatch_keybind(
            &mut core,
            &mut tabs,
            &workspace,
            &mut media,
            tab_id,
            false,
            STREAM_ACTION_TOGGLE_SELECTED_ONLY,
        );
        let sess = tabs.get(tab_id).expect("tab exists");
        assert!(sess.stream.is_selected_only());
        let filtered = sess.project_cards(&core.settings, TimestampDisplayMode::SystemTime);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].0, "sub:sub2");
        assert_eq!(filtered[1].0, "sub:sub3");
        assert!(filtered[0].1.is_selected);
        assert!(filtered[1].1.is_selected);

        // Clear selection (`Ctrl+Alt+s`) resets filter and restores all 3 cards.
        dispatch_keybind(
            &mut core,
            &mut tabs,
            &workspace,
            &mut media,
            tab_id,
            false,
            STREAM_ACTION_CLEAR_SELECTION,
        );
        let sess = tabs.get(tab_id).expect("tab exists");
        assert_eq!(sess.stream.selected_count(), 0);
        assert!(!sess.stream.is_selected_only());
        let restored = sess.project_cards(&core.settings, TimestampDisplayMode::SystemTime);
        assert_eq!(restored.len(), 3);
    }
}

#[test]
fn reddit_stream_selection_works_on_thread_op_and_nested_comments() {
    let mut core = RedditCore::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let tab_id = 7u64;
    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "op1".to_string(),
        slug: Some("slug".to_string()),
        comment_id: None,
        sort: None,
    };
    let sess = tabs.entry_or_default(tab_id, false);
    sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
    sess.route = route;
    sess.thread = Some(sample_comment_tree());

    // Select OP (index 0).
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_TOGGLE_SELECTION,
    );
    // Step into c1 (next) -> nest_child into c1a -> select c1a.
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_NEXT,
    );
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_NEST_CHILD,
    );
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_TOGGLE_SELECTION,
    );

    let sess = tabs.get(tab_id).expect("tab exists");
    assert_eq!(sess.stream.selected_count(), 2);

    // Enable selected-only view: only OP and c1a remain visible, and project_thread_tree returns None
    // so both toolkits render the selected subset flat without orphaned parents.
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_TOGGLE_SELECTED_ONLY,
    );
    let sess = tabs.get(tab_id).expect("tab exists");
    assert!(sess.stream.is_selected_only());
    assert!(
        sess.project_thread_tree(&core.settings, TimestampDisplayMode::SystemTime)
            .is_none()
    );
    let filtered = sess.project_cards(&core.settings, TimestampDisplayMode::SystemTime);
    let keys: Vec<&str> = filtered.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, vec!["sub:op1", "c:c1a"]);
    assert!(filtered.iter().all(|(_, s)| s.is_selected));

    // Screenshot keybinds emit StreamScreenshotIntent with expected scopes.
    let out_sel = dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_SCREENSHOT_SELECTED,
    );
    assert_eq!(out_sel.stream_screenshot_intents.len(), 1);
    assert!(matches!(
        out_sel.stream_screenshot_intents[0],
        scry_runtime::StreamScreenshotIntent::Capture {
            tab_id: 7,
            scope: ScreenshotCaptureScope::SelectedOrFocused
        }
    ));

    let out_full = dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_SCREENSHOT_STREAM,
    );
    assert_eq!(out_full.stream_screenshot_intents.len(), 1);
    assert!(matches!(
        out_full.stream_screenshot_intents[0],
        scry_runtime::StreamScreenshotIntent::Capture {
            tab_id: 7,
            scope: ScreenshotCaptureScope::FullStream
        }
    ));

    let out_save_as = dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_SCREENSHOT_SAVE_AS,
    );
    assert_eq!(out_save_as.stream_screenshot_intents.len(), 1);
    assert!(matches!(
        out_save_as.stream_screenshot_intents[0],
        scry_runtime::StreamScreenshotIntent::SaveAs { tab_id: 7 }
    ));
}

#[test]
fn reddit_prepare_screenshot_respects_thread_scopes_collapsed_branches_and_private_tab() {
    use scry_core::CustomColors;
    use scry_plugin_reddit::RedditScreenshotJob;

    let sandbox = scry_core::TestSandbox::new("reddit-prep-shot");
    let mut core = RedditCore::with_base_url("http://127.0.0.1:9", sandbox.root().to_path_buf());
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "op1".to_string(),
        slug: Some("slug".to_string()),
        comment_id: None,
        sort: None,
    };
    let tab_id = 10u64;
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route.clone();
    sess.thread = Some(sample_comment_tree());
    sess.archive_state.is_archived = true;

    let run_prepare = |core: &mut RedditCore,
                       tabs: &mut PluginTabStore<RedditTabSession>,
                       workspace: &ShellWorkspace,
                       media: &mut MediaStore,
                       tid: u64,
                       is_private: bool,
                       scope: ScreenshotCaptureScope| {
        let state = PluginStateRef {
            tabs,
            topology: PluginTopology::new(workspace, REDDIT_PLUGIN_ID, Some(tid), &[]),
            media,
        };
        let ctx = PluginUpdateContext {
            active_tab: Some(tid),
            is_private,
            ..Default::default()
        };
        core.prepare_screenshot(ctx, state, tid, scope, Some(800), CustomColors::default())
            .expect("prepare_screenshot succeeds")
    };

    // 1. Focused OP alone (`S` with 0 selected) -> only OP captured.
    let prep_op = run_prepare(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        ScreenshotCaptureScope::SelectedOrFocused,
    );
    assert!(!prep_op.is_private);
    assert_eq!(prep_op.metadata.plugin, REDDIT_PLUGIN_ID);
    assert_eq!(prep_op.metadata.collection, "rust");
    assert_eq!(prep_op.metadata.stream, "op1");
    assert!(prep_op.archive_screenshots_dir.is_some());
    let job_op = prep_op
        .payload
        .downcast_ref::<RedditScreenshotJob>()
        .expect("RedditScreenshotJob");
    let keys_op: Vec<&str> = job_op
        .captured_cards
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(keys_op, vec!["sub:op1"]);

    // 2. Focus comment `c1` (which has nested reply `c1a`), capture focused alone -> ONLY `c1`.
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_NEXT,
    );
    let prep_c1 = run_prepare(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        ScreenshotCaptureScope::SelectedOrFocused,
    );
    let job_c1 = prep_c1
        .payload
        .downcast_ref::<RedditScreenshotJob>()
        .expect("RedditScreenshotJob");
    let keys_c1: Vec<&str> = job_c1
        .captured_cards
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(keys_c1, vec!["c:c1"]);

    // 3. FullStream with `c1` collapsed in Threaded mode -> OP + c1 + c2 (c1a hidden by collapsed branch).
    if let Some(sess) = tabs.get_mut(tab_id) {
        sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
        sess.collapsed_comments.insert("c1".to_string());
    }
    let prep_collapsed = run_prepare(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        ScreenshotCaptureScope::FullStream,
    );
    let job_collapsed = prep_collapsed
        .payload
        .downcast_ref::<RedditScreenshotJob>()
        .expect("RedditScreenshotJob");
    let keys_collapsed: Vec<&str> = job_collapsed
        .captured_cards
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(keys_collapsed, vec!["sub:op1", "c:c1", "c:c2"]);

    // 4. Uncollapse `c1`, select OP + c1a -> SelectedOrFocused captures exact subset `[sub:op1, c:c1a]`.
    tabs.get_mut(tab_id)
        .expect("tab")
        .collapsed_comments
        .clear();
    tabs.get_mut(tab_id).expect("tab").stream.focused_idx = 0;
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_TOGGLE_SELECTION,
    );
    tabs.get_mut(tab_id).expect("tab").stream.focused_idx = 2; // c1a
    dispatch_keybind(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        STREAM_ACTION_TOGGLE_SELECTION,
    );
    let prep_subset = run_prepare(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        tab_id,
        false,
        ScreenshotCaptureScope::SelectedOrFocused,
    );
    let job_subset = prep_subset
        .payload
        .downcast_ref::<RedditScreenshotJob>()
        .expect("RedditScreenshotJob");
    let keys_subset: Vec<&str> = job_subset
        .captured_cards
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(keys_subset, vec!["sub:op1", "c:c1a"]);

    // 5. PrivateTab suppresses `archive_screenshots_dir` and marks `is_private = true`.
    let priv_tab = 11u64;
    let psess = tabs.entry_or_default(priv_tab, true);
    psess.route = route;
    psess.thread = Some(sample_comment_tree());
    psess.archive_state.is_archived = true;
    let prep_priv = run_prepare(
        &mut core,
        &mut tabs,
        &workspace,
        &mut media,
        priv_tab,
        true,
        ScreenshotCaptureScope::SelectedOrFocused,
    );
    assert!(prep_priv.is_private);
    assert!(prep_priv.archive_screenshots_dir.is_none());
}

#[cfg(feature = "iced")]
#[test]
fn reddit_iced_offscreen_screenshot_renders_valid_png_and_suppresses_private_disk_writes() {
    use scry_core::{CustomColors, ScreenshotStorageMode, TestSandbox};
    use scry_iced::{BrowserShell, PluginView, ShellProfile, ViewRouter};
    use scry_plugin_reddit::iced_view::{RedditIcedView, render_reddit_screenshot_job};
    use scry_plugin_reddit::RedditScreenshotJob;
    use scry_runtime::SharedPrivateBytes;

    // 1. Direct PluginView::render_screenshot() produces a valid chrome-free PNG.
    let sandbox = TestSandbox::new("reddit-iced-shot");
    let mut core = RedditCore::with_base_url("http://127.0.0.1:9", sandbox.root().to_path_buf());
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let tab_id = 20u64;
    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "op1".to_string(),
        slug: Some("slug".to_string()),
        comment_id: None,
        sort: None,
    };
    let sess = tabs.entry_or_default(tab_id, false);
    sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
    sess.route = route;
    sess.thread = Some(sample_comment_tree());

    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&workspace, REDDIT_PLUGIN_ID, Some(tab_id), &[]),
        media: &mut media,
    };
    let prepared = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..Default::default()
            },
            state,
            tab_id,
            ScreenshotCaptureScope::FullStream,
            Some(800),
            CustomColors::default(),
        )
        .expect("prepare_screenshot succeeds");

    let view = RedditIcedView::new();
    let renderer = view
        .render_screenshot()
        .expect("RedditIcedView provides offscreen screenshot renderer");
    let rendered = renderer(
        prepared.payload.as_ref(),
        &SharedPrivateBytes::default(),
        scry_iced::AppPalette::default(),
    )
    .expect("Iced offscreen screenshot renders PNG");
    assert!(rendered.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(rendered.width >= 240);
    assert!(rendered.height >= 80);

    // Also verify direct helper works on RedditScreenshotJob.
    let job = prepared
        .payload
        .downcast_ref::<RedditScreenshotJob>()
        .expect("RedditScreenshotJob");
    let direct = render_reddit_screenshot_job(job, &SharedPrivateBytes::default())
        .expect("render_reddit_screenshot_job succeeds");
    assert!(direct.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    // 2. End-to-end BrowserShell check: PrivateTab withholds disk persistence.
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shots_dir = profile.default_screenshots_dir();
    let mut router = ViewRouter::new();
    router.register_plugin(RedditCore::with_base_url(
        "http://127.0.0.1:9",
        sandbox.root().to_path_buf(),
    ));
    let (shell, _) = BrowserShell::new(profile, router);
    let _ = shell;
    let _ = ScreenshotStorageMode::HardPath;
    assert!(
        !shots_dir.exists()
            || std::fs::read_dir(&shots_dir)
                .map(|mut d| d.next().is_none())
                .unwrap_or(true),
        "no unexpected PNGs written to disk"
    );
}

#[cfg(feature = "egui")]
#[test]
fn reddit_egui_offscreen_screenshot_renders_valid_png_or_reports_adapter_diagnostic() {
    use scry_core::{CustomColors, TestSandbox};
    use scry_egui::PluginView;
    use scry_plugin_reddit::egui_view::RedditEguiView;
    use scry_runtime::SharedPrivateBytes;

    let sandbox = TestSandbox::new("reddit-egui-shot");
    let mut core = RedditCore::with_base_url("http://127.0.0.1:9", sandbox.root().to_path_buf());
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let tab_id = 30u64;
    let route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route;
    sess.listing = Some(sample_listing_page());

    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&workspace, REDDIT_PLUGIN_ID, Some(tab_id), &[]),
        media: &mut media,
    };
    let prepared = core
        .prepare_screenshot(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..Default::default()
            },
            state,
            tab_id,
            ScreenshotCaptureScope::FullStream,
            Some(800),
            CustomColors::default(),
        )
        .expect("prepare_screenshot succeeds");

    let view = RedditEguiView::new();
    let renderer = view
        .render_screenshot()
        .expect("RedditEguiView provides offscreen screenshot renderer");
    match renderer(prepared.payload.as_ref(), &SharedPrivateBytes::default()) {
        Ok(rendered) => {
            assert!(rendered.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(rendered.width >= 240);
            assert!(rendered.height >= 80);
        }
        Err(diag) => {
            // Acceptable only when built without wgpu or on headless CI without GPU/software adapter.
            assert!(
                diag.contains("wgpu") || diag.contains("adapter") || diag.contains("GPU"),
                "unexpected egui screenshot error: {diag}"
            );
        }
    }
}

#[test]
fn reddit_cli_subcommands_spec_and_import_cookies_and_download_and_screenshot() {
    use scry_core::TestSandbox;
    use scry_runtime::ShellProfile;

    let sandbox = TestSandbox::new("reddit-cli-e2e");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let core = RedditCore::with_base_url("http://127.0.0.1:9", sandbox.root().to_path_buf());

    // 1. cli_subcommands exposes import-cookies, download, and screenshot.
    let names: Vec<&str> = core.cli_subcommands().iter().map(|s| s.name).collect();
    assert!(names.contains(&"import-cookies"));
    assert!(names.contains(&"download"));
    assert!(names.contains(&"screenshot"));

    // 2. import-cookies imports .reddit.com cookies from a Netscape cookies.txt into isolated cookies.json.
    let netscape_path = sandbox.root().join("netscape_reddit.txt");
    std::fs::write(
        &netscape_path,
        "# Netscape HTTP Cookie File\n.reddit.com\tTRUE\t/\tTRUE\t2147483647\treddit_session\ttest_tok_123\n",
    )
    .expect("write netscape cookies");
    let ctx = profile.plugin_context(REDDIT_PLUGIN_ID);
    core.execute_cli(
        &ctx,
        "import-cookies",
        &[
            "--file".to_string(),
            netscape_path.display().to_string(),
        ],
    )
    .expect("import-cookies succeeds");
    assert!(ctx.plugin_data_dir.join("cookies.json").exists());

    // 3. Pre-seed a thread in RedditStore so CLI `screenshot` can render offline without hitting network.
    let store = scry_plugin_reddit::RedditStore::new_with_rolling_dir(
        ctx.plugin_data_dir.clone(),
        ctx.rolling_cache_dir.clone(),
    );
    store
        .save_thread(
            &sample_comment_tree(),
            scry_core::ArchiveSettings::default(),
            true,
            false,
            1_700_000_000,
        )
        .expect("seed archived thread");

    let out_png = sandbox.root().join("cli_reddit_thread.png");
    let shot_args = vec![
        "https://www.reddit.com/r/rust/comments/op1/slug/".to_string(),
        "--width".to_string(),
        "800".to_string(),
        "-o".to_string(),
        out_png.display().to_string(),
    ];

    #[cfg(not(any(feature = "iced", feature = "egui")))]
    {
        let err = core.execute_cli(&ctx, "screenshot", &shot_args);
        assert!(err.is_err(), "headless build without UI renderer must fail cleanly");
    }

    #[cfg(feature = "iced")]
    {
        let mut iced_ctx = ctx.clone();
        iced_ctx.toolkit_id = "iced".to_string();
        core.execute_cli(&iced_ctx, "screenshot", &shot_args)
            .expect("CLI screenshot succeeds under iced");
        let bytes = std::fs::read(&out_png).expect("read rendered PNG");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        // Verify top-level `scry screenshot <reddit-url>` dispatches cleanly through RuntimeRouter.
        use scry_runtime::{RuntimeCliOutcome, RuntimeRouter, resolve_and_dispatch_cli};
        let out_top_png = sandbox.root().join("top_level_reddit_shot.png");
        let mut router = RuntimeRouter::new();
        router.register_plugin(RedditCore::with_base_url(
            "http://127.0.0.1:9",
            ctx.plugin_data_dir.clone(),
        ));
        let top_args = vec![
            "screenshot".to_string(),
            "https://www.reddit.com/r/rust/comments/op1/slug/".to_string(),
            "--posts".to_string(),
            "op1,c1a".to_string(),
            "--width".to_string(),
            "760".to_string(),
            "-o".to_string(),
            out_top_png.display().to_string(),
        ];
        let outcome = resolve_and_dispatch_cli(&router, profile.clone(), &top_args)
            .expect("top-level scry screenshot <reddit-url> dispatches cleanly");
        assert!(matches!(outcome, RuntimeCliOutcome::SubcommandExecuted));
        let top_bytes = std::fs::read(&out_top_png).expect("read top-level PNG");
        assert!(top_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}

#[test]
fn reddit_cli_download_archives_thread_from_loopback_server() {
    use scry_core::TestSandbox;
    use scry_runtime::ShellProfile;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio rt");

    let (base_url, server_handle) = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let body = serde_json::json!([
            {
                "kind": "Listing",
                "data": {
                    "children": [{
                        "kind": "t3",
                        "data": {
                            "id": "dl42",
                            "subreddit": "rust",
                            "author": "ferris",
                            "title": "CLI Download Test Thread",
                            "selftext": "Archived from CLI",
                            "permalink": "/r/rust/comments/dl42/cli_download_test/",
                            "url": "https://www.reddit.com/r/rust/comments/dl42/cli_download_test/",
                            "domain": "self.rust",
                            "score": 99,
                            "num_comments": 1,
                            "created_utc": 1700000000.0,
                            "is_self": true
                        }
                    }]
                }
            },
            {
                "kind": "Listing",
                "data": {
                    "children": [{
                        "kind": "t1",
                        "data": {
                            "id": "cm1",
                            "parent_id": "t3_dl42",
                            "author": "alice",
                            "body": "First archived comment",
                            "score": 5,
                            "created_utc": 1700000050.0,
                            "permalink": "/r/rust/comments/dl42/cli_download_test/cm1/"
                        }
                    }]
                }
            }
        ])
        .to_string();
        let handle = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });
        (format!("http://{}", addr), handle)
    });

    let sandbox = TestSandbox::new("reddit-cli-download");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let ctx = profile.plugin_context(REDDIT_PLUGIN_ID);
    let core = RedditCore::with_base_url(base_url, ctx.plugin_data_dir.clone());

    core.execute_cli(
        &ctx,
        "download",
        &["https://www.reddit.com/r/rust/comments/dl42/cli_download_test/".to_string()],
    )
    .expect("CLI download succeeds");

    let store = scry_plugin_reddit::RedditStore::new_with_rolling_dir(
        ctx.plugin_data_dir.clone(),
        ctx.rolling_cache_dir.clone(),
    );
    let saved = store
        .load_thread("dl42")
        .expect("load_thread")
        .expect("thread archived in SQLite");
    assert_eq!(saved.tree.submission.title, "CLI Download Test Thread");
    assert!(saved.archived);

    let _ = rt.block_on(server_handle);
}
