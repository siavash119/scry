#![cfg(test)]

//! Unit & headless tests for interleaved `BodyBlock` / `LinkEmbed` rendering, height estimation,
//! click-to-load async lifecycle, primary/secondary actions, `PrivateTab` `ClickToLoad`
//! enforcement, `HintMode` targets, and cached-only `PostScreenshot` rendering in `ChanPlugin`.

use std::path::PathBuf;

use scry_core::{
    LinkEmbedData, LinkEmbedKey, LinkEmbedMode, LinkEmbedProvider, LinkEmbedState,
    PluginTabStore, ShellTabKind, TabId, TabTree, TestSandbox, WindowGeometry,
};
use scry_plugin_sdk::{
    CrossUrlMode, MediaStore, PluginCore, PluginRoute, PluginRouteMeta, PluginStateRef,
    PluginTopology, PluginUpdateContext, RuntimeWindowId, ShellProfile, ShellWorkspace,
};

use crate::core::geometry::{
    StreamPostGeometryParams, compute_stream_post_card_geometry_with_measurer,
    estimate_post_link_embeds_geometry,
};
use crate::core::message::{Message, PostStreamMessage};
use crate::core::screenshot::ChanScreenshotJob;
use crate::core::{CHAN_PLUGIN_ID, ChanCore, ChanTopology};
use crate::model::api::post::{Post, Thread};
use crate::model::session::{DirtyPosts, ScreenshotScope, TabSession};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::ChanRoute;

fn make_post(no: u64, resto: u64, com: &str) -> Post {
    Post {
        no,
        resto,
        com: Some(com.to_string()),
        time: 1_700_000_000 + no,
        ..Default::default()
    }
}

fn make_thread_with_embeds() -> Thread {
    Thread {
        posts: vec![
            make_post(100, 0, "Plain OP with no links at all."),
            make_post(
                101,
                100,
                "Watch this first:<br>https://youtu.be/dQw4w9WgXcQ?t=42s<br>And read this:<br>https://x.com/jack/status/20<br>Closing thoughts.",
            ),
        ],
        ..Default::default()
    }
}

fn sample_yt_data() -> LinkEmbedData {
    LinkEmbedData {
        provider: LinkEmbedProvider::YouTube,
        canonical_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
        display_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
        title: "Never Gonna Give You Up".into(),
        author_name: "Rick Astley".into(),
        author_handle: None,
        body_text: None,
        timestamp_label: None,
        thumbnail_url: None,
        thumbnail_media_key: None,
    }
}

fn sample_x_data() -> LinkEmbedData {
    LinkEmbedData {
        provider: LinkEmbedProvider::X,
        canonical_url: "https://x.com/jack/status/20".into(),
        display_url: "https://x.com/jack/status/20".into(),
        title: "jack (@jack)".into(),
        author_name: "jack".into(),
        author_handle: Some("@jack".into()),
        body_text: Some("just setting up my twttr".into()),
        timestamp_label: Some("March 21, 2006".into()),
        thumbnail_url: None,
        thumbnail_media_key: None,
    }
}

fn make_thread_route() -> ChanRoute {
    ChanRoute::Thread {
        board_code: "g".into(),
        thread_no: 100,
        title: "/g/ #100".into(),
        site: "4chan.org".into(),
    }
}

fn build_workspace_with_thread_tab(
    route: &ChanRoute,
    is_private: bool,
) -> (ShellWorkspace, TabId) {
    let mut tree = TabTree::new();
    let meta = PluginRouteMeta {
        canonical_uri: None,
        default_title: "/g/ #100".to_string(),
        icon: String::new(),
        display_type: "Thread".to_string(),
    };
    let pr = PluginRoute::from_typed(CHAN_PLUGIN_ID, meta, route).expect("encode route");
    let tab_id = tree.add_tab(None, "/g/ #100".to_string(), ShellTabKind::View(pr));
    let mut ws = ShellWorkspace::new();
    let _ = ws.open_window(
        RuntimeWindowId::unique(),
        tree,
        WindowGeometry::default(),
        is_private,
    );
    (ws, tab_id)
}

#[test]
fn test_embed_geometry_estimation_and_invalidation_on_state_transition() {
    let mut session = TabSession::with_default_viewport(true, 960.0, 720.0);
    session.set_thread_data(Some(make_thread_with_embeds()));
    session.set_effective_link_embed_mode(LinkEmbedMode::ClickToLoad);

    let stream = session.post_stream_with_board("g").expect("stream");
    let index = session.stream_index();
    let plain_item = stream.get(0).expect("op");
    let embed_item = stream.get(1).expect("reply with embeds");

    let params = StreamPostGeometryParams {
        is_container: false,
        font_scale: 1.0,
        viewport_width: 960.0,
        viewport_height: 720.0,
        width_mode: PostCardWidthMode::Fixed,
        max_card_width: 720.0,
        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        for_screenshot: false,
    };

    // Plain post has 0 embed height contribution.
    let (plain_embed_h, plain_embed_w) = estimate_post_link_embeds_geometry(
        index.clean_comments.get(&100).map(String::as_str),
        &session,
        LinkEmbedMode::ClickToLoad,
        1.0,
        false,
    );
    assert_eq!(plain_embed_h, 0.0);
    assert_eq!(plain_embed_w, 0.0);

    // Unloaded embeds contribute 2 stub heights.
    let (_w_unloaded, h_unloaded) = compute_stream_post_card_geometry_with_measurer(
        &session,
        Some(&stream),
        &embed_item,
        &index,
        params,
        false,
        false,
        None,
    );
    let (_w_plain, h_plain) = compute_stream_post_card_geometry_with_measurer(
        &session,
        Some(&stream),
        &plain_item,
        &index,
        params,
        false,
        false,
        None,
    );
    assert!(
        h_unloaded > h_plain,
        "post with 2 unloaded embeds ({h_unloaded}) must be taller than plain post ({h_plain})"
    );

    // Transitioning YouTube + X embeds to Loaded invalidates post 101 layout and increases height.
    let before_epoch = session.revisions().layout_epoch;
    let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
    let x_key = LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x key");
    session.set_link_embed_state(&yt_key, LinkEmbedState::loaded(sample_yt_data()), 101);
    session.set_link_embed_state(&x_key, LinkEmbedState::loaded(sample_x_data()), 101);

    match session.dirty_posts_since(before_epoch) {
        DirtyPosts::Posts(posts) => assert!(
            posts.contains(&101),
            "expected post 101 invalidated on embed state transition, got {posts:?}"
        ),
        other => panic!("expected targeted DirtyPosts::Posts, got {other:?}"),
    }

    let stream = session.post_stream_with_board("g").expect("stream");
    let embed_item = stream.get(1).expect("reply");
    let (_w_loaded, h_loaded) = compute_stream_post_card_geometry_with_measurer(
        &session,
        Some(&stream),
        &embed_item,
        &index,
        params,
        false,
        false,
        None,
    );
    assert!(
        h_loaded > h_unloaded,
        "loaded embeds ({h_loaded}) must expand height beyond unloaded stubs ({h_unloaded})"
    );

    // LinkEmbedMode::Off contributes 0 height.
    let (off_h, off_w) = estimate_post_link_embeds_geometry(
        index.clean_comments.get(&101).map(String::as_str),
        &session,
        LinkEmbedMode::Off,
        1.0,
        false,
    );
    assert_eq!(off_h, 0.0);
    assert_eq!(off_w, 0.0);
}

#[test]
fn test_chan_core_embed_click_actions_and_private_tab_autoload_downgrade() {
    let sandbox = TestSandbox::new("chan_link_embed_actions");
    let profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.root());
    let mut ctx = profile.plugin_context(CHAN_PLUGIN_ID);

    // Install a sandboxed mock media player script that logs invoked arguments to a file.
    let log_path: PathBuf = sandbox.join("mpv_invocations.log");
    let mock_script: PathBuf = sandbox.join("mock_mpv.sh");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(
            &mock_script,
            format!("#!/bin/sh\necho \"$@\" >> \"{}\"\n", log_path.display()),
        )
        .expect("write mock mpv");
        let mut perms = std::fs::metadata(&mock_script).expect("meta").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&mock_script, perms).expect("chmod");
    }
    ctx.external_player_command = mock_script.to_string_lossy().to_string();
    ctx.link_embed_mode = LinkEmbedMode::AutoLoad;

    let mut core = ChanCore::new();
    let mut tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, core.settings(), &mut tabs);

    let route = make_thread_route();
    let (pub_ws, pub_tab) = build_workspace_with_thread_tab(&route, false);
    let (priv_ws, priv_tab) = build_workspace_with_thread_tab(&route, true);

    let mut pub_tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    pub_tabs
        .entry_or_default(pub_tab, false)
        .set_thread_data(Some(make_thread_with_embeds()));
    let mut priv_tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    priv_tabs
        .entry_or_default(priv_tab, true)
        .set_thread_data(Some(make_thread_with_embeds()));

    let mut media = MediaStore::new();
    let priv_topo: ChanTopology<'_> =
        PluginTopology::new(&priv_ws, CHAN_PLUGIN_ID, Some(priv_tab), &[]);

    // 1. Even with global LinkEmbedMode::AutoLoad, PrivateTab MUST downgrade to ClickToLoad
    //    and schedule ZERO automatic embed fetches (and write zero files to embed_cache).
    let priv_autoload =
        core.schedule_autoload_link_embeds_for_tab(&mut priv_tabs, priv_topo, priv_tab);
    assert!(
        priv_autoload.is_empty(),
        "PrivateTab must never auto-load embeds even when global mode is AutoLoad"
    );
    assert!(
        !ctx.embed_cache_dir.exists(),
        "embed_cache dir must not be created during PrivateTab browsing"
    );

    // 2. Primary click on YouTube embed invokes ExternalMediaPlayer with &t=42s preserved.
    let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ?t=42s").expect("yt key");
    let pub_topo: ChanTopology<'_> =
        PluginTopology::new(&pub_ws, CHAN_PLUGIN_ID, Some(pub_tab), &[]);

    let out_yt = core.update(
        PluginUpdateContext {
            active_tab: Some(pub_tab),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut pub_tabs,
            media: &mut media,
            topology: pub_topo,
        },
        Message::PostStream(PostStreamMessage::OpenLinkEmbedPrimary {
            key: yt_key,
            raw_url: "https://youtu.be/dQw4w9WgXcQ?t=42s".into(),
        }),
    );
    assert!(out_yt.tab_toasts.is_empty(), "YouTube play_url should succeed");
    #[cfg(unix)]
    {
        for _ in 0..40 {
            if log_path.exists()
                && std::fs::read_to_string(&log_path)
                    .map(|s| s.contains("dQw4w9WgXcQ"))
                    .unwrap_or(false)
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let logged = std::fs::read_to_string(&log_path).unwrap_or_default();
        assert!(
            logged.contains("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s"),
            "expected mock mpv invocation with canonical YouTube URL + timestamp, got: {logged:?}"
        );
    }

    // 3. Primary click on X embed emits CrossUrlRequest(OpenChild) on public tab, OpenPrivateChild on private tab.
    let x_key = LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x key");
    let out_x = core.update(
        PluginUpdateContext {
            active_tab: Some(pub_tab),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut pub_tabs,
            media: &mut media,
            topology: pub_topo,
        },
        Message::PostStream(PostStreamMessage::OpenLinkEmbedPrimary {
            key: x_key.clone(),
            raw_url: "https://x.com/jack/status/20".into(),
        }),
    );
    assert_eq!(out_x.cross_url_actions.len(), 1);
    assert_eq!(out_x.cross_url_actions[0].url, "https://x.com/jack/status/20");
    assert_eq!(out_x.cross_url_actions[0].mode, CrossUrlMode::OpenChild);

    let out_x_priv = core.update(
        PluginUpdateContext {
            active_tab: Some(priv_tab),
            is_private: true,
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut priv_tabs,
            media: &mut media,
            topology: priv_topo,
        },
        Message::PostStream(PostStreamMessage::OpenLinkEmbedPrimary {
            key: x_key,
            raw_url: "https://x.com/jack/status/20".into(),
        }),
    );
    assert_eq!(out_x_priv.cross_url_actions.len(), 1);
    assert_eq!(
        out_x_priv.cross_url_actions[0].mode,
        CrossUrlMode::OpenPrivateChild
    );

    // 4. Secondary "Open in Browser" emits CrossUrlMode::ForceExternal.
    let out_browser = core.update(
        PluginUpdateContext {
            active_tab: Some(pub_tab),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut pub_tabs,
            media: &mut media,
            topology: pub_topo,
        },
        Message::PostStream(PostStreamMessage::OpenLinkEmbedBrowser {
            url: "https://x.com/jack/status/20".into(),
        }),
    );
    assert_eq!(out_browser.cross_url_actions.len(), 1);
    assert_eq!(
        out_browser.cross_url_actions[0].mode,
        CrossUrlMode::ForceExternal
    );

    // 5. HintMode collects 1 target per embed card on post 101.
    let snap = scry_plugin_sdk::PluginSnapshot {
        tabs: &pub_tabs,
        topology: pub_topo,
        media: &media,
    };
    let hints = core.collect_visible_hint_targets(pub_tab, &route, false, 1000.0, 800.0, snap);
    let embed_hints: Vec<&str> = hints
        .iter()
        .map(|h| h.id.as_str())
        .filter(|id| id.starts_with("chan:embed:"))
        .collect();
    assert_eq!(
        embed_hints,
        vec!["chan:embed:101:0", "chan:embed:101:1"],
        "expected exactly 1 HintMode target per inline embed"
    );
}

#[cfg(feature = "iced")]
#[test]
fn test_chan_body_pool_single_buffer_fast_path_and_interleaved_chunks() {
    let mut pool = crate::gui::app::state::ChanBodyPool::new();
    // Plain post -> single entry at attachment_idx = 0.
    pool.ensure_with_embeds(&[100], "Just a regular post\nwith two lines.", true);
    assert_eq!(pool.len(), 1);
    assert!(pool.entry_chunk(&[100], 0).is_some());
    assert!(pool.entry_chunk(&[100], 1).is_none());

    let post_text =
        "Watch this:\nhttps://youtu.be/dQw4w9WgXcQ\nAnd this:\nhttps://x.com/jack/status/20\nDone.";

    // Embeds ON -> 3 text chunks keyed by attachment_idx 0, 1, 2 with exact slices & zero duplication.
    pool.ensure_with_embeds(&[101], post_text, true);
    let c0 = pool
        .entry_chunk(&[101], 0)
        .expect("chunk 0")
        .content
        .text();
    let c1 = pool
        .entry_chunk(&[101], 1)
        .expect("chunk 1")
        .content
        .text();
    let c2 = pool
        .entry_chunk(&[101], 2)
        .expect("chunk 2")
        .content
        .text();
    assert!(pool.entry_chunk(&[101], 3).is_none());
    assert!(
        c0.contains("Watch this:") && !c0.contains("Done."),
        "chunk 0 must contain only slice before first embed, got: {c0:?}"
    );
    assert!(
        c1.contains("And this:") && !c1.contains("Watch this:") && !c1.contains("Done."),
        "chunk 1 must contain only slice between embeds, got: {c1:?}"
    );
    assert!(
        c2.contains("Done.") && !c2.contains("Watch this:"),
        "chunk 2 must contain only slice after last embed, got: {c2:?}"
    );

    // Embeds OFF -> chunk 0 contains full unsplit post and stale chunk_idx >= 1 are cleared.
    pool.ensure_with_embeds(&[101], post_text, false);
    let unsplit = pool
        .entry_chunk(&[101], 0)
        .expect("unsplit chunk 0")
        .content
        .text();
    assert!(
        unsplit.contains("Watch this:") && unsplit.contains("Done."),
        "embeds OFF must preserve full unsplit post in chunk 0, got: {unsplit:?}"
    );
    assert!(
        pool.entry_chunk(&[101], 1).is_none() && pool.entry_chunk(&[101], 2).is_none(),
        "embeds OFF must clear stale chunk_idx >= 1 entries"
    );

    // Also verify ChanTabViewCache::sync_body_pool end-to-end across embeds ON <-> OFF transitions.
    let mut session = TabSession::with_default_viewport(true, 960.0, 720.0);
    session.set_thread_data(Some(make_thread_with_embeds()));
    session.set_effective_link_embed_mode(LinkEmbedMode::ClickToLoad);
    let mut view_cache = crate::gui::app::state::ChanTabViewCache::new();
    let _ = view_cache.sync_body_pool(&session);

    let sc0 = view_cache
        .comment_contents
        .entry_chunk(&[101], 0)
        .expect("synced chunk 0")
        .content
        .text();
    let sc1 = view_cache
        .comment_contents
        .entry_chunk(&[101], 1)
        .expect("synced chunk 1")
        .content
        .text();
    let sc2 = view_cache
        .comment_contents
        .entry_chunk(&[101], 2)
        .expect("synced chunk 2")
        .content
        .text();
    assert!(
        sc0.contains("Watch this first:") && !sc0.contains("Closing thoughts."),
        "sync_body_pool embeds ON must not put full unsplit post in chunk 0, got: {sc0:?}"
    );
    assert!(
        sc1.contains("And read this:") && !sc1.contains("Watch this first:"),
        "sync_body_pool embeds ON must hydrate chunk 1 cleanly, got: {sc1:?}"
    );
    assert!(
        sc2.contains("Closing thoughts.") && !sc2.contains("Watch this first:"),
        "sync_body_pool embeds ON must hydrate chunk 2 cleanly, got: {sc2:?}"
    );

    // Toggling to Off and reconciling must restore full unsplit text in chunk 0 and drop chunks 1..2.
    session.set_effective_link_embed_mode(LinkEmbedMode::Off);
    view_cache.reconcile(&session);
    let off_text = view_cache
        .comment_contents
        .entry_chunk(&[101], 0)
        .expect("off chunk 0")
        .content
        .text();
    assert!(
        off_text.contains("Watch this first:") && off_text.contains("Closing thoughts."),
        "reconcile after LinkEmbedMode::Off must keep full unsplit post, got: {off_text:?}"
    );
    assert!(
        view_cache.comment_contents.entry_chunk(&[101], 1).is_none()
            && view_cache.comment_contents.entry_chunk(&[101], 2).is_none(),
        "reconcile after LinkEmbedMode::Off must clear stale chunks >= 1"
    );
}

#[test]
fn test_duplicate_embed_url_across_posts_invalidates_all_matching_posts() {
    let mut session = TabSession::with_default_viewport(true, 960.0, 720.0);
    session.set_thread_data(Some(Thread {
        posts: vec![
            make_post(100, 0, "OP without embeds"),
            make_post(101, 100, "First share: https://youtu.be/dQw4w9WgXcQ"),
            make_post(
                102,
                100,
                "Second share: https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10s",
            ),
            make_post(103, 100, "Unrelated post"),
        ],
        ..Default::default()
    }));
    session.set_effective_link_embed_mode(LinkEmbedMode::ClickToLoad);

    let before_epoch = session.revisions().layout_epoch;
    let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
    session.set_link_embed_state(&yt_key, LinkEmbedState::loaded(sample_yt_data()), 101);

    match session.dirty_posts_since(before_epoch) {
        DirtyPosts::Posts(posts) => {
            assert!(
                posts.contains(&101) && posts.contains(&102),
                "resolving a shared embed must invalidate BOTH post 101 and post 102, got {posts:?}"
            );
            assert!(
                !posts.contains(&103),
                "unrelated post 103 should not be invalidated, got {posts:?}"
            );
        }
        other => panic!("expected DirtyPosts::Posts, got {other:?}"),
    }
}

#[test]
fn test_shell_settings_changed_syncs_all_tabs_and_scroll_triggers_autoload() {
    let sandbox = TestSandbox::new("chan_embed_settings_and_scroll");
    let profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.root());
    let ctx = profile.plugin_context(CHAN_PLUGIN_ID);

    let mut core = ChanCore::new();
    let mut tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, core.settings(), &mut tabs);

    let route = make_thread_route();
    let (pub_ws, pub_tab) = build_workspace_with_thread_tab(&route, false);
    let priv_tab: TabId = pub_tab + 1;

    tabs.entry_or_default(pub_tab, false)
        .set_thread_data(Some(make_thread_with_embeds()));
    tabs.entry_or_default(priv_tab, true)
        .set_thread_data(Some(make_thread_with_embeds()));

    // Toggle global setting to AutoLoad via on_shell_settings_changed_with_tabs.
    let mut shell_settings = scry_core::ShellSettings {
        link_embed_mode: LinkEmbedMode::AutoLoad,
        ..Default::default()
    };
    let autoload_task =
        core.on_shell_settings_changed_with_tabs(&shell_settings, &mut tabs, Some(pub_tab));

    assert_eq!(
        tabs.get(pub_tab).expect("pub tab").effective_link_embed_mode(),
        LinkEmbedMode::AutoLoad,
        "public tab must receive AutoLoad"
    );
    assert_eq!(
        tabs.get(priv_tab).expect("priv tab").effective_link_embed_mode(),
        LinkEmbedMode::ClickToLoad,
        "private tab must clamp AutoLoad to ClickToLoad"
    );
    assert!(
        !autoload_task.is_empty(),
        "toggling LinkEmbedMode to AutoLoad must schedule autoload tasks for active public tab"
    );

    // Toggling to Off must update both tabs and bump comments_epoch so ChanBodyPool rebuilds.
    let prev_comments_epoch = tabs.get(pub_tab).expect("pub tab").revisions().comments_epoch;
    shell_settings.link_embed_mode = LinkEmbedMode::Off;
    let off_task =
        core.on_shell_settings_changed_with_tabs(&shell_settings, &mut tabs, Some(pub_tab));
    assert!(off_task.is_empty());
    assert_eq!(
        tabs.get(pub_tab).expect("pub tab").effective_link_embed_mode(),
        LinkEmbedMode::Off
    );
    assert!(
        tabs.get(pub_tab).expect("pub tab").revisions().comments_epoch > prev_comments_epoch,
        "toggling Off must bump comments_epoch for ChanBodyPool rebuild"
    );

    // Scroll-triggered AutoLoad: create a thread with an embed in a scrolled-into-view post.
    let mut scroll_tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let sess = scroll_tabs.entry_or_default(pub_tab, false);
    sess.set_thread_data(Some(make_thread_with_embeds()));
    sess.set_effective_link_embed_mode(LinkEmbedMode::AutoLoad);
    shell_settings.link_embed_mode = LinkEmbedMode::AutoLoad;
    core.on_shell_settings_changed(&shell_settings);

    let mut media = MediaStore::new();
    let pub_topo: ChanTopology<'_> =
        PluginTopology::new(&pub_ws, CHAN_PLUGIN_ID, Some(pub_tab), &[]);
    let out = core.update(
        PluginUpdateContext {
            active_tab: Some(pub_tab),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut scroll_tabs,
            media: &mut media,
            topology: pub_topo,
        },
        Message::PostStream(PostStreamMessage::Scrolled(crate::core::StreamViewport {
            scroll_y: 120.0,
            viewport_y: 120.0,
            viewport_width: 960.0,
            viewport_height: 720.0,
            content_height: 2000.0,
            grid_inner_width: None,
            suppress_focus_clamp: false,
            clamped_focused_idx: None,
        })),
    );
    assert!(
        !out.tasks.is_empty(),
        "PostStreamMessage::Scrolled with AutoLoad must schedule visible embed fetches"
    );
}

#[test]
fn test_open_in_browser_preserves_youtube_timestamp_and_screenshot_spec_suppresses_stubs() {
    let raw_url = "https://youtu.be/dQw4w9WgXcQ?t=42s";
    let key = LinkEmbedKey::parse(raw_url).expect("yt key");
    let session = TabSession::with_default_viewport(true, 960.0, 720.0);
    let spec = crate::core::link_embed::build_chan_link_embed_spec(
        &session,
        key,
        raw_url.to_string(),
        101,
        "101",
        0,
        |m| m,
    );
    match spec.on_open_browser {
        Some(PostStreamMessage::OpenLinkEmbedBrowser { url }) => assert_eq!(
            url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s",
            "Open in Browser must preserve YouTube &t= start timestamp"
        ),
        other => panic!("expected OpenLinkEmbedBrowser, got {other:?}"),
    }

    // Verify build_stream_post_universal_card_spec respects for_screenshot = true.
    let mut sess = TabSession::with_default_viewport(true, 960.0, 720.0);
    sess.set_thread_data(Some(make_thread_with_embeds()));
    sess.set_effective_link_embed_mode(LinkEmbedMode::ClickToLoad);
    let stream = sess.post_stream_with_board("g").expect("stream");
    let index = sess.stream_index();
    let embed_item = stream.get(1).expect("reply");

    let live_spec = crate::core::geometry::build_stream_post_universal_card_spec(
        &sess,
        Some(&stream),
        &embed_item,
        &index,
        StreamPostGeometryParams {
            is_container: false,
            font_scale: 1.0,
            viewport_width: 960.0,
            viewport_height: 720.0,
            width_mode: PostCardWidthMode::Fixed,
            max_card_width: 720.0,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            for_screenshot: false,
        },
        false,
    );
    let shot_spec = crate::core::geometry::build_stream_post_universal_card_spec(
        &sess,
        Some(&stream),
        &embed_item,
        &index,
        StreamPostGeometryParams {
            is_container: false,
            font_scale: 1.0,
            viewport_width: 960.0,
            viewport_height: 720.0,
            width_mode: PostCardWidthMode::Fixed,
            max_card_width: 720.0,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            for_screenshot: true,
        },
        false,
    );
    assert!(
        live_spec.extra_children_height > 0.0,
        "live spec must reserve height for unloaded stubs"
    );
    assert_eq!(
        shot_spec.extra_children_height, 0.0,
        "for_screenshot spec must not reserve height for unloaded stubs"
    );
}

#[cfg(feature = "egui")]
#[test]
fn test_post_screenshot_renders_cached_loaded_embed_and_suppresses_unloaded_stub() {
    let sandbox = TestSandbox::new("chan_screenshot_link_embeds");
    let profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.root());
    let ctx = profile.plugin_context(CHAN_PLUGIN_ID);

    let mut core = ChanCore::new();
    let mut tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, core.settings(), &mut tabs);

    let route = make_thread_route();
    let (ws, tab_id) = build_workspace_with_thread_tab(&route, false);
    let sess = tabs.entry_or_default(tab_id, false);
    sess.set_thread_data(Some(make_thread_with_embeds()));

    // Mark ONLY the YouTube embed as Loaded; leave the X embed Unloaded.
    let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
    sess.set_link_embed_state(&yt_key, LinkEmbedState::loaded(sample_yt_data()), 101);

    let topo: ChanTopology<'_> = PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(tab_id), &[]);

    let job = ChanScreenshotJob::from_tab_session(
        &mut core,
        &mut tabs,
        topo,
        tab_id,
        ScreenshotScope::EntireThread,
    )
    .expect("build ChanScreenshotJob");

    let texts = crate::egui_view::screenshot::inspect_screenshot_rendered_texts(&job);
    let joined = texts.join("\n");
    assert!(
        joined.contains("Never Gonna Give You Up") && joined.contains("Rick Astley"),
        "PostScreenshot must render already-cached Loaded YouTube embed; texts={joined:?}"
    );
    assert!(
        !joined.contains("Load preview"),
        "PostScreenshot must suppress Unloaded embed stubs; texts={joined:?}"
    );
}

async fn spawn_mock_youtube_oembed_server() -> (String, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    // Minimal valid 1x1 JPEG bytes (SOI..EOI) for verified_io media check.
    const SAMPLE_JPEG: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06,
        0x05, 0x08, 0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B,
        0x0C, 0x19, 0x12, 0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20,
        0x24, 0x2E, 0x27, 0x20, 0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31,
        0x34, 0x34, 0x34, 0x1F, 0x27, 0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF,
        0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00,
        0x1F, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
        0xFF, 0xC4, 0x00, 0xB5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7D, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08,
        0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0A,
        0x16, 0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8A, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9,
        0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6,
        0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
        0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7,
        0xF8, 0xF9, 0xFA, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0xFB, 0xD5,
        0xDB, 0x20, 0xA8, 0xF1, 0x45, 0x00, 0x7F, 0xFF, 0xD9,
    ];

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base = format!("http://{addr}");
    let base_for_task = base.clone();

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let base_inner = base_for_task.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (ct, body): (&str, Vec<u8>) = if path.starts_with("/oembed") {
                    (
                        "application/json",
                        format!(
                            r#"{{"title":"Private Clip","author_name":"Anon","thumbnail_url":"{base_inner}/vi/dQw4w9WgXcQ/mqdefault.jpg"}}"#
                        )
                        .into_bytes(),
                    )
                } else {
                    ("image/jpeg", SAMPLE_JPEG.to_vec())
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    (base, handle)
}

fn build_workspace_with_two_thread_tabs(
    route: &ChanRoute,
    is_private: bool,
) -> (ShellWorkspace, TabId, TabId) {
    let mut tree = TabTree::new();
    let meta1 = PluginRouteMeta {
        canonical_uri: None,
        default_title: "/g/ #100".to_string(),
        icon: String::new(),
        display_type: "Thread".to_string(),
    };
    let pr1 = PluginRoute::from_typed(CHAN_PLUGIN_ID, meta1, route).expect("encode route");
    let tab1 = tree.add_tab(None, "/g/ #100".to_string(), ShellTabKind::View(pr1));
    let meta2 = PluginRouteMeta {
        canonical_uri: None,
        default_title: "/g/ #100 (2)".to_string(),
        icon: String::new(),
        display_type: "Thread".to_string(),
    };
    let pr2 = PluginRoute::from_typed(CHAN_PLUGIN_ID, meta2, route).expect("encode route");
    let tab2 = tree.add_tab(None, "/g/ #100 (2)".to_string(), ShellTabKind::View(pr2));
    let mut ws = ShellWorkspace::new();
    let _ = ws.open_window(
        RuntimeWindowId::unique(),
        tree,
        WindowGeometry::default(),
        is_private,
    );
    (ws, tab1, tab2)
}

#[test]
fn test_private_embed_cache_survives_single_tab_close_and_clears_on_all_private_closed_and_tab_ephemeral_purge()
{
    let sandbox = TestSandbox::new("chan_private_embed_lifecycle");
    let profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.root());
    let ctx = profile.plugin_context(CHAN_PLUGIN_ID);

    let mut core = ChanCore::new();
    let mut tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, core.settings(), &mut tabs);

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let (resolved_data, server_handle) = rt.block_on(async {
        let (base, handle) = spawn_mock_youtube_oembed_server().await;
        let mut cfg = scry_plugin_sdk::LinkEmbedServiceConfig::new(Some(ctx.embed_cache_dir.clone()));
        cfg.endpoints = scry_plugin_sdk::LinkEmbedEndpoints {
            youtube_oembed_base: base.clone(),
            youtube_thumb_base: base.clone(),
            x_oembed_base: base,
            allow_loopback_http: true,
        };
        core.link_embed_service = scry_plugin_sdk::LinkEmbedService::with_config(cfg);

        let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
        let data = core
            .link_embed_service
            .resolve(&yt_key, true, &scry_core::ProxyPolicy::direct())
            .await
            .expect("private resolve");
        (data, handle)
    });
    server_handle.abort();

    let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
    let thumb_key = resolved_data
        .thumbnail_media_key
        .clone()
        .expect("private ephemeral thumbnail key");
    let eph_key = thumb_key.as_ephemeral_key().expect("ephemeral key").to_string();

    // Open two private tabs in a private window.
    let route = make_thread_route();
    let (priv_ws, priv_tab1, priv_tab2) = build_workspace_with_two_thread_tabs(&route, true);
    tabs.entry_or_default(priv_tab1, true)
        .set_thread_data(Some(make_thread_with_embeds()));
    tabs.entry_or_default(priv_tab2, true)
        .set_thread_data(Some(make_thread_with_embeds()));

    // Hydrate private embed thumbnail via the live LinkEmbedResolved path into MediaStore.
    let mut media = MediaStore::new();
    let priv_topo: ChanTopology<'_> =
        PluginTopology::new(&priv_ws, CHAN_PLUGIN_ID, Some(priv_tab1), &[]);
    let _ = core.update(
        PluginUpdateContext {
            active_tab: Some(priv_tab1),
            is_private: true,
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: priv_topo,
        },
        Message::PostStream(PostStreamMessage::LinkEmbedResolved {
            tab_id: priv_tab1,
            key: yt_key.clone(),
            is_private: true,
            post_no: 101,
            result: Ok(resolved_data),
        }),
    );

    assert!(
        media
            .private_bytes()
            .read()
            .expect("read private_bytes")
            .contains_key(&eph_key),
        "live LinkEmbedResolved must hydrate private embed thumbnail into MediaStore"
    );

    // 1. Closing priv_tab1 while priv_tab2 is still open MUST preserve LinkEmbedService private cache,
    //    while MediaStore::purge_tab_ephemeral(priv_tab1) removes priv_tab1's ephemeral thumbnail.
    core.on_tab_closed(priv_tab1, true);
    assert!(
        core.link_embed_service.peek_cached(&yt_key, true).is_some(),
        "closing one private tab while another remains open must preserve private embed cache"
    );
    assert!(
        core.link_embed_service
            .peek_private_thumbnail_bytes(&thumb_key)
            .is_some(),
        "closing one private tab while another remains open must preserve private embed thumbnail bytes"
    );

    let _ = media.purge_tab_ephemeral(priv_tab1);
    assert!(
        !media
            .private_bytes()
            .read()
            .expect("read private_bytes")
            .contains_key(&eph_key),
        "MediaStore::purge_tab_ephemeral(priv_tab1) must remove the private embed thumbnail stored by the live path"
    );

    // 2. PluginEvent::AllPrivateClosed MUST clear LinkEmbedService's private cache.
    let priv_topo2: ChanTopology<'_> =
        PluginTopology::new(&priv_ws, CHAN_PLUGIN_ID, Some(priv_tab2), &[]);
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(priv_tab2),
            is_private: true,
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: priv_topo2,
        },
        scry_plugin_sdk::PluginEvent::AllPrivateClosed,
    );
    assert!(
        core.link_embed_service.peek_cached(&yt_key, true).is_none(),
        "AllPrivateClosed must clear LinkEmbedService private metadata cache"
    );
    assert!(
        core.link_embed_service
            .peek_private_thumbnail_bytes(&thumb_key)
            .is_none(),
        "AllPrivateClosed must clear LinkEmbedService private thumbnail bytes"
    );
}

#[test]
fn test_plugin_event_tab_lifecycle_syncs_effective_link_embed_mode_and_autoload_on_activate() {
    let sandbox = TestSandbox::new("chan_embed_mode_lifecycle");
    let profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.root());
    let mut ctx = profile.plugin_context(CHAN_PLUGIN_ID);
    ctx.link_embed_mode = LinkEmbedMode::Off;

    let mut core = ChanCore::new();
    let mut tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, core.settings(), &mut tabs);

    let route = make_thread_route();
    let (ws, tab_activated, tab_restored) = build_workspace_with_two_thread_tabs(&route, false);

    let mut media = MediaStore::new();
    let topo: ChanTopology<'_> =
        PluginTopology::new(&ws, CHAN_PLUGIN_ID, Some(tab_activated), &[]);

    // Newly activated tab immediately picks up LinkEmbedMode::Off without waiting for update().
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_activated),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: topo,
        },
        scry_plugin_sdk::PluginEvent::TabActivated {
            tab_id: tab_activated,
            route: route.clone(),
            is_private: false,
        },
    );
    assert_eq!(
        tabs.get(tab_activated)
            .expect("activated tab session")
            .effective_link_embed_mode(),
        LinkEmbedMode::Off,
        "TabActivated must immediately sync LinkEmbedMode::Off"
    );

    // Restored tab immediately picks up LinkEmbedMode::Off without waiting for update().
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_activated),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: topo,
        },
        scry_plugin_sdk::PluginEvent::TabRestored {
            tab_id: tab_restored,
            route: route.clone(),
            is_private: false,
        },
    );
    assert_eq!(
        tabs.get(tab_restored)
            .expect("restored tab session")
            .effective_link_embed_mode(),
        LinkEmbedMode::Off,
        "TabRestored must immediately sync LinkEmbedMode::Off"
    );

    // Switching to AutoLoad and activating a public thread tab with loaded posts triggers AutoLoad.
    core.link_embed_mode = LinkEmbedMode::AutoLoad;
    tabs.entry_or_default(tab_activated, false)
        .set_thread_data(Some(make_thread_with_embeds()));
    let out = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_activated),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            media: &mut media,
            topology: topo,
        },
        scry_plugin_sdk::PluginEvent::TabActivated {
            tab_id: tab_activated,
            route,
            is_private: false,
        },
    );
    assert_eq!(
        tabs.get(tab_activated)
            .expect("activated tab session")
            .effective_link_embed_mode(),
        LinkEmbedMode::AutoLoad,
        "TabActivated must immediately sync LinkEmbedMode::AutoLoad"
    );
    assert!(
        !out.tasks.is_empty(),
        "TabActivated with AutoLoad on a non-private tab must schedule link embed fetches"
    );
}

#[test]
fn test_private_tab_already_loaded_youtube_embed_thumbnail_hydrated_in_screenshot_job() {
    let sandbox = TestSandbox::new("chan_private_loaded_embed_screenshot");
    let profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.root());
    let ctx = profile.plugin_context(CHAN_PLUGIN_ID);

    let mut core = ChanCore::new();
    let mut tabs: PluginTabStore<TabSession> = PluginTabStore::new();
    let _ = core.init(&ctx, core.settings(), &mut tabs);

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let (resolved_data, server_handle) = rt.block_on(async {
        let (base, handle) = spawn_mock_youtube_oembed_server().await;
        let mut cfg =
            scry_plugin_sdk::LinkEmbedServiceConfig::new(Some(ctx.embed_cache_dir.clone()));
        cfg.endpoints = scry_plugin_sdk::LinkEmbedEndpoints {
            youtube_oembed_base: base.clone(),
            youtube_thumb_base: base.clone(),
            x_oembed_base: base,
            allow_loopback_http: true,
        };
        core.link_embed_service = scry_plugin_sdk::LinkEmbedService::with_config(cfg);

        let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
        let data = core
            .link_embed_service
            .resolve(&yt_key, true, &scry_core::ProxyPolicy::direct())
            .await
            .expect("private resolve");
        (data, handle)
    });
    server_handle.abort();

    let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
    let thumb_key = resolved_data
        .thumbnail_media_key
        .clone()
        .expect("private ephemeral thumbnail key");
    let eph_key = thumb_key
        .as_ephemeral_key()
        .expect("ephemeral key")
        .to_string();

    let route = make_thread_route();
    let (priv_ws, priv_tab) = build_workspace_with_thread_tab(&route, true);
    let sess = tabs.entry_or_default(priv_tab, true);
    sess.set_thread_data(Some(make_thread_with_embeds()));
    // Pre-populate session state as ALREADY Loaded (the live tab path before taking a screenshot).
    sess.set_link_embed_state(&yt_key, LinkEmbedState::loaded(resolved_data), 101);

    let topo: ChanTopology<'_> =
        PluginTopology::new(&priv_ws, CHAN_PLUGIN_ID, Some(priv_tab), &[]);
    let job = ChanScreenshotJob::from_tab_session(
        &mut core,
        &mut tabs,
        topo,
        priv_tab,
        ScreenshotScope::EntireThread,
    )
    .expect("build PrivateTab ChanScreenshotJob");

    assert!(job.is_private);
    assert!(
        job.repo
            .private_bytes()
            .read()
            .expect("read job private_bytes")
            .contains_key(&eph_key),
        "already-loaded PrivateTab YouTube embed must have its ephemeral thumbnail hydrated into ChanScreenshotJob repo.private_bytes()"
    );
}
