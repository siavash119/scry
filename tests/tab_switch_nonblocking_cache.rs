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
