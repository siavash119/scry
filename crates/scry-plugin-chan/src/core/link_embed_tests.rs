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
