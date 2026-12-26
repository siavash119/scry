//! Regression tests verifying that switching to a cold (unhydrated) tab whose data exists in
//! the local on-disk / SQLite cache never synchronously reads or hydrates from disk/SQLite on the
//! UI thread during `ShellAction::SelectTab` / `PluginEvent::TabActivated`, and successfully
//! hydrates off-thread once background `PluginTask`s settle.

#![cfg(all(
    feature = "chan",
    feature = "x",
    feature = "reddit",
    feature = "rss",
    feature = "hn",
    feature = "forum"
))]

use std::collections::BTreeMap;

use scry_core::{ArchiveSettings, RetentionPolicy, ShellSettings, ShellTabKind, TabModifyOp, TestSandbox};
use scry_plugin_chan::model::api::{Post as ChanPost, Thread as ChanThread};
use scry_plugin_chan::model::archive_store::ArchiveStore;
use scry_plugin_chan::model::tab::ChanRoute;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanCore};
use scry_plugin_forum::model::forum::{ForumPost, ForumThreadState};
use scry_plugin_forum::model::route::ForumRoute;
use scry_plugin_forum::store::ForumStore;
use scry_plugin_forum::{FORUM_PLUGIN_ID, ForumPlugin};
use scry_plugin_hn::model::{HnCommentTree, HnRoute, HnStory};
use scry_plugin_hn::store::HnStore;
use scry_plugin_hn::{HN_PLUGIN_ID, HnPlugin};
use scry_plugin_reddit::model::{
    RedditCommentTree, RedditMediaKind, RedditRoute, RedditSubmission,
};
use scry_plugin_reddit::store::RedditStore;
use scry_plugin_reddit::{REDDIT_PLUGIN_ID, RedditPlugin};
use scry_plugin_rss::model::{RssEntry, RssFeed, RssRoute};
use scry_plugin_rss::store::RssStore;
use scry_plugin_rss::{RSS_PLUGIN_ID, RssPlugin};
use scry_plugin_x::model::post::{ConversationThreadData, XAuthor, XPost};
use scry_plugin_x::model::route::XRoute;
use scry_plugin_x::model::store::{XStore, now_unix_secs};
use scry_plugin_x::{X_PLUGIN_ID, XPlugin};
use scry_runtime::{
    PluginRoute, PluginRouteMeta, RuntimeRouter, ShellAction, ShellBoot, ShellCore, ShellProfile,
};

#[tokio::test]
async fn test_cold_tab_switch_never_synchronously_loads_from_disk_cache() {
    let sandbox = TestSandbox::new("tab_switch_nonblocking_cache");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();
    let archive_settings = ArchiveSettings::default();

    // 1. Seed Chan ArchiveStore (4chan /g/100)
    let chan_ctx = profile.plugin_context_for(CHAN_PLUGIN_ID, &shell_settings);
    let chan_store = ArchiveStore::new(chan_ctx.plugin_data_dir.clone());
    let chan_thread = ChanThread {
        posts: vec![ChanPost {
            no: 100,
            sub: Some("Cached Chan Thread".to_string()),
            com: Some("Hello from disk cache".to_string()),
            name: "Anonymous".to_string(),
            time: 1_700_000_000,
            ..Default::default()
        }],
        ..Default::default()
    };
    let chan_json = serde_json::to_string(&chan_thread).expect("serialize chan thread");
    chan_store
        .save_thread_json("g", 100, &chan_json)
        .expect("seed chan archive");

    // 2. Seed XStore (status 1234567890)
    let x_ctx = profile.plugin_context_for(X_PLUGIN_ID, &shell_settings);
    let x_store = XStore::new(&x_ctx.plugin_data_dir);
    let x_post = XPost {
        status_id: 1_234_567_890,
        author: XAuthor {
            handle: "alice".to_string(),
            name: "Alice".to_string(),
            ..Default::default()
        },
        text: "Cached X thread".to_string(),
        is_note_tweet: false,
        created_at_unix: now_unix_secs(),
        created_at_display: "now".to_string(),
        in_reply_to_status_id: None,
        in_reply_to_handle: None,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: Vec::new(),
        quoted_post: None,
        reply_count: 0,
        repost_count: 0,
        like_count: 0,
        bookmark_count: 0,
        view_count: None,
        is_tombstone: false,
        poll: None,
        community_note: None,
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        deleted: false,
    };
    let x_thread = ConversationThreadData {
        focal_status_id: 1_234_567_890,
        ancestors: Vec::new(),
        focal_post: Some(x_post),
        replies: Vec::new(),
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    x_store
        .ingest_thread(&x_thread, RetentionPolicy::default(), true, now_unix_secs())
        .expect("seed x_store");

    // 3. Seed RedditStore (submission "abc123")
    let reddit_ctx = profile.plugin_context_for(REDDIT_PLUGIN_ID, &shell_settings);
    let reddit_store = RedditStore::new(reddit_ctx.plugin_data_dir.clone());
    let reddit_tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "abc123".to_string(),
            fullname: "t3_abc123".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris".to_string(),
            title: "Cached Reddit Thread".to_string(),
            selftext: "Cached body".to_string(),
            permalink: "/r/rust/comments/abc123/cached/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/abc123/cached/".to_string(),
            domain: "self.rust".to_string(),
            score: 10,
            num_comments: 0,
            created_utc: 1_700_000_000,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::SelfText,
            crosspost: None,
        },
        roots: Vec::new(),
    };
    reddit_store
        .save_thread(&reddit_tree, archive_settings, true, false, 1_700_000_000)
        .expect("seed reddit_store");

    // 4. Seed RssStore ("https://example.invalid/feed.xml")
    let rss_ctx = profile.plugin_context_for(RSS_PLUGIN_ID, &shell_settings);
    let rss_store = RssStore::new(rss_ctx.plugin_data_dir.clone());
    let feed_url = "https://example.invalid/feed.xml".to_string();
    let rss_feed = RssFeed {
        url: feed_url.clone(),
        title: "Cached RSS Feed".to_string(),
        site_url: Some("https://example.invalid".to_string()),
        description: Some("desc".to_string()),
        icon_url: None,
        last_fetched_ts: Some(1_700_000_000),
        is_archived: true,
        is_full_media: false,
        etag: None,
        last_modified: None,
    };
    let rss_entry = RssEntry {
        key: 1,
        feed_url: feed_url.clone(),
        entry_id: "entry-1".to_string(),
        title: "Cached RSS Entry".to_string(),
        author: Some("bob".to_string()),
        link: Some("https://example.invalid/1".to_string()),
        published_ts: Some(1_700_000_000),
        summary: "Cached body".to_string(),
        content_text: "Cached body".to_string(),
        media_url: None,
        is_read: false,
    };
    rss_store
        .save_feed_and_entries(&rss_feed, &[rss_entry])
        .expect("seed rss_store");

    // 5. Seed HnStore (story 424242)
    let hn_ctx = profile.plugin_context_for(HN_PLUGIN_ID, &shell_settings);
    let hn_store = HnStore::new(hn_ctx.plugin_data_dir.clone());
    let hn_tree = HnCommentTree {
        story: HnStory {
            id: 424_242,
            title: "Cached HN Story".to_string(),
            author: "pg".to_string(),
            score: 100,
            descendants: 0,
            created_utc: 1_700_000_000,
            url: None,
            domain: None,
            text_html: Some("Cached HN body".to_string()),
            item_type: "story".to_string(),
            dead: false,
            deleted: false,
            kids: Vec::new(),
        },
        roots: Vec::new(),
        fetched_at_unix: 1_700_000_000,
        source: "algolia".to_string(),
    };
    hn_store
        .save_thread(&hn_tree, true, &archive_settings)
        .expect("seed hn_store");

    // 6. Seed ForumStore (thread 777)
    let forum_ctx = profile.plugin_context_for(FORUM_PLUGIN_ID, &shell_settings);
    let forum_store = ForumStore::new(&forum_ctx.plugin_data_dir);
    let mut pages = BTreeMap::new();
    pages.insert(
        1,
        vec![ForumPost {
            post_id: 9001,
            post_number: Some(1),
            page_number: 1,
            author: "member".to_string(),
            author_id: None,
            author_slug: "member".to_string(),
            author_title: None,
            is_op: true,
            created_utc: 1_700_000_000,
            body_spans: Vec::new(),
            plain_text: "Cached forum post".to_string(),
            quotes: Vec::new(),
            media: Vec::new(),
            embeds: Vec::new(),
            spoilers: Vec::new(),
            reaction_summary: None,
        }],
    );
    let forum_thread = ForumThreadState {
        site_id: "default".to_string(),
        thread_id: 777,
        slug: "cached-thread".to_string(),
        title: "Cached Forum Thread".to_string(),
        prefix: None,
        subforum_id: Some(1),
        subforum_title: Some("General".to_string()),
        total_pages: 1,
        pages,
        fetched_at_unix: 1_700_000_000,
    };
    forum_store
        .save_thread(
            &forum_thread,
            "https://forum.example.invalid/threads/cached-thread.777/",
            true,
            &archive_settings,
        )
        .expect("seed forum_store");

    // Boot headless ShellCore with all 6 plugins.
    let router = RuntimeRouter::new()
        .with_plugin(ChanCore::new_plugin())
        .with_plugin(XPlugin::new())
        .with_plugin(RedditPlugin::new())
        .with_plugin(RssPlugin::new())
        .with_plugin(HnPlugin::new())
        .with_plugin(ForumPlugin::new());
    let (mut core, _boot_fx) = ShellCore::boot(ShellBoot::new(profile, router));
    let win_id = core.workspace().focused_id().expect("focused window");

    // Insert unhydrated tabs into the workspace WITHOUT focusing/activating them yet.
    let dummy_meta = || PluginRouteMeta {
        canonical_uri: None,
        default_title: "cached".to_string(),
        icon: String::new(),
        display_type: "thread".to_string(),
    };
    let add_cold_tab = |core: &mut ShellCore<RuntimeRouter>, route: PluginRoute, label: &str| {
        let before = core.workspace().all_live_tab_ids();
        let _ = core.workspace_mut().modify_tab(
            win_id,
            TabModifyOp::AddTab {
                parent_id: None,
                title: label.to_string(),
                kind: ShellTabKind::View(route),
                force_private: false,
                select: false,
            },
        );
        core.workspace()
            .all_live_tab_ids()
            .into_iter()
            .find(|id| !before.contains(id))
            .expect("newly added cold tab id")
    };

    let chan_tab = add_cold_tab(
        &mut core,
        PluginRoute::from_typed(
            CHAN_PLUGIN_ID,
            dummy_meta(),
            &ChanRoute::Thread {
                board_code: "g".to_string(),
                thread_no: 100,
                title: String::new(),
                site: "4chan".to_string(),
            },
        )
        .expect("encode chan route"),
        "cold-chan",
    );
    let x_tab = add_cold_tab(
        &mut core,
        PluginRoute::from_typed(
            X_PLUGIN_ID,
            dummy_meta(),
            &XRoute::ConversationThread {
                status_id: 1_234_567_890,
                author_hint: Some("alice".to_string()),
            },
        )
        .expect("encode x route"),
        "cold-x",
    );
    let reddit_tab = add_cold_tab(
        &mut core,
        PluginRoute::from_typed(
            REDDIT_PLUGIN_ID,
            dummy_meta(),
            &RedditRoute::Thread {
                subreddit: "rust".to_string(),
                submission_id: "abc123".to_string(),
                slug: Some("cached".to_string()),
                comment_id: None,
                sort: None,
            },
        )
        .expect("encode reddit route"),
        "cold-reddit",
    );
    let rss_tab = add_cold_tab(
        &mut core,
        PluginRoute::from_typed(
            RSS_PLUGIN_ID,
            dummy_meta(),
            &RssRoute::Feed { url: feed_url },
        )
        .expect("encode rss route"),
        "cold-rss",
    );
    let hn_tab = add_cold_tab(
        &mut core,
        PluginRoute::from_typed(
            HN_PLUGIN_ID,
            dummy_meta(),
            &HnRoute::Item { id: 424_242 },
        )
        .expect("encode hn route"),
        "cold-hn",
    );
    let forum_tab = add_cold_tab(
        &mut core,
        PluginRoute::from_typed(
            FORUM_PLUGIN_ID,
            dummy_meta(),
            &ForumRoute::Thread {
                site_id: "default".to_string(),
                thread_id: 777,
                slug: "cached-thread".to_string(),
                page: 1,
                focus_post_id: None,
            },
        )
        .expect("encode forum route"),
        "cold-forum",
    );

    let mut sync_loaded_plugins = Vec::new();
    let mut missing_task_plugins = Vec::new();
    let mut pending_tasks = Vec::new();

    // Select each cold tab WITHOUT polling any returned PluginTasks.
    let fx_chan = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: chan_tab,
    });
    if fx_chan.plugin_tasks.is_empty() {
        missing_task_plugins.push("chan");
    }
    pending_tasks.push(fx_chan.plugin_tasks);
    if core
        .router()
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(chan_tab))
        .is_some_and(|s| s.thread_data().is_some())
    {
        sync_loaded_plugins.push("chan");
    }

    let fx_x = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: x_tab,
    });
    if fx_x.plugin_tasks.is_empty() {
        missing_task_plugins.push("x");
    }
    pending_tasks.push(fx_x.plugin_tasks);
    if core
        .router()
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(x_tab))
        .is_some_and(|s| s.has_loaded_content())
    {
        sync_loaded_plugins.push("x");
    }

    let fx_reddit = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: reddit_tab,
    });
    if fx_reddit.plugin_tasks.is_empty() {
        missing_task_plugins.push("reddit");
    }
    pending_tasks.push(fx_reddit.plugin_tasks);
    if core
        .router()
        .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
        .and_then(|t| t.get(reddit_tab))
        .is_some_and(|s| s.thread.is_some() || s.listing.is_some())
    {
        sync_loaded_plugins.push("reddit");
    }

    let fx_rss = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: rss_tab,
    });
    if fx_rss.plugin_tasks.is_empty() {
        missing_task_plugins.push("rss");
    }
    pending_tasks.push(fx_rss.plugin_tasks);
    if core
        .router()
        .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
        .and_then(|t| t.get(rss_tab))
        .is_some_and(|s| s.feed.is_some() || !s.entries.is_empty())
    {
        sync_loaded_plugins.push("rss");
    }

    let fx_hn = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: hn_tab,
    });
    if fx_hn.plugin_tasks.is_empty() {
        missing_task_plugins.push("hn");
    }
    pending_tasks.push(fx_hn.plugin_tasks);
    if core
        .router()
        .plugin_tabs::<HnPlugin>(HN_PLUGIN_ID)
        .and_then(|t| t.get(hn_tab))
        .is_some_and(|s| s.thread.is_some() || s.listing.is_some())
    {
        sync_loaded_plugins.push("hn");
    }

    let fx_forum = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win_id),
        tab_id: forum_tab,
    });
    if fx_forum.plugin_tasks.is_empty() {
        missing_task_plugins.push("forum");
    }
    pending_tasks.push(fx_forum.plugin_tasks);
    if core
        .router()
        .plugin_tabs::<ForumPlugin>(FORUM_PLUGIN_ID)
        .and_then(|t| t.get(forum_tab))
        .is_some_and(|s| s.thread.is_some() || s.listing.is_some())
    {
        sync_loaded_plugins.push("forum");
    }

    assert!(
        sync_loaded_plugins.is_empty(),
        "Cold TabActivated synchronously loaded cached data from disk/SQLite on the UI thread for plugins: {sync_loaded_plugins:?}"
    );
    assert!(
        missing_task_plugins.is_empty(),
        "Cold TabActivated failed to schedule async cache hydration task for plugins: {missing_task_plugins:?}"
    );

    // Now drive the first wave of async background tasks (cache hydration) and verify that
    // offline-first cache hydration succeeds off-thread for all 6 plugins!
    for task in pending_tasks {
        for msg in task.collect_all().await {
            let _ = core.dispatch(ShellAction::PluginMessage(msg));
        }
    }

    let chan_state = core
        .router()
        .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(chan_tab));
    assert!(
        chan_state.is_some_and(|s| s.thread_data().is_some()),
        "chan (tab_id={chan_tab}) failed to hydrate cached thread off-thread (present={})",
        chan_state.is_some()
    );
    let x_state = core
        .router()
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(x_tab));
    assert!(
        x_state.is_some_and(|s| s.has_loaded_content()),
        "x (tab_id={x_tab}) failed to hydrate cached thread off-thread (loading={:?}, error={:?})",
        x_state.map(|s| s.loading),
        x_state.and_then(|s| s.error_message.as_deref())
    );
    let reddit_state = core
        .router()
        .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
        .and_then(|t| t.get(reddit_tab));
    assert!(
        reddit_state.is_some_and(|s| s.thread.is_some()),
        "reddit (tab_id={reddit_tab}) failed to hydrate cached thread off-thread (loading={:?}, error={:?})",
        reddit_state.map(|s| s.loading),
        reddit_state.and_then(|s| s.error_message.as_deref())
    );
    let rss_state = core
        .router()
        .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
        .and_then(|t| t.get(rss_tab));
    assert!(
        rss_state.is_some_and(|s| s.feed.is_some() && !s.entries.is_empty()),
        "rss (tab_id={rss_tab}) failed to hydrate cached feed off-thread (loading={:?}, error={:?})",
        rss_state.map(|s| s.loading),
        rss_state.and_then(|s| s.error_message.as_deref())
    );
    let hn_state = core
        .router()
        .plugin_tabs::<HnPlugin>(HN_PLUGIN_ID)
        .and_then(|t| t.get(hn_tab));
    assert!(
        hn_state.is_some_and(|s| s.thread.is_some()),
        "hn (tab_id={hn_tab}) failed to hydrate cached thread off-thread (loading={:?}, error={:?})",
        hn_state.map(|s| s.is_loading),
        hn_state.and_then(|s| s.error.as_deref())
    );
    let forum_state = core
        .router()
        .plugin_tabs::<ForumPlugin>(FORUM_PLUGIN_ID)
        .and_then(|t| t.get(forum_tab));
    assert!(
        forum_state.is_some_and(|s| s.thread.is_some()),
        "forum (tab_id={forum_tab}) failed to hydrate cached thread off-thread (loading={:?}, error={:?})",
        forum_state.map(|s| s.is_loading),
        forum_state.and_then(|s| s.error.as_deref())
    );

    // Also verify in-place route navigation on already-loaded Reddit and HN tabs clears stale
    // content, never blocks synchronously on SQLite, and hydrates the new cached thread off-thread.
    let reddit_tree_2 = RedditCommentTree {
        submission: RedditSubmission {
            id: "def456".to_string(),
            fullname: "t3_def456".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris".to_string(),
            title: "Second Cached Reddit Thread".to_string(),
            selftext: "Second cached body".to_string(),
            permalink: "/r/rust/comments/def456/second/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/def456/second/".to_string(),
            domain: "self.rust".to_string(),
            score: 42,
            num_comments: 0,
            created_utc: 1_700_000_000,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::SelfText,
            crosspost: None,
        },
        roots: Vec::new(),
    };
    reddit_store
        .save_thread(&reddit_tree_2, archive_settings, true, false, 1_700_000_000)
        .expect("seed second reddit thread");

    let hn_tree_2 = HnCommentTree {
        story: HnStory {
            id: 424_243,
            title: "Second Cached HN Story".to_string(),
            author: "pg".to_string(),
            score: 200,
            descendants: 0,
            created_utc: 1_700_000_000,
            url: None,
            domain: None,
            text_html: Some("Second cached HN body".to_string()),
            item_type: "story".to_string(),
            dead: false,
            deleted: false,
            kids: Vec::new(),
        },
        roots: Vec::new(),
        fetched_at_unix: 1_700_000_000,
        source: "algolia".to_string(),
    };
    hn_store
        .save_thread(&hn_tree_2, true, &archive_settings)
        .expect("seed second hn story");

    let fx_reddit_nav = core.dispatch(ShellAction::ModifyTab {
        window_id: win_id,
        op: TabModifyOp::UpdateRouteInPlace {
            tab_id: reddit_tab,
            title: Some("second-reddit".to_string()),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(
                    REDDIT_PLUGIN_ID,
                    dummy_meta(),
                    &RedditRoute::Thread {
                        subreddit: "rust".to_string(),
                        submission_id: "def456".to_string(),
                        slug: Some("second".to_string()),
                        comment_id: None,
                        sort: None,
                    },
                )
                .expect("encode second reddit route"),
            ),
            record_history: true,
        },
    });
    assert!(
        core.router()
            .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
            .and_then(|t| t.get(reddit_tab))
            .and_then(|s| s.thread.as_ref())
            .map(|t| t.submission.id.as_str())
            != Some("def456"),
        "reddit in-place navigation must not synchronously load second thread from SQLite"
    );
    for msg in fx_reddit_nav.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let reddit_after_nav = core
        .router()
        .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
        .and_then(|t| t.get(reddit_tab));
    assert!(
        reddit_after_nav
            .and_then(|s| s.thread.as_ref())
            .is_some_and(|t| t.submission.id == "def456"),
        "reddit in-place navigation must hydrate second cached thread off-thread (loading={:?}, id={:?})",
        reddit_after_nav.map(|s| s.loading),
        reddit_after_nav.and_then(|s| s.thread.as_ref().map(|t| t.submission.id.as_str()))
    );

    let fx_hn_nav = core.dispatch(ShellAction::ModifyTab {
        window_id: win_id,
        op: TabModifyOp::UpdateRouteInPlace {
            tab_id: hn_tab,
            title: Some("second-hn".to_string()),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(
                    HN_PLUGIN_ID,
                    dummy_meta(),
                    &HnRoute::Item { id: 424_243 },
                )
                .expect("encode second hn route"),
            ),
            record_history: true,
        },
    });
    assert!(
        core.router()
            .plugin_tabs::<HnPlugin>(HN_PLUGIN_ID)
            .and_then(|t| t.get(hn_tab))
            .is_some_and(|s| s.thread.is_none()),
        "hn in-place navigation must clear previous story and not synchronously load SQLite"
    );
    for msg in fx_hn_nav.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let hn_after_nav = core
        .router()
        .plugin_tabs::<HnPlugin>(HN_PLUGIN_ID)
        .and_then(|t| t.get(hn_tab));
    assert!(
        hn_after_nav
            .and_then(|s| s.thread.as_ref())
            .is_some_and(|t| t.story.id == 424_243),
        "hn in-place navigation must hydrate second cached story off-thread (loading={:?}, id={:?})",
        hn_after_nav.map(|s| s.is_loading),
        hn_after_nav.and_then(|s| s.thread.as_ref().map(|t| t.story.id))
    );
}

/// Regression guard: holds an exclusive SQLite lock (`PRAGMA locking_mode = EXCLUSIVE;
/// BEGIN EXCLUSIVE;`) in-process via `rusqlite` across all 5 SQLite plugin stores (`hn_store.sqlite`,
/// both `x_store.db` pinned + rolling tiers, `forum_store.sqlite`, `reddit_store.sqlite`, and
/// `rss_store.sqlite`) while booting, navigating to cached routes, toggling archive state, and
/// delivering loaded network/error responses.
/// Any synchronous SQLite read/write on the UI thread stalls against the exclusive lock and fails
/// the UI-thread budget immediately.
#[tokio::test]
async fn test_opening_hn_thread_and_x_post_never_blocks_ui_on_locked_sqlite() {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    struct ExclusiveDbLock {
        release_tx: Option<mpsc::Sender<()>>,
        join: Option<std::thread::JoinHandle<()>>,
    }

    impl ExclusiveDbLock {
        fn acquire(db_paths: &[PathBuf]) -> Self {
            let paths = db_paths.to_vec();
            let (ready_tx, ready_rx) = mpsc::channel::<()>();
            let (release_tx, release_rx) = mpsc::channel::<()>();
            let join = std::thread::spawn(move || {
                let mut conns = Vec::with_capacity(paths.len());
                for p in &paths {
                    let conn = rusqlite::Connection::open(p).expect("open sqlite for exclusive lock");
                    conn.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;")
                        .expect("acquire exclusive sqlite lock");
                    conns.push(conn);
                }
                let _ = ready_tx.send(());
                let _ = release_rx.recv();
                for conn in conns {
                    let _ = conn.execute_batch("COMMIT; PRAGMA locking_mode = NORMAL;");
                }
            });
            ready_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("timed out acquiring exclusive sqlite lock");
            Self {
                release_tx: Some(release_tx),
                join: Some(join),
            }
        }

        fn release(mut self) {
            if let Some(tx) = self.release_tx.take() {
                let _ = tx.send(());
            }
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    impl Drop for ExclusiveDbLock {
        fn drop(&mut self) {
            if let Some(tx) = self.release_tx.take() {
                let _ = tx.send(());
            }
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    let budget = Duration::from_millis(80);
    let sandbox = TestSandbox::new("hn_x_open_nonblocking_locked_sqlite");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();
    let archive_settings = ArchiveSettings::default();

    // Seed HnStore with thread 8863
    let hn_ctx = profile.plugin_context_for(HN_PLUGIN_ID, &shell_settings);
    let hn_store = HnStore::new(hn_ctx.plugin_data_dir);
    let hn_tree = HnCommentTree {
        story: HnStory {
            id: 8863,
            title: "My YC app: Dropbox".to_string(),
            author: "dhouston".to_string(),
            score: 100,
            descendants: 0,
            created_utc: 1_700_000_000,
            url: None,
            domain: None,
            text_html: Some("Cached HN body".to_string()),
            item_type: "story".to_string(),
            dead: false,
            deleted: false,
            kids: Vec::new(),
        },
        roots: Vec::new(),
        fetched_at_unix: 1_700_000_000,
        source: "algolia".to_string(),
    };
    hn_store
        .save_thread(&hn_tree, true, &archive_settings)
        .expect("seed hn_store");
    let hn_db_path = hn_store.db_path().to_path_buf();

    // Seed both pinned and rolling XStore tiers with status 1234567890
    let x_ctx = profile.plugin_context_for(X_PLUGIN_ID, &shell_settings);
    let x_rolling_dir = x_ctx.rolling_cache_dir.clone();
    let x_store = XStore::from_settings_with_rolling_dir(
        &x_ctx.plugin_data_dir,
        &x_rolling_dir,
        &scry_plugin_x::XSettings::default(),
    );
    let x_post = XPost {
        status_id: 1_234_567_890,
        author: XAuthor {
            handle: "alice".to_string(),
            name: "Alice".to_string(),
            ..Default::default()
        },
        text: "Cached X post".to_string(),
        is_note_tweet: false,
        created_at_unix: now_unix_secs(),
        created_at_display: "now".to_string(),
        in_reply_to_status_id: None,
        in_reply_to_handle: None,
        in_reply_to_user_id: None,
        reposted_by: None,
        media: Vec::new(),
        quoted_post: None,
        reply_count: 0,
        repost_count: 0,
        like_count: 0,
        bookmark_count: 0,
        view_count: None,
        is_tombstone: false,
        poll: None,
        community_note: None,
        liked: false,
        reposted: false,
        bookmarked: false,
        possibly_sensitive: false,
        deleted: false,
    };
    let x_thread = ConversationThreadData {
        focal_status_id: 1_234_567_890,
        ancestors: Vec::new(),
        focal_post: Some(x_post.clone()),
        replies: Vec::new(),
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    x_store
        .ingest_thread(&x_thread, RetentionPolicy::default(), true, now_unix_secs())
        .expect("seed pinned x_store");
    let mut rolling_post = x_post.clone();
    rolling_post.status_id = 1_234_567_891;
    let rolling_thread = ConversationThreadData {
        focal_status_id: 1_234_567_891,
        ancestors: Vec::new(),
        focal_post: Some(rolling_post),
        replies: Vec::new(),
        reply_cursors: Vec::new(),
        bottom_cursor: None,
    };
    x_store
        .ingest_thread(
            &rolling_thread,
            RetentionPolicy::default(),
            false,
            now_unix_secs(),
        )
        .expect("seed rolling x_store");
    let mut x_db_paths = vec![x_store.db_path().to_path_buf()];
    let rolling_db = x_store.rolling_db_path().to_path_buf();
    if rolling_db != x_db_paths[0] {
        x_db_paths.push(rolling_db);
    }
    // Seed ForumStore with a vi-control thread
    let forum_ctx = profile.plugin_context_for(FORUM_PLUGIN_ID, &shell_settings);
    let forum_store = ForumStore::new(&forum_ctx.plugin_data_dir);
    let forum_page = scry_plugin_forum::model::forum::ForumThreadPage {
        site_id: "vi-control".to_string(),
        thread_id: 99_001,
        slug: "locked-sqlite-test".to_string(),
        title: "Locked SQLite Test Thread".to_string(),
        prefix: None,
        subforum_id: Some(12),
        subforum_title: Some("General".to_string()),
        current_page: 1,
        total_pages: 1,
        posts: vec![ForumPost {
            post_id: 1001,
            post_number: Some(1),
            page_number: 1,
            author: "tester".to_string(),
            author_id: Some(1),
            author_slug: "tester".to_string(),
            author_title: None,
            is_op: true,
            created_utc: 1_700_000_000,
            body_spans: Vec::new(),
            plain_text: "Cached forum post".to_string(),
            quotes: Vec::new(),
            media: Vec::new(),
            embeds: Vec::new(),
            spoilers: Vec::new(),
            reaction_summary: None,
        }],
        fetched_at_unix: 1_700_000_000,
    };
    let forum_thread = ForumThreadState::from_page(forum_page.clone());
    forum_store
        .save_thread(
            &forum_thread,
            "https://vi-control.net/community/threads/locked-sqlite-test.99001/",
            true,
            &archive_settings,
        )
        .expect("seed forum_store");
    let forum_db_path = forum_ctx.plugin_data_dir.join("forum_store.sqlite");

    // Seed RedditStore with submission "locked123"
    let reddit_ctx = profile.plugin_context_for(REDDIT_PLUGIN_ID, &shell_settings);
    let reddit_store = RedditStore::new(reddit_ctx.plugin_data_dir.clone());
    let reddit_tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "locked123".to_string(),
            fullname: "t3_locked123".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris".to_string(),
            title: "Locked Reddit Thread".to_string(),
            selftext: "Cached reddit body".to_string(),
            permalink: "/r/rust/comments/locked123/locked/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/locked123/locked/".to_string(),
            domain: "self.rust".to_string(),
            score: 10,
            num_comments: 0,
            created_utc: 1_700_000_000,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::SelfText,
            crosspost: None,
        },
        roots: Vec::new(),
    };
    reddit_store
        .save_thread(&reddit_tree, archive_settings, true, false, 1_700_000_000)
        .expect("seed reddit_store");
    let reddit_db_path = reddit_ctx.plugin_data_dir.join("reddit_store.sqlite");

    // Seed RssStore with "https://example.invalid/locked-feed.xml"
    let rss_ctx = profile.plugin_context_for(RSS_PLUGIN_ID, &shell_settings);
    let rss_store = RssStore::new(rss_ctx.plugin_data_dir.clone());
    let rss_feed_url = "https://example.invalid/locked-feed.xml".to_string();
    let rss_feed = RssFeed {
        url: rss_feed_url.clone(),
        title: "Locked RSS Feed".to_string(),
        site_url: Some("https://example.invalid".to_string()),
        description: Some("desc".to_string()),
        icon_url: None,
        last_fetched_ts: Some(1_700_000_000),
        is_archived: true,
        is_full_media: false,
        etag: None,
        last_modified: None,
    };
    let rss_entry = RssEntry {
        key: 1,
        feed_url: rss_feed_url.clone(),
        entry_id: "locked-entry-1".to_string(),
        title: "Locked RSS Entry".to_string(),
        author: Some("bob".to_string()),
        link: Some("https://example.invalid/locked-1".to_string()),
        published_ts: Some(1_700_000_000),
        summary: "Cached rss body".to_string(),
        content_text: "Cached rss body".to_string(),
        media_url: None,
        is_read: false,
    };
    rss_store
        .save_feed_and_entries(&rss_feed, &[rss_entry])
        .expect("seed rss_store");
    let rss_db_path = rss_store.db_path().to_path_buf();

    let all_db_paths: Vec<PathBuf> = std::iter::once(hn_db_path.clone())
        .chain(x_db_paths.iter().cloned())
        .chain([
            forum_db_path.clone(),
            reddit_db_path.clone(),
            rss_db_path.clone(),
        ])
        .collect();

    // 0. Boot ShellCore while all 5 SQLite plugin stores (HN, X, Forum, Reddit, RSS) are locked.
    let router = RuntimeRouter::new()
        .with_plugin(HnPlugin::new())
        .with_plugin(XPlugin::new())
        .with_plugin(ForumPlugin::new())
        .with_plugin(RedditPlugin::new())
        .with_plugin(RssPlugin::new());
    let lock_boot = ExclusiveDbLock::acquire(&all_db_paths);
    let t_boot = Instant::now();
    let (mut core, boot_fx) = ShellCore::boot(ShellBoot::new(profile, router));
    let boot_elapsed = t_boot.elapsed();
    lock_boot.release();
    let boot_budget = Duration::from_millis(400);
    assert!(
        boot_elapsed < boot_budget,
        "UI blocked for {boot_elapsed:?} during ShellCore::boot on locked HN/X/Forum/Reddit/RSS SQLite!"
    );
    let _ = boot_fx.plugin_tasks.collect_all().await;
    let win_id = core.workspace().focused_id().expect("focused window");

    // 1. Navigate to HN thread while hn_store.sqlite is exclusively locked.
    let lock_hn = ExclusiveDbLock::acquire(std::slice::from_ref(&hn_db_path));
    let t0 = Instant::now();
    let fx_hn_open = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("https://news.ycombinator.com/item?id=8863".to_string()),
    });
    let hn_open_elapsed = t0.elapsed();
    lock_hn.release();
    assert!(
        hn_open_elapsed < budget,
        "UI blocked for {hn_open_elapsed:?} while opening HN thread on locked hn_store.sqlite!"
    );

    // 2. Navigate to X post while both X SQLite tiers are exclusively locked.
    let lock_x = ExclusiveDbLock::acquire(&x_db_paths);
    let t1 = Instant::now();
    let fx_x_open = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("https://x.com/alice/status/1234567890".to_string()),
    });
    let x_open_elapsed = t1.elapsed();
    lock_x.release();
    assert!(
        x_open_elapsed < budget,
        "UI blocked for {x_open_elapsed:?} while opening X post on locked x_store.db!"
    );

    // 3. Deliver the background tasks' plugin messages while SQLite is exclusively locked.
    let hn_msgs = fx_hn_open.plugin_tasks.collect_all().await;
    let hn_msg_count = hn_msgs.len();
    let lock_hn2 = ExclusiveDbLock::acquire(std::slice::from_ref(&hn_db_path));
    let t2 = Instant::now();
    for msg in hn_msgs {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let hn_msg_elapsed = t2.elapsed();
    lock_hn2.release();
    assert!(
        hn_msg_elapsed < budget,
        "UI blocked for {hn_msg_elapsed:?} while handling {hn_msg_count} HN PluginMessage(s) on locked hn_store.sqlite!"
    );

    let x_msgs = fx_x_open.plugin_tasks.collect_all().await;
    let x_msg_count = x_msgs.len();
    let lock_x2 = ExclusiveDbLock::acquire(&x_db_paths);
    let t3 = Instant::now();
    for msg in x_msgs {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let x_msg_elapsed = t3.elapsed();
    lock_x2.release();
    assert!(
        x_msg_elapsed < budget,
        "UI blocked for {x_msg_elapsed:?} while handling {x_msg_count} X PluginMessage(s) on locked x_store.db!"
    );

    // 4. Deliver fresh network `HnMessage::ThreadFetched` and `ToggleArchiveThread` while locked.
    let hn_tab_id = core
        .workspace()
        .all_live_tab_ids()
        .into_iter()
        .find(|&tid| {
            core.router()
                .plugin_tabs::<HnPlugin>(HN_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .is_some()
        })
        .expect("hn tab id");
    let lock_hn3 = ExclusiveDbLock::acquire(std::slice::from_ref(&hn_db_path));
    let t4 = Instant::now();
    let fx_hn_fetched = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            HN_PLUGIN_ID,
            scry_plugin_hn::HnMessage::ThreadFetched {
                tab_id: hn_tab_id,
                story_id: 8863,
                result: Ok(hn_tree.clone()),
            },
        ),
    ));
    let fx_hn_toggle = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            HN_PLUGIN_ID,
            scry_plugin_hn::HnMessage::ToggleArchiveThread(hn_tab_id),
        ),
    ));
    let hn_fetched_elapsed = t4.elapsed();
    lock_hn3.release();
    assert!(
        hn_fetched_elapsed < budget,
        "UI blocked for {hn_fetched_elapsed:?} while handling HN ThreadFetched + ToggleArchiveThread (tab={hn_tab_id:?}) on locked hn_store.sqlite!"
    );
    for msg in fx_hn_fetched.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    for msg in fx_hn_toggle.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let hn_is_archived_after_toggle = core
        .router()
        .plugin_tabs::<HnPlugin>(HN_PLUGIN_ID)
        .and_then(|t| t.get(hn_tab_id))
        .expect("hn tab after toggle")
        .is_archived;
    assert!(
        !hn_is_archived_after_toggle,
        "HN ToggleArchiveThread should persist unarchived state after ThreadPersisted settles"
    );

    // 5. Deliver fresh network `XMessage::ConversationLoaded` (Ok & Err(NotFound)) and
    //    `UserProfileLoaded` while both X SQLite tiers are locked, then verify persisted state.
    let x_tab_id = core
        .workspace()
        .all_live_tab_ids()
        .into_iter()
        .find(|&tid| {
            core.router()
                .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .is_some()
        })
        .expect("x tab id");
    let fx_x_profile_open = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("https://x.com/alice".to_string()),
    });
    let _ = fx_x_profile_open.plugin_tasks.collect_all().await;
    let x_profile_tab_id = core
        .workspace()
        .all_live_tab_ids()
        .into_iter()
        .find(|&tid| tid != x_tab_id && core.router().plugin_tabs::<XPlugin>(X_PLUGIN_ID).and_then(|t| t.get(tid)).is_some())
        .expect("x profile tab id");

    let lock_x3 = ExclusiveDbLock::acquire(&x_db_paths);
    let t5 = Instant::now();
    let fx_x_loaded = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            X_PLUGIN_ID,
            scry_plugin_x::XMessage::ConversationLoaded {
                tab_id: x_tab_id,
                status_id: 1_234_567_890,
                result: Ok(Box::new(
                    scry_plugin_x::client::conversation::ConversationFetchOutcome {
                        thread: x_thread.clone(),
                        auth_recovery: None,
                    },
                )),
            },
        ),
    ));
    let fx_x_not_found = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            X_PLUGIN_ID,
            scry_plugin_x::XMessage::ConversationLoaded {
                tab_id: x_tab_id,
                status_id: 1_234_567_890,
                result: Err(scry_plugin_x::client::XClientError::NotFound),
            },
        ),
    ));
    let fx_x_profile = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            X_PLUGIN_ID,
            scry_plugin_x::XMessage::UserProfileLoaded {
                tab_id: x_profile_tab_id,
                expected_route: XRoute::UserProfile {
                    handle: "alice".to_string(),
                    tab: scry_plugin_x::model::route::UserProfileTab::Posts,
                },
                append_cursor: None,
                result: Ok(Box::new(scry_plugin_x::UserProfileFetchOutcome {
                    profile: scry_plugin_x::XUserProfile {
                        rest_id: "1".to_string(),
                        handle: "alice".to_string(),
                        name: "Alice".to_string(),
                        ..Default::default()
                    },
                    page: scry_plugin_x::TimelinePage {
                        posts: vec![x_post.clone()],
                        top_cursor: None,
                        bottom_cursor: None,
                        trends: Vec::new(),
                        resolved_location_name: None,
                    },
                    auth_recovery: None,
                })),
            },
        ),
    ));
    let x_loaded_elapsed = t5.elapsed();
    lock_x3.release();
    assert!(
        x_loaded_elapsed < budget,
        "UI blocked for {x_loaded_elapsed:?} while handling X ConversationLoaded/NotFound/UserProfileLoaded (tab={x_tab_id:?}) on locked x_store.db!"
    );
    for msg in fx_x_loaded.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    for msg in fx_x_not_found.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    for msg in fx_x_profile.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let x_tab_after = core
        .router()
        .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get(x_tab_id))
        .expect("x tab after persistence");
    assert!(
        x_tab_after.archive_state.is_archived,
        "X ConversationPersisted / PinnedThreadMarkedDeleted should preserve archived state"
    );

    // 6. Navigate to Forum thread and dispatch ThreadPageFetched + ToggleArchiveThread + ArchiveAllPages while locked.
    let lock_forum = ExclusiveDbLock::acquire(std::slice::from_ref(&forum_db_path));
    let t6 = Instant::now();
    let fx_forum_open = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("https://vi-control.net/community/threads/locked-sqlite-test.99001/".to_string()),
    });
    let forum_open_elapsed = t6.elapsed();
    lock_forum.release();
    assert!(
        forum_open_elapsed < budget,
        "UI blocked for {forum_open_elapsed:?} while opening Forum thread on locked forum_store.sqlite!"
    );
    let _ = fx_forum_open.plugin_tasks.collect_all().await;
    let forum_tab_id = core
        .workspace()
        .all_live_tab_ids()
        .into_iter()
        .find(|&tid| {
            core.router()
                .plugin_tabs::<ForumPlugin>(FORUM_PLUGIN_ID)
                .and_then(|t| t.get(tid))
                .is_some()
        })
        .expect("forum tab id");
    let lock_forum2 = ExclusiveDbLock::acquire(std::slice::from_ref(&forum_db_path));
    let t7 = Instant::now();
    let fx_forum_fetched = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            FORUM_PLUGIN_ID,
            scry_plugin_forum::ForumMessage::ThreadPageFetched {
                tab_id: forum_tab_id,
                route: ForumRoute::Thread {
                    site_id: "vi-control".to_string(),
                    thread_id: 99_001,
                    slug: "locked-sqlite-test".to_string(),
                    page: 1,
                    focus_post_id: None,
                },
                append: false,
                result: Ok(forum_page),
            },
        ),
    ));
    let fx_forum_toggle = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            FORUM_PLUGIN_ID,
            scry_plugin_forum::ForumMessage::ToggleArchiveThread(forum_tab_id),
        ),
    ));
    let fx_forum_archive_all = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            FORUM_PLUGIN_ID,
            scry_plugin_forum::ForumMessage::ArchiveAllPages(forum_tab_id),
        ),
    ));
    let forum_msg_elapsed = t7.elapsed();
    lock_forum2.release();
    assert!(
        forum_msg_elapsed < budget,
        "UI blocked for {forum_msg_elapsed:?} while handling Forum ThreadPageFetched/ToggleArchiveThread/ArchiveAllPages (tab={forum_tab_id:?}) on locked forum_store.sqlite!"
    );
    for msg in fx_forum_fetched.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    for msg in fx_forum_toggle.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    for msg in fx_forum_archive_all.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let forum_is_archived = core
        .router()
        .plugin_tabs::<ForumPlugin>(FORUM_PLUGIN_ID)
        .and_then(|t| t.get(forum_tab_id))
        .expect("forum tab after persistence")
        .is_archived;
    assert!(
        forum_is_archived,
        "Forum ArchiveAllPages should leave thread archived after ThreadPersisted settles"
    );

    // 7. Navigate to Reddit thread and RSS feed while their SQLite stores are exclusively locked,
    //    then settle background tasks and verify both tabs opened and hydrated.
    let lock_reddit = ExclusiveDbLock::acquire(std::slice::from_ref(&reddit_db_path));
    let t8 = Instant::now();
    let fx_reddit_open = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some("https://www.reddit.com/r/rust/comments/locked123/locked/".to_string()),
    });
    let reddit_open_elapsed = t8.elapsed();
    lock_reddit.release();
    assert!(
        reddit_open_elapsed < budget,
        "UI blocked for {reddit_open_elapsed:?} while opening Reddit thread on locked reddit_store.sqlite!"
    );
    for msg in fx_reddit_open.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let reddit_tab = core
        .workspace()
        .all_live_tab_ids()
        .into_iter()
        .find_map(|tid| {
            core.router()
                .plugin_tabs::<RedditPlugin>(REDDIT_PLUGIN_ID)
                .and_then(|t| t.get(tid))
        })
        .expect("Reddit tab should be opened by SubmitUrl");
    assert!(
        reddit_tab.thread.is_some(),
        "Reddit tab should hydrate cached thread off-thread once lock is released"
    );

    let lock_rss = ExclusiveDbLock::acquire(std::slice::from_ref(&rss_db_path));
    let t9 = Instant::now();
    let fx_rss_open = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win_id),
        url: Some(format!("rss:{rss_feed_url}")),
    });
    let rss_open_elapsed = t9.elapsed();
    lock_rss.release();
    assert!(
        rss_open_elapsed < budget,
        "UI blocked for {rss_open_elapsed:?} while opening RSS feed on locked rss_store.sqlite!"
    );
    for msg in fx_rss_open.plugin_tasks.collect_all().await {
        let _ = core.dispatch(ShellAction::PluginMessage(msg));
    }
    let rss_tab = core
        .workspace()
        .all_live_tab_ids()
        .into_iter()
        .find_map(|tid| {
            core.router()
                .plugin_tabs::<RssPlugin>(RSS_PLUGIN_ID)
                .and_then(|t| t.get(tid))
        })
        .expect("RSS tab should be opened by SubmitUrl");
    assert!(
        rss_tab.feed.is_some(),
        "RSS tab should hydrate cached feed off-thread once lock is released"
    );
}
