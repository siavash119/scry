//! Integration tests for `scry-plugin-reddit` covering loopback HTTP fixtures (all 6 submission
//! media shapes, nested comments, `/api/morechildren.json`, 429/403 challenge recovery), two-tier
//! SQLite `RedditStore` (`RollingCache` vs `ThreadArchive` + `archive_all_visited_threads`),
//! declarative `SettingsSectionSpec` + `SettingsSearch`, `FeedItem` projection, and headless egui
//! view rendering.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use scry_core::{AuthRecoveryKind, TimestampDisplayMode};
use scry_plugin_reddit::model::comment::FlatCommentEntry;
use scry_plugin_reddit::model::settings::DEFAULT_REDDIT_USER_AGENT;
use scry_plugin_reddit::model::submission::parse_submission_listing;
use scry_plugin_reddit::{
    RedditClient, RedditClientError, RedditCommentTree, RedditCore, RedditListingSort,
    RedditMediaKind, RedditRoute, RedditSettings, RedditStore, RedditSubmission, RedditTabSession,
    reddit_cookie_domain_specs,
};
use scry_runtime::cookies::SharedCookieStore;
use scry_runtime::{PluginCore, RetentionPolicy, is_cache_stale};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn fixture_listing_json() -> String {
    serde_json::json!({
        "kind": "Listing",
        "data": {
            "after": "t3_nextpage",
            "children": [
                {
                    "kind": "t3",
                    "data": {
                        "id": "img1",
                        "subreddit": "rust",
                        "author": "ferris",
                        "title": "Direct image post",
                        "selftext": "",
                        "permalink": "/r/rust/comments/img1/direct_image_post/",
                        "url": "https://i.redd.it/example.png",
                        "domain": "i.redd.it",
                        "score": 120,
                        "num_comments": 14,
                        "created_utc": 1700000100.0,
                        "is_self": false,
                        "over_18": false,
                        "spoiler": false,
                        "post_hint": "image"
                    }
                },
                {
                    "kind": "t3",
                    "data": {
                        "id": "gal1",
                        "subreddit": "rust",
                        "author": "gallery_op",
                        "title": "Multi-image gallery",
                        "selftext": "",
                        "permalink": "/r/rust/comments/gal1/multi_image_gallery/",
                        "url": "https://www.reddit.com/gallery/gal1",
                        "domain": "reddit.com",
                        "score": 95,
                        "num_comments": 8,
                        "created_utc": 1700000200.0,
                        "is_self": false,
                        "is_gallery": true,
                        "gallery_data": {
                            "items": [
                                {"media_id": "m1", "caption": "First"},
                                {"media_id": "m2", "caption": "Second"}
                            ]
                        },
                        "media_metadata": {
                            "m1": {"s": {"u": "https://i.redd.it/m1.jpg", "x": 800, "y": 600}},
                            "m2": {"s": {"u": "https://i.redd.it/m2.jpg", "x": 800, "y": 600}}
                        }
                    }
                },
                {
                    "kind": "t3",
                    "data": {
                        "id": "vid1",
                        "subreddit": "rust",
                        "author": "video_op",
                        "title": "v.redd.it video clip",
                        "selftext": "",
                        "permalink": "/r/rust/comments/vid1/video_clip/",
                        "url": "https://v.redd.it/clip99",
                        "domain": "v.redd.it",
                        "score": 210,
                        "num_comments": 33,
                        "created_utc": 1700000300.0,
                        "is_self": false,
                        "is_video": true,
                        "secure_media": {
                            "reddit_video": {
                                "fallback_url": "https://v.redd.it/clip99/DASH_720.mp4",
                                "hls_url": "https://v.redd.it/clip99/HLSPlaylist.m3u8",
                                "duration": 12
                            }
                        }
                    }
                },
                {
                    "kind": "t3",
                    "data": {
                        "id": "xpost1",
                        "subreddit": "rust",
                        "author": "crossposter",
                        "title": "Crosspost wrapper",
                        "selftext": "",
                        "permalink": "/r/rust/comments/xpost1/crosspost_wrapper/",
                        "url": "https://www.reddit.com/r/programming/comments/orig9/original_title/",
                        "domain": "reddit.com",
                        "score": 55,
                        "num_comments": 4,
                        "created_utc": 1700000400.0,
                        "is_self": false,
                        "crosspost_parent_list": [
                            {
                                "id": "orig9",
                                "subreddit": "programming",
                                "author": "orig_author",
                                "title": "Original thread title",
                                "selftext": "Original body",
                                "permalink": "/r/programming/comments/orig9/original_title/",
                                "url": "https://www.reddit.com/r/programming/comments/orig9/original_title/",
                                "domain": "self.programming",
                                "score": 900,
                                "num_comments": 120,
                                "created_utc": 1699999000.0,
                                "is_self": true
                            }
                        ]
                    }
                },
                {
                    "kind": "t3",
                    "data": {
                        "id": "ext1",
                        "subreddit": "rust",
                        "author": "linker",
                        "title": "External article &amp; notes",
                        "selftext": "",
                        "permalink": "/r/rust/comments/ext1/external_article/",
                        "url": "https://blog.rust-lang.org/release.html",
                        "domain": "blog.rust-lang.org",
                        "score": 400,
                        "num_comments": 50,
                        "created_utc": 1700000500.0,
                        "is_self": false
                    }
                },
                {
                    "kind": "t3",
                    "data": {
                        "id": "nsfw1",
                        "subreddit": "rust",
                        "author": "spoiler_op",
                        "title": "NSFW spoiler image",
                        "selftext": "",
                        "permalink": "/r/rust/comments/nsfw1/nsfw_spoiler/",
                        "url": "https://i.redd.it/secret.png",
                        "domain": "i.redd.it",
                        "score": 12,
                        "num_comments": 2,
                        "created_utc": 1700000600.0,
                        "is_self": false,
                        "over_18": true,
                        "spoiler": true,
                        "post_hint": "image"
                    }
                }
            ]
        }
    })
    .to_string()
}

fn fixture_thread_json() -> String {
    serde_json::json!([
        {
            "kind": "Listing",
            "data": {
                "children": [
                    {
                        "kind": "t3",
                        "data": {
                            "id": "abc123",
                            "subreddit": "rust",
                            "author": "op_user",
                            "title": "Main discussion thread",
                            "selftext": "Check out **bold** and [docs](https://doc.rust-lang.org) and r/rust!",
                            "permalink": "/r/rust/comments/abc123/main_discussion_thread/",
                            "url": "https://www.reddit.com/r/rust/comments/abc123/main_discussion_thread/",
                            "domain": "self.rust",
                            "score": 300,
                            "num_comments": 3,
                            "created_utc": 1700001000.0,
                            "is_self": true
                        }
                    }
                ]
            }
        },
        {
            "kind": "Listing",
            "data": {
                "children": [
                    {
                        "kind": "t1",
                        "data": {
                            "id": "c1",
                            "parent_id": "t3_abc123",
                            "author": "alice",
                            "body": "Top-level comment",
                            "score": 42,
                            "created_utc": 1700001100.0,
                            "is_submitter": false,
                            "replies": {
                                "kind": "Listing",
                                "data": {
                                    "children": [
                                        {
                                            "kind": "t1",
                                            "data": {
                                                "id": "c2",
                                                "parent_id": "t1_c1",
                                                "author": "op_user",
                                                "body": "OP reply",
                                                "score": 15,
                                                "created_utc": 1700001200.0,
                                                "is_submitter": true,
                                                "replies": ""
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    },
                    {
                        "kind": "more",
                        "data": {
                            "id": "m_stub_1",
                            "parent_id": "t3_abc123",
                            "count": 2,
                            "depth": 0,
                            "children": ["c3", "c4"]
                        }
                    }
                ]
            }
        }
    ])
    .to_string()
}

fn fixture_morechildren_json() -> String {
    serde_json::json!({
        "json": {
            "data": {
                "things": [
                    {
                        "kind": "t1",
                        "data": {
                            "id": "c3",
                            "parent_id": "t3_abc123",
                            "author": "charlie",
                            "body": "Expanded via morechildren",
                            "score": 9,
                            "created_utc": 1700001300.0,
                            "is_submitter": false
                        }
                    },
                    {
                        "kind": "t1",
                        "data": {
                            "id": "c4",
                            "parent_id": "t1_c3",
                            "author": "dana",
                            "body": "Nested under expanded comment",
                            "score": 3,
                            "created_utc": 1700001400.0,
                            "is_submitter": false
                        }
                    }
                ]
            }
        }
    })
    .to_string()
}

async fn spawn_fixture_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            hits_bg.fetch_add(1, Ordering::Relaxed);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");

                let (status, content_type, extra_hdr, body) =
                    if path.starts_with("/r/rust/hot/") {
                        ("200 OK", "application/json", "", fixture_listing_json())
                    } else if path.starts_with("/r/rust/hot.json")
                        || path.starts_with("/r/shreddit_html/hot.json")
                    {
                        (
                            "403 Forbidden",
                            "text/html",
                            "",
                            "<html>Whoa there, pardner!</html>".to_string(),
                        )
                    } else if path.starts_with("/r/shreddit_html/hot/")
                        && path.contains("after=t3_cursor_2")
                    {
                        (
                            "200 OK",
                            "text/html; charset=utf-8",
                            "",
                            r#"<shreddit-post id="t3_sh3" post-title="Page 2 post" author="page2_op" subreddit-prefixed-name="r/shreddit_html" permalink="/r/shreddit_html/comments/sh3/page_2/" content-href="https://blog.rust-lang.org/" domain="blog.rust-lang.org" score="12" comment-count="1" created-timestamp="2026-12-01T14:00:00+00:00" post-type="link"></shreddit-post>"#
                                .to_string(),
                        )
                    } else if path.starts_with("/r/shreddit_html/hot/") {
                        (
                            "200 OK",
                            "text/html; charset=utf-8",
                            "",
                            r#"<!DOCTYPE html><html><body>
                            <shreddit-feed more-posts-cursor="t3_cursor_2">
                              <shreddit-post id="t3_ad999" post-title="Promoted ad" author="brand" is-promoted="true" score="1" comment-count="0"></shreddit-post>
                              <shreddit-post id="t3_sh1" post-title="Rust 1.99 &amp; Shreddit HTML" author="ferris_dev" subreddit-prefixed-name="r/shreddit_html" permalink="/r/shreddit_html/comments/sh1/rust_199/" content-href="https://www.reddit.com/r/shreddit_html/comments/sh1/rust_199/" domain="self.shreddit_html" score="420" comment-count="37" created-timestamp="2026-12-01T12:00:00+00:00" post-type="text"><div slot="text-body"><p>Scraped body &amp; text</p></div></shreddit-post>
                              <shreddit-post id="t3_sh2" post-title="Image post" author="pic_op" subreddit-prefixed-name="r/shreddit_html" permalink="/r/shreddit_html/comments/sh2/image_post/" content-href="https://i.redd.it/pic.png" domain="i.redd.it" score="88" comment-count="5" created-timestamp="2026-12-01T13:00:00+00:00" post-type="image" nsfw="true"></shreddit-post>
                            </shreddit-feed></body></html>"#
                                .to_string(),
                        )
                    } else if path.starts_with("/svc/shreddit/community-more-posts/hot/") {
                        (
                            "200 OK",
                            "text/html; charset=utf-8",
                            "",
                            r#"<shreddit-post id="t3_sh3" post-title="Page 2 post" author="page2_op" subreddit-prefixed-name="r/shreddit_html" permalink="/r/shreddit_html/comments/sh3/page_2/" content-href="https://blog.rust-lang.org/" domain="blog.rust-lang.org" score="12" comment-count="1" created-timestamp="2026-12-01T14:00:00+00:00" post-type="link"></shreddit-post>"#
                                .to_string(),
                        )
                    } else if path.starts_with("/r/old_html/hot/") {
                        (
                            "200 OK",
                            "text/html; charset=utf-8",
                            "",
                            r#"<html><body>
                              <div class="thing id-t3_old1 link" data-fullname="t3_old1" data-subreddit="old_html" data-author="classic_user" data-permalink="/r/old_html/comments/old1/classic_post/" data-url="https://example.org/post" data-domain="example.org" data-score="77" data-comments-count="9" data-timestamp="1700000000000">
                                <a class="title may-blank" href="https://example.org/post">Classic Old Reddit Post</a>
                              </div>
                              <span class="next-button"><a href="https://old.reddit.com/r/old_html/?count=25&amp;after=t3_old1">next</a></span>
                            </body></html>"#
                                .to_string(),
                        )
                    } else if path.starts_with("/r/interstitial/hot/") {
                        (
                            "200 OK",
                            "text/html; charset=utf-8",
                            "",
                            "<!DOCTYPE html><html><head><title>Reddit</title></head><body><script>/* challenge */</script></body></html>"
                                .to_string(),
                        )
                    } else if path.starts_with("/r/rust/comments/abc123.json") {
                        ("200 OK", "application/json", "", fixture_thread_json())
                    } else if path.starts_with("/api/morechildren.json") {
                        (
                            "200 OK",
                            "application/json",
                            "",
                            fixture_morechildren_json(),
                        )
                    } else if path.starts_with("/r/ratelimit/") {
                        (
                            "429 Too Many Requests",
                            "text/plain",
                            "Retry-After: 5\r\n",
                            "Too Many Requests".to_string(),
                        )
                    } else if path.starts_with("/r/private_sub/") {
                        (
                            "403 Forbidden",
                            "text/html",
                            "",
                            "<html><title>Just a moment...</title>cf-browser-verification</html>"
                                .to_string(),
                        )
                    } else {
                        ("404 Not Found", "application/json", "", "{}".to_string())
                    };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\n{extra_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    (format!("http://{addr}"), hits)
}

#[tokio::test]
async fn test_loopback_listing_all_six_media_shapes_and_morechildren() {
    let (base_url, hits) = spawn_fixture_server().await;
    let cookies =
        SharedCookieStore::in_memory_with_specs("reddit.com", &reddit_cookie_domain_specs());
    let client = RedditClient::with_base_url(&base_url, cookies, 100, false);

    // 1. Subreddit listing with all 6 media shapes
    let route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let page = client
        .fetch_listing(&route, None, DEFAULT_REDDIT_USER_AGENT, false, false)
        .await
        .expect("listing fetch succeeds");

    assert_eq!(page.after.as_deref(), Some("t3_nextpage"));
    assert_eq!(page.submissions.len(), 6);
    assert!(matches!(
        page.submissions[0].media,
        RedditMediaKind::Image { .. }
    ));
    assert!(matches!(
        page.submissions[1].media,
        RedditMediaKind::Gallery { ref items } if items.len() == 2
    ));
    assert!(matches!(
        page.submissions[2].media,
        RedditMediaKind::Video { duration_secs: Some(12), .. }
    ));
    assert_eq!(
        page.submissions[3]
            .crosspost
            .as_ref()
            .map(|c| c.id.as_str()),
        Some("orig9")
    );
    assert!(matches!(
        page.submissions[4].media,
        RedditMediaKind::ExternalLink { .. }
    ));
    assert_eq!(page.submissions[4].title, "External article & notes");
    assert!(page.submissions[5].over_18 && page.submissions[5].spoiler);

    // 2. Thread with nested comment + more stub + /api/morechildren.json expansion
    let thread_route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "abc123".to_string(),
        slug: None,
        comment_id: None,
        sort: None,
    };
    let mut tree = client
        .fetch_thread(&thread_route, DEFAULT_REDDIT_USER_AGENT, false, false)
        .await
        .expect("thread fetch succeeds");
    assert_eq!(tree.submission.id, "abc123");
    assert_eq!(tree.roots.len(), 2);

    // Collapse c1 and verify c2 is hidden while reporting 1 hidden descendant
    let mut collapsed = HashSet::new();
    collapsed.insert("c1".to_string());
    let flat_collapsed = tree.flatten_visible(&collapsed);
    assert_eq!(flat_collapsed.len(), 2); // c1 (collapsed) + m_stub_1
    match &flat_collapsed[0] {
        FlatCommentEntry::Comment {
            comment,
            collapsed,
            hidden_descendants,
            has_replies,
        } => {
            assert_eq!(comment.id, "c1");
            assert!(*collapsed);
            assert_eq!(*hidden_descendants, 1);
            assert!(*has_replies);
        }
        other => panic!("expected collapsed comment, got {other:?}"),
    }

    // Expand `more` stub via loopback `/api/morechildren.json`
    let expanded = client
        .fetch_more_children(
            &tree.submission.fullname,
            &["c3".to_string(), "c4".to_string()],
            0,
            DEFAULT_REDDIT_USER_AGENT,
            false,
            false,
        )
        .await
        .expect("morechildren succeeds");
    assert!(tree.replace_more_stub("m_stub_1", expanded));

    let flat_all = tree.flatten_visible(&HashSet::new());
    // c1 (depth 0), c2 (depth 1), c3 (depth 0), c4 (nested under t1_c3 -> depth 1)
    assert_eq!(flat_all.len(), 4);
    match &flat_all[3] {
        FlatCommentEntry::Comment { comment, .. } => {
            assert_eq!(comment.id, "c4");
            assert_eq!(comment.depth, 1, "c4 should be nested under c3 at depth 1");
        }
        other => panic!("expected nested comment c4, got {other:?}"),
    }

    // 3. 429 rate-limit backoff & 403 Cloudflare challenge -> AuthRecoveryState
    let rl_route = RedditRoute::Subreddit {
        subreddit: "ratelimit".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let err_429 = client
        .fetch_listing(&rl_route, None, DEFAULT_REDDIT_USER_AGENT, false, false)
        .await
        .expect_err("expected 429 error");
    assert!(matches!(err_429, RedditClientError::RateLimited { .. }));

    let priv_route = RedditRoute::Subreddit {
        subreddit: "private_sub".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let err_403 = client
        .fetch_listing(&priv_route, None, DEFAULT_REDDIT_USER_AGENT, false, false)
        .await
        .expect_err("expected 403 challenge error");
    assert!(matches!(
        err_403,
        RedditClientError::AuthRecovery(ref st) if st.kind == AuthRecoveryKind::CloudflareChallenge
    ));
    assert!(hits.load(Ordering::Relaxed) >= 5);
}

#[test]
fn test_two_tier_store_archive_all_and_retention_policy_serde() {
    let sandbox = scry_core::TestSandbox::new("reddit_store");
    let store = RedditStore::new(sandbox.path().to_path_buf());

    let p1: RetentionPolicy =
        serde_json::from_str("\"RollingWithArchived\"").expect("RollingWithArchived");
    let p2: RetentionPolicy = serde_json::from_str("\"ArchivedOnly\"").expect("ArchivedOnly");
    assert_eq!(p1, RetentionPolicy::RollingWithArchived);
    assert_eq!(p2, RetentionPolicy::ArchivedOnly);
    assert_eq!(p1.label(), "Rolling Cache + Archived");
    assert_eq!(p2.label(), "Archived Only");

    // Save 3 threads; archive thread #1 -> thread #1 survives both age and size eviction
    let unlimited = scry_core::ArchiveSettings {
        retention_policy: RetentionPolicy::RollingWithArchived,
        rolling_max_age_days: 0,
        rolling_max_size_mib: 0,
        archive_full_media_by_default: false,
    };
    let day = 86_400i64;
    let now = 1_700_000_100i64;
    let timestamps = [now - 40 * day, now - 40 * day, now];
    for (idx, id) in ["t1", "t2", "t3"].into_iter().enumerate() {
        let tree = RedditCommentTree {
            submission: RedditSubmission {
                id: id.to_string(),
                fullname: format!("t3_{id}"),
                subreddit: "rust".to_string(),
                author: "ferris".to_string(),
                title: format!("Thread {id}"),
                selftext: "body".repeat(200),
                permalink: format!("/r/rust/comments/{id}/"),
                url: format!("https://www.reddit.com/r/rust/comments/{id}/"),
                domain: "self.rust".to_string(),
                score: 10,
                num_comments: 0,
                created_utc: 1_700_000_000 + idx as i64,
                over_18: false,
                spoiler: false,
                stickied: false,
                locked: false,
                archived: false,
                flair_text: None,
                media: RedditMediaKind::SelfText,
                crosspost: None,
            },
            roots: Vec::new(),
        };
        let is_arch = id == "t1";
        store
            .save_thread(&tree, unlimited, is_arch, false, timestamps[idx])
            .expect("save thread");
    }

    // Age prune (30 days): t1 (archived, 40d old) survives; t2 (rolling, 40d old) evicted; t3 (rolling, now) kept.
    store
        .prune_rolling_cache_with_budget_bytes(30, 0, now)
        .expect("age prune");

    let stats = store.stats();
    assert_eq!(stats.archived_threads, 1);
    assert_eq!(stats.rolling_threads, 1);

    let rec1 = store
        .load_thread("t1")
        .expect("load t1 ok")
        .expect("t1 archived survives");
    assert_eq!(rec1.tree.submission.id, "t1");
    assert!(rec1.archived);
    assert!(!is_cache_stale(
        rec1.cached_at_unix,
        0,
        rec1.cached_at_unix + 9999
    ));
    assert!(is_cache_stale(
        rec1.cached_at_unix,
        5,
        rec1.cached_at_unix + 301
    ));
    assert!(
        store.load_thread("t2").expect("load t2 ok").is_none(),
        "t2 evicted from rolling"
    );
    assert!(
        store.load_thread("t3").expect("load t3 ok").is_some(),
        "t3 newest in rolling"
    );
}

#[test]
fn test_settings_sections_and_card_projection_sensitive_blur() {
    let core = RedditCore::new();
    assert!(
        core.cookie_store().is_some(),
        "RedditCore must expose SharedCookieStore for Session & Privacy cookie import"
    );
    let sections = core.settings_sections();
    assert_eq!(sections.len(), 4);
    assert_eq!(sections[0].id, "reading");
    assert_eq!(sections[0].label, "Reading");
    assert_eq!(sections[1].id, "session");
    assert_eq!(sections[1].label, "Session & Auth");
    assert_eq!(sections[2].id, "storage");
    assert_eq!(sections[2].label, "Archiving & Storage");
    assert_eq!(sections[3].id, "filters");
    assert_eq!(sections[3].label, "Filters");

    // Verify SettingsSearch can find "Inherit Global Archiving & Rolling Cache" inside Reddit's storage spec
    let storage_spec = core.settings_section_spec("storage");
    let spec_lower = format!("{storage_spec:?}").to_ascii_lowercase();
    assert!(
        spec_lower.contains("inherit global archiving & rolling cache"),
        "expected Inherit Global Archiving & Rolling Cache toggle in storage settings spec: {spec_lower}"
    );
    assert!(
        !spec_lower.contains("pinned"),
        "must use Archived terminology, never Pinned"
    );

    // Verify NSFW blur card projection respects revealed_sensitive
    let page = parse_submission_listing(
        &serde_json::from_str(&fixture_listing_json()).expect("valid fixture"),
    );
    let mut sess = RedditTabSession {
        listing: Some(page),
        ..Default::default()
    };
    let settings = RedditSettings::default();
    let cards = sess.project_cards(&settings, TimestampDisplayMode::Relative);
    assert_eq!(cards.len(), 6);
    let nsfw_card = &cards[5].1;
    assert!(
        nsfw_card
            .media_grid
            .as_ref()
            .is_some_and(|g| g.sensitive_blurred),
        "NSFW submission should be blurred before reveal"
    );

    sess.revealed_sensitive.insert("nsfw1".to_string());
    let cards_after = sess.project_cards(&settings, TimestampDisplayMode::Relative);
    assert!(
        cards_after[5]
            .1
            .media_grid
            .as_ref()
            .is_some_and(|g| !g.sensitive_blurred),
        "NSFW submission should unblur after reveal"
    );

    // Verify `;stub` filter collapses matching submission into a 1-line stub card
    let mut stub_settings = RedditSettings {
        filter_rules: scry_plugin_reddit::model::settings::parse_reddit_filter_rules_text(
            "Direct image;stub",
        ),
        ..Default::default()
    };
    let _ = &mut stub_settings;
    let stub_cards = sess.project_cards(&stub_settings, TimestampDisplayMode::Relative);
    assert!(
        stub_cards[0].1.is_stub,
        "matching ;stub rule should project a collapsed stub card"
    );
    sess.revealed_stubs.insert("sub:img1".to_string());
    let revealed_cards = sess.project_cards(&stub_settings, TimestampDisplayMode::Relative);
    assert!(
        !revealed_cards[0].1.is_stub,
        "revealed stub should expand back to full submission card"
    );

    // Verify *italic* and ~~strike~~ in shared parse_markdown_spans
    let md_spans: Vec<scry_core::RichTextSpan<String>> = scry_core::parse_markdown_spans(
        "Hello *italic* and ~~struck~~ world",
        |_| None,
    );
    let rendered: String = md_spans.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(rendered, "Hello italic and struck world");
    assert!(
        md_spans
            .iter()
            .any(|s| s.text == "struck" && s.style == scry_core::RichTextStyle::Muted)
    );
}

#[cfg(feature = "egui")]
#[test]
fn test_egui_reddit_view_headless_listing_and_thread_render() {
    use scry_core::{ImageScalingMode, KeyModifiers, PluginTabStore, ScrollPrefs, TabId};
    use scry_egui::{AppPalette, EguiViewContext, PluginView};
    use scry_plugin_reddit::egui_view::RedditEguiView;
    use scry_runtime::{MediaStore, PluginSnapshot, PluginTopology, ShellWorkspace};

    let core = RedditCore::new();
    let mut view = RedditEguiView::new();
    let tab_id: TabId = 1;
    let route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };

    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route.clone();
    sess.listing = Some(parse_submission_listing(
        &serde_json::from_str(&fixture_listing_json()).expect("valid fixture"),
    ));
    sess.last_refreshed_unix = Some(1_700_000_999);

    let workspace = ShellWorkspace::new();
    let media = MediaStore::new();
    let snap = PluginSnapshot {
        tabs: &tabs,
        topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
        media: &media,
    };

    let egui_ctx = egui::Context::default();
    let mut emitted = Vec::new();
    let mut out = egui_ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let vctx = EguiViewContext {
                is_private: false,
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
            view.ui(ui, &core, tab_id, &route, snap, &vctx, &mut |m| {
                emitted.push(m);
            });
        });
    });
    out.textures_delta.clear();
}

#[test]
fn test_reddit_scroll_intents_for_jk_gg_g_page_collapse_and_search() {
    use scry_core::{PluginTabStore, TabId};
    use scry_runtime::{
        MediaStore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ScrollAlignMode, ScrollOp, ShellWorkspace,
    };

    let mut core = RedditCore::new();
    let tab_id: TabId = 42;
    let route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };

    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route.clone();
    sess.listing = Some(parse_submission_listing(
        &serde_json::from_str(&fixture_listing_json()).expect("valid fixture"),
    ));
    sess.stream.viewport_height = 600.0;

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // 1. j (focus_next) -> FocusStep { is_down: true }
    let out_j = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_NEXT.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));
    assert!(matches!(
        out_j.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 1,
            mode: ScrollAlignMode::FocusStep { is_down: true },
            ..
        })
    ));

    // 2. k (focus_prev) -> FocusStep { is_down: false }
    let out_k = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_PREV.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(0));
    assert!(matches!(
        out_k.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 0,
            mode: ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));

    // 3. G (jump_last) -> SnapBottom; gg (jump_first) -> SnapTop
    let out_end = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_BOTTOM.to_string()),
    );
    assert!(matches!(
        out_end.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::SnapBottom)
    ));
    let out_top = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOP.to_string()),
    );
    assert!(matches!(
        out_top.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::SnapTop)
    ));

    // 4. scroll_down / page_down -> ScrollBy
    let out_scroll = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_SCROLL_DOWN.to_string()),
    );
    assert!(matches!(
        out_scroll.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::ScrollBy(d)) if *d > 0.0
    ));

    // 5. In-page search -> SearchStatus + AlignEdge { align_top: true }
    let out_search = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::SearchQueryChanged {
            tab_id,
            query: "gallery".to_string(),
        },
    );
    let snap = scry_runtime::PluginSnapshot {
        tabs: &tabs,
        topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
        media: &media,
    };
    assert_eq!(core.search_status(tab_id, "gallery", snap).match_count, 1);
    assert!(matches!(
        out_search.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 1,
            mode: ScrollAlignMode::AlignEdge { align_top: true },
            ..
        })
    ));

    // 6. Comment collapse -> CollapsedCard then ExpandedCard scroll intent
    let thread_val: serde_json::Value =
        serde_json::from_str(&fixture_thread_json()).expect("valid thread fixture");
    if let Some(sess) = tabs.get_mut(tab_id) {
        sess.thread = RedditCommentTree::from_thread_json(&thread_val);
        sess.listing = None;
    }
    let out_col = core.update(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        scry_plugin_reddit::RedditMessage::ToggleCollapseComment {
            tab_id,
            comment_id: "c1".to_string(),
        },
    );
    assert!(matches!(
        out_col.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 1,
            mode: ScrollAlignMode::CollapsedCard,
            ..
        })
    ));
}

#[test]
fn test_reddit_nested_replies_hl_navigation_and_deep_comment_anti_squish() {
    use scry_core::{
        CompiledKeybinds, CompiledPluginKeybinds, PluginTabStore, ShellCommand, TabId,
        default_stream_keybind_specs,
    };
    use scry_runtime::{
        MediaStore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ScrollOp, ShellWorkspace,
    };

    // 1. Verify h/l have zero ShellCommand collisions and belong to SharedKeybind
    let shared = default_stream_keybind_specs();
    let compiled = CompiledPluginKeybinds::compile(&shared, &std::collections::HashMap::new());
    let shell_compiled = CompiledKeybinds::<ShellCommand>::default();
    assert!(
        compiled
            .detect_shell_collisions("__reddit__", &shell_compiled)
            .is_empty(),
        "h/l stream comment-level keybinds must not collide with ShellCommand"
    );

    // 2. Test l (deeper) and h (parent) navigation + uncollapse-on-l
    let mut core = RedditCore::new();
    let tab_id: TabId = 77;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let thread_val: serde_json::Value =
        serde_json::from_str(&fixture_thread_json()).expect("valid thread fixture");
    let sess = tabs.entry_or_default(tab_id, false);
    sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
    sess.thread = RedditCommentTree::from_thread_json(&thread_val);
    sess.stream.focused_idx = 0; // OP submission

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // l from OP (0) -> c1 (1)
    let out1 = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_NEST_CHILD.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));
    assert!(matches!(
        out1.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem { item_key: 1, .. })
    ));

    // j from c1 (1) stays on the same root level (skips child c2=2, focuses root sibling m_stub_1=3)
    let out_j_sib = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_NEXT.to_string()),
    );
    assert_eq!(
        tabs.get(tab_id).map(|s| s.stream.focused_idx),
        Some(3),
        "j on top-level comment c1 must jump to root sibling (3), skipping nested child c2 (2)"
    );
    assert!(matches!(
        out_j_sib.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem { item_key: 3, .. })
    ));

    // k from root sibling (3) returns to c1 (1)
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_PREV.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));

    // l from c1 (1) -> c2 (2)
    let out2 = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_NEST_CHILD.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(2));
    assert!(matches!(
        out2.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem { item_key: 2, .. })
    ));

    // h from c2 (2) -> c1 (1)
    let out3 = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_NEST_PARENT.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));
    assert!(matches!(
        out3.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem { item_key: 1, .. })
    ));

    // Collapse c1, then press l -> uncollapses c1 and focuses c2 (2)
    if let Some(s) = tabs.get_mut(tab_id) {
        s.collapsed_comments.insert("c1".to_string());
    }
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_NEST_CHILD.to_string()),
    );
    assert!(
        !tabs
            .get(tab_id)
            .is_some_and(|s| s.collapsed_comments.contains("c1")),
        "l on collapsed comment must uncollapse it"
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(2));

    // 3. Anti-squish: deep comment (depth 9) gets `↳ L9` badge and capped visual nesting depth <= 5
    let deep_comment = scry_plugin_reddit::RedditComment {
        id: "deep9".to_string(),
        fullname: "t1_deep9".to_string(),
        parent_id: "t1_deep8".to_string(),
        author: "deep_user".to_string(),
        body: "Very deep reply".to_string(),
        score: 7,
        created_utc: 1_700_002_000,
        depth: 9,
        is_submitter: false,
        distinguished: None,
        stickied: false,
        author_flair: None,
        permalink: String::new(),
        inline_media: Vec::new(),
    };
    let spec = scry_plugin_reddit::project_comment_card(
        &deep_comment,
        false,
        0,
        false,
        &RedditSettings::default(),
        TimestampDisplayMode::Relative,
        false,
        false,
    );
    assert!(
        spec.footer_pills.is_empty(),
        "leaf comment with no replies must not render a '− Collapse' button"
    );
    assert!(spec.nesting_depth <= 5, "visual depth must be capped <= 5");
    assert!(
        spec.header_items.iter().any(|h| matches!(
            h,
            scry_plugin_reddit::RedditHeaderItem::Badge { label, .. } if label == "↳ L9"
        )),
        "deep comment beyond visual cap must carry `↳ L9` depth badge"
    );
}

#[tokio::test]
async fn test_subreddit_html_scraping_shreddit_old_reddit_pagination_and_interstitial_recovery() {
    let (base_url, _) = spawn_fixture_server().await;
    let cookies =
        SharedCookieStore::in_memory_with_specs("reddit.com", &reddit_cookie_domain_specs());
    let client = RedditClient::with_base_url(&base_url, cookies, 100, false);

    // 1. Shreddit SSR HTML scraping (never hits hot.json, skips promoted ads, parses pagination cursor)
    let sh_route = RedditRoute::Subreddit {
        subreddit: "shreddit_html".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let page1 = client
        .fetch_listing(&sh_route, None, DEFAULT_REDDIT_USER_AGENT, false, false)
        .await
        .expect("shreddit HTML scrape succeeds without hot.json");
    assert_eq!(page1.submissions.len(), 2, "promoted ad must be skipped");
    assert_eq!(page1.submissions[0].id, "sh1");
    assert_eq!(page1.submissions[0].title, "Rust 1.99 & Shreddit HTML");
    assert_eq!(page1.submissions[0].selftext, "Scraped body & text");
    assert_eq!(page1.submissions[0].score, 420);
    assert_eq!(page1.submissions[0].num_comments, 37);
    assert!(page1.submissions[1].over_18);
    assert!(matches!(
        page1.submissions[1].media,
        RedditMediaKind::Image { .. }
    ));
    assert_eq!(page1.after.as_deref(), Some("t3_cursor_2"));

    // 2. Page 2 via /svc/shreddit/community-more-posts/hot/ HTML fragment
    let page2 = client
        .fetch_listing(
            &sh_route,
            page1.after.as_deref(),
            DEFAULT_REDDIT_USER_AGENT,
            false,
            false,
        )
        .await
        .expect("community-more-posts HTML pagination succeeds");
    assert_eq!(page2.submissions.len(), 1);
    assert_eq!(page2.submissions[0].id, "sh3");
    assert_eq!(page2.submissions[0].title, "Page 2 post");

    // 3. Classic Old Reddit HTML scraping
    let old_route = RedditRoute::Subreddit {
        subreddit: "old_html".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let old_page = client
        .fetch_listing(&old_route, None, DEFAULT_REDDIT_USER_AGENT, false, false)
        .await
        .expect("old reddit HTML scrape succeeds");
    assert_eq!(old_page.submissions.len(), 1);
    assert_eq!(old_page.submissions[0].id, "old1");
    assert_eq!(old_page.submissions[0].title, "Classic Old Reddit Post");
    assert_eq!(old_page.submissions[0].score, 77);
    assert_eq!(old_page.after.as_deref(), Some("t3_old1"));

    // 4. Empty JS interstitial shell surfaces AuthRecoveryKind::MissingSession (never silently empty)
    let gate_route = RedditRoute::Subreddit {
        subreddit: "interstitial".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let err = client
        .fetch_listing(&gate_route, None, DEFAULT_REDDIT_USER_AGENT, false, false)
        .await
        .expect_err("interstitial shell must return AuthRecovery");
    assert!(matches!(
        err,
        RedditClientError::AuthRecovery(ref st) if st.kind == AuthRecoveryKind::MissingSession
    ));
}

#[test]
fn test_subreddit_html_uses_old_reddit_full_listing_and_clean_flair_and_thumb() {
    let cookies =
        SharedCookieStore::in_memory_with_specs("reddit.com", &reddit_cookie_domain_specs());
    let prod_client = RedditClient::new(cookies, 100, false);

    // 1. Default production client must target old.reddit.com for subreddit HTML scraping
    //    so initial loads get ~25 posts instead of Shreddit's ~2-3 SSR above-the-fold stubs.
    let page1_url = prod_client.subreddit_html_url("rust", RedditListingSort::Hot, None, None);
    assert_eq!(page1_url, "https://old.reddit.com/r/rust/hot/");

    let page2_url =
        prod_client.subreddit_html_url("rust", RedditListingSort::Hot, None, Some("t3_1ycltw1"));
    assert_eq!(
        page2_url,
        "https://old.reddit.com/r/rust/hot/?count=25&after=t3_1ycltw1"
    );

    let top_week_page2_url = prod_client.subreddit_html_url(
        "rust",
        RedditListingSort::Top,
        Some(scry_plugin_reddit::RedditTimeRange::Week),
        Some("t3_1ycltw1"),
    );
    assert_eq!(
        top_week_page2_url,
        "https://old.reddit.com/r/rust/top/?t=week&count=25&after=t3_1ycltw1"
    );

    // 2. Old Reddit HTML with linkflairlabel + protocol-relative thumbnail must keep title clean,
    //    capture flair_text separately, and normalize //b.thumbs.redditmedia.com/... to https://.
    let html = r#"
<div class="thing id-t3_abc123 link" data-fullname="t3_abc123" data-author="rice_user" data-subreddit="unixporn" data-permalink="/r/unixporn/comments/abc123/xfce_desktop/" data-url="https://www.reddit.com/gallery/abc123" data-domain="old.reddit.com" data-score="142" data-comments-count="19" data-timestamp="1796411654000" data-nsfw="false" data-spoiler="false">
  <a class="thumbnail may-blank" href="https://www.reddit.com/gallery/abc123"><img src="//b.thumbs.redditmedia.com/sample_thumb.jpg" width="70" height="52" alt=""></a>
  <div class="entry unvoted">
    <p class="title">
      <span class="linkflairlabel" title="Screenshot">Screenshot</span>
      <a class="title may-blank" href="https://www.reddit.com/gallery/abc123">[XFCE] CDE-ish ThinkPad desktop</a>
    </p>
  </div>
</div>
<span class="next-button"><a href="https://old.reddit.com/r/unixporn/hot/?count=25&amp;after=t3_abc123">next &rsaquo;</a></span>
"#;
    let parsed = scry_plugin_reddit::model::html_scrape::parse_subreddit_html(html, "unixporn")
        .expect("old reddit html must parse");
    assert_eq!(parsed.submissions.len(), 1);
    let post = &parsed.submissions[0];
    assert_eq!(post.title, "[XFCE] CDE-ish ThinkPad desktop");
    assert_eq!(post.flair_text.as_deref(), Some("Screenshot"));
    assert!(!post.over_18, "data-nsfw=\"false\" must not mark post as NSFW");
    assert!(!post.spoiler, "data-spoiler=\"false\" must not mark post as spoiler");
    assert!(!post.stickied, "non-stickied post must not be marked stickied");
    assert_eq!(parsed.after.as_deref(), Some("t3_abc123"));
    match &post.media {
        RedditMediaKind::ExternalLink { thumb_url, .. } => {
            assert_eq!(
                thumb_url.as_deref(),
                Some("https://b.thumbs.redditmedia.com/sample_thumb.jpg")
            );
        }
        other => panic!("expected ExternalLink with thumbnail, got {other:?}"),
    }
}

fn build_deep_thread_fixture() -> RedditCommentTree {
    let json = serde_json::json!([
        {
            "kind": "Listing",
            "data": {
                "children": [
                    {
                        "kind": "t3",
                        "data": {
                            "id": "sub99",
                            "subreddit": "rust",
                            "author": "op_author",
                            "title": "Deep thread nav test",
                            "selftext": "OP body",
                            "permalink": "/r/rust/comments/sub99/deep_thread_nav_test/",
                            "url": "https://www.reddit.com/r/rust/comments/sub99/deep_thread_nav_test/",
                            "domain": "self.rust",
                            "score": 100,
                            "num_comments": 5,
                            "created_utc": 1700001000.0,
                            "is_self": true
                        }
                    }
                ]
            }
        },
        {
            "kind": "Listing",
            "data": {
                "children": [
                    {
                        "kind": "t1",
                        "data": {
                            "id": "c1",
                            "parent_id": "t3_sub99",
                            "author": "alice",
                            "body": "Root comment 1",
                            "score": 50,
                            "created_utc": 1700001100.0,
                            "permalink": "/r/rust/comments/sub99/deep_thread_nav_test/c1/",
                            "replies": {
                                "kind": "Listing",
                                "data": {
                                    "children": [
                                        {
                                            "kind": "t1",
                                            "data": {
                                                "id": "c1a",
                                                "parent_id": "t1_c1",
                                                "author": "bob",
                                                "body": "Child 1a",
                                                "score": 20,
                                                "created_utc": 1700001200.0,
                                                "permalink": "",
                                                "replies": ""
                                            }
                                        },
                                        {
                                            "kind": "t1",
                                            "data": {
                                                "id": "c1b",
                                                "parent_id": "t1_c1",
                                                "author": "carol",
                                                "body": "Child 1b",
                                                "score": 10,
                                                "created_utc": 1700001250.0,
                                                "permalink": "/r/rust/comments/sub99/deep_thread_nav_test/c1b/",
                                                "replies": ""
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    },
                    {
                        "kind": "t1",
                        "data": {
                            "id": "c2",
                            "parent_id": "t3_sub99",
                            "author": "dave",
                            "body": "Root comment 2",
                            "score": 30,
                            "created_utc": 1700001300.0,
                            "permalink": "/r/rust/comments/sub99/deep_thread_nav_test/c2/",
                            "replies": {
                                "kind": "Listing",
                                "data": {
                                    "children": [
                                        {
                                            "kind": "t1",
                                            "data": {
                                                "id": "c2a",
                                                "parent_id": "t1_c2",
                                                "author": "eve",
                                                "body": "Child 2a",
                                                "score": 5,
                                                "created_utc": 1700001400.0,
                                                "permalink": "/r/rust/comments/sub99/deep_thread_nav_test/c2a/",
                                                "replies": ""
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }
                ]
            }
        }
    ]);
    RedditCommentTree::from_thread_json(&json).expect("valid deep thread fixture")
}

#[test]
fn test_reddit_unified_thread_nav_dfs_jk_c_shift_c_d_and_t() {
    use scry_core::{NavAction, PluginTabStore, TabId};
    use scry_runtime::{
        MediaStore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ScrollAlignMode, ScrollOp, ShellWorkspace,
    };

    let mut core = RedditCore::new();
    let tab_id: TabId = 88;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
    sess.thread = Some(build_deep_thread_fixture());
    sess.stream.focused_idx = 0;

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    let fire = |core: &mut RedditCore,
                tabs: &mut PluginTabStore<RedditTabSession>,
                media: &mut MediaStore,
                action: &str| {
        core.on_event(
            ctx,
            PluginStateRef {
                tabs,
                topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
                media,
            },
            PluginEvent::KeybindAction(action.to_string()),
        )
    };

    // Visible DFS order: 0=OP, 1=c1, 2=c1a, 3=c1b, 4=c2, 5=c2a
    // 1. J / K walk full-thread visible DFS pre-order and clamp at boundaries
    for expected in 1usize..=5 {
        let out = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_NEXT_NESTED);
        assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(expected));
        assert!(matches!(
            out.scroll_intents.first().map(|i| &i.op),
            Some(ScrollOp::AlignItem {
                item_key,
                mode: ScrollAlignMode::FocusStep { is_down: true },
                ..
            }) if *item_key == expected as u64
        ));
    }
    // Clamp at last visible item (5)
    let out_clamp_end = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_NEXT_NESTED);
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(5));
    assert!(out_clamp_end.scroll_intents.is_empty());

    // K walks backward through DFS pre-order
    let out_k1 = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_PREV_NESTED);
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(4));
    assert!(matches!(
        out_k1.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 4,
            mode: ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));

    // 2. `c` on nested comment `c1a` (idx 2) toggles ONLY `c1a`, keeping `c1` expanded
    if let Some(s) = tabs.get_mut(tab_id) {
        s.stream.focused_idx = 2;
    }
    let out_c_local = fire(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::STREAM_ACTION_TOGGLE_POST_NESTING,
    );
    assert!(tabs.get(tab_id).is_some_and(|s| s.collapsed_comments.contains("c1a")));
    assert!(tabs.get(tab_id).is_some_and(|s| !s.collapsed_comments.contains("c1")));
    assert!(matches!(
        out_c_local.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 2,
            mode: ScrollAlignMode::CollapsedCard,
            ..
        })
    ));
    // Uncollapse c1a again with `c`
    let _ = fire(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::STREAM_ACTION_TOGGLE_POST_NESTING,
    );
    assert!(tabs.get(tab_id).is_some_and(|s| !s.collapsed_comments.contains("c1a")));

    // 3. `C` (`Shift+c`) on nested comment `c1a` (idx 2) collapses top-level root `c1` and moves focus to `c1` (idx 1)
    let out_cap_c = fire(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::STREAM_ACTION_TOGGLE_ROOT_NESTING,
    );
    assert!(tabs.get(tab_id).is_some_and(|s| s.collapsed_comments.contains("c1")));
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));
    assert!(matches!(
        out_cap_c.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 1,
            mode: ScrollAlignMode::CollapsedCard,
            ..
        })
    ));

    // 4. `c` on OP (idx 0): since c2 is still expanded, collapses ALL top-level comments (c1 + c2);
    // pressing `c` again expands ALL top-level comments!
    if let Some(s) = tabs.get_mut(tab_id) {
        s.stream.focused_idx = 0;
    }
    let out_op_c1 = fire(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::STREAM_ACTION_TOGGLE_POST_NESTING,
    );
    assert!(tabs.get(tab_id).is_some_and(|s| {
        s.collapsed_comments.contains("c1") && s.collapsed_comments.contains("c2")
    }));
    assert!(matches!(
        out_op_c1.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 0,
            mode: ScrollAlignMode::CollapsedCard,
            ..
        })
    ));
    let out_op_c2 = fire(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::STREAM_ACTION_TOGGLE_POST_NESTING,
    );
    assert!(tabs.get(tab_id).is_some_and(|s| {
        !s.collapsed_comments.contains("c1") && !s.collapsed_comments.contains("c2")
    }));
    assert!(matches!(
        out_op_c2.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 0,
            mode: ScrollAlignMode::ExpandedCard,
            ..
        })
    ));

    // 5. `T` opens focused comment's canonical permalink in a child tab (`NavAction::OpenNew`)
    // 5a: explicit permalink on `c1` (idx 1)
    if let Some(s) = tabs.get_mut(tab_id) {
        s.stream.focused_idx = 1;
    }
    let out_t1 = fire(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::STREAM_ACTION_JUMP_TO_NESTED_POST,
    );
    assert!(matches!(
        out_t1.nav_actions.as_slice(),
        [(
            Some(tid),
            NavAction::OpenNew {
                route: RedditRoute::Thread {
                    subreddit,
                    submission_id,
                    comment_id: Some(cid),
                    ..
                },
                ..
            }
        )] if *tid == tab_id && subreddit == "rust" && submission_id == "sub99" && cid == "c1"
    ));

    // 5b: empty permalink fallback on `c1a` (idx 2) -> `/r/rust/comments/sub99/_/c1a/`
    if let Some(s) = tabs.get_mut(tab_id) {
        s.stream.focused_idx = 2;
    }
    let out_t2 = fire(
        &mut core,
        &mut tabs,
        &mut media,
        scry_core::STREAM_ACTION_JUMP_TO_NESTED_POST,
    );
    assert!(matches!(
        out_t2.nav_actions.as_slice(),
        [(
            Some(tid),
            NavAction::OpenNew {
                route: RedditRoute::Thread {
                    subreddit,
                    submission_id,
                    slug: Some(slug),
                    comment_id: Some(cid),
                    ..
                },
                ..
            }
        )] if *tid == tab_id
            && subreddit == "rust"
            && submission_id == "sub99"
            && slug == "_"
            && cid == "c1a"
    ));

    // 6. `d` collapse-and-advance priority:
    // 6a: on `c1` (idx 1, has next sibling `c2` which shifts from idx 4 -> idx 2 after collapsing c1)
    if let Some(s) = tabs.get_mut(tab_id) {
        s.stream.focused_idx = 1;
    }
    let out_d1 = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_CLOSE_NESTED);
    assert!(tabs.get(tab_id).is_some_and(|s| s.collapsed_comments.contains("c1")));
    assert_eq!(
        tabs.get(tab_id).map(|s| s.stream.focused_idx),
        Some(2),
        "after collapsing c1, next sibling c2 shifts from index 4 to index 2"
    );
    assert!(matches!(
        out_d1.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 2,
            mode: ScrollAlignMode::FocusStep { is_down: true },
            ..
        })
    ));

    // 6b: on `c2a` (only child of `c2`, now at idx 3 -> no siblings, advances to parent `c2` at idx 2)
    if let Some(s) = tabs.get_mut(tab_id) {
        s.stream.focused_idx = 3;
    }
    let out_d2 = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_CLOSE_NESTED);
    assert!(tabs.get(tab_id).is_some_and(|s| s.collapsed_comments.contains("c2a")));
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(2));
    assert!(matches!(
        out_d2.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 2,
            mode: ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));

    // 6c: uncollapse c1 so c1a (2) and c1b (3) are visible; `d` on `c1b` (last sibling) -> prev sibling `c1a` (2)
    if let Some(s) = tabs.get_mut(tab_id) {
        s.collapsed_comments.remove("c1");
        s.stream.focused_idx = 3; // c1b
    }
    let out_d3 = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_CLOSE_NESTED);
    assert!(tabs.get(tab_id).is_some_and(|s| s.collapsed_comments.contains("c1b")));
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(2));
    assert!(matches!(
        out_d3.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 2,
            mode: ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));

    // 6d: single top-level comment (remove c2): `G` lands on `c1` (1), NOT its deepest child `c1ai` (3)
    if let Some(s) = tabs.get_mut(tab_id) {
        if let Some(tree) = s.thread.as_mut() {
            tree.roots.truncate(1);
        }
        s.collapsed_comments.clear();
        s.stream.focused_idx = 0;
    }
    let out_g_end = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_BOTTOM);
    assert_eq!(
        tabs.get(tab_id).map(|s| s.stream.focused_idx),
        Some(1),
        "G in a Reddit thread must land on the last top-level comment (1), not its deepest nested child (3)"
    );
    assert!(matches!(
        out_g_end.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 1,
            mode: ScrollAlignMode::FocusStep { is_down: true },
            ..
        })
    ));

    // `d` on `c1` advances to OP (0)
    let out_d4 = fire(&mut core, &mut tabs, &mut media, scry_core::STREAM_ACTION_CLOSE_NESTED);
    assert!(tabs.get(tab_id).is_some_and(|s| s.collapsed_comments.contains("c1")));
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(0));
    assert!(matches!(
        out_d4.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem {
            item_key: 0,
            mode: ScrollAlignMode::FocusStep { is_down: false },
            ..
        })
    ));
}

#[test]
fn test_reddit_giphy_posts_inline_comment_gifs_and_media_store_display() {
    use scry_core::{MediaExpansionMode, PluginTabStore, TabId, TimestampDisplayMode};
    use scry_plugin_reddit::{
        RedditCore, RedditMediaKind, RedditMessage, RedditSettings, RedditSubmission,
        RedditTabSession, is_gif_url, project_comment_card, project_submission_card,
        resolve_giphy_urls,
    };
    use scry_runtime::{MediaStore, PluginCore, PluginStateRef, PluginTopology, PluginUpdateContext, ShellWorkspace};

    // 1. Giphy URL resolution across page, embed, and CDN forms
    assert_eq!(
        resolve_giphy_urls("https://giphy.com/gifs/cat-typing-JIX9t2j0ZTN9S"),
        Some((
            "https://media.giphy.com/media/JIX9t2j0ZTN9S/giphy.gif".to_string(),
            "https://media.giphy.com/media/JIX9t2j0ZTN9S/200w.gif".to_string(),
        ))
    );
    assert_eq!(
        resolve_giphy_urls("https://giphy.com/embed/abc12345"),
        Some((
            "https://media.giphy.com/media/abc12345/giphy.gif".to_string(),
            "https://media.giphy.com/media/abc12345/200w.gif".to_string(),
        ))
    );
    assert!(is_gif_url("https://giphy.com/gifs/cat-typing-JIX9t2j0ZTN9S"));

    // 2. Old Reddit HTML scraping classifies Giphy submission as animated Image tile
    let giphy_html = r#"
<div class="thing id-t3_gph1 link" data-fullname="t3_gph1" data-author="gif_op" data-subreddit="gifs" data-permalink="/r/gifs/comments/gph1/cat/" data-url="https://giphy.com/gifs/cat-typing-JIX9t2j0ZTN9S" data-domain="giphy.com" data-score="99" data-comments-count="4" data-timestamp="1796411654000">
  <a class="thumbnail may-blank" href="https://giphy.com/gifs/cat-typing-JIX9t2j0ZTN9S"><img src="//b.thumbs.redditmedia.com/gph1.jpg" width="70" height="52" alt=""></a>
  <div class="entry unvoted"><p class="title"><a class="title may-blank" href="https://giphy.com/gifs/cat-typing-JIX9t2j0ZTN9S">Cat typing fast</a></p></div>
</div>
"#;
    let parsed_html = scry_plugin_reddit::model::html_scrape::parse_subreddit_html(giphy_html, "gifs")
        .expect("giphy old reddit html must parse");
    assert_eq!(parsed_html.submissions.len(), 1);
    match &parsed_html.submissions[0].media {
        RedditMediaKind::Image { url, thumb_url, .. } => {
            assert_eq!(url, "https://media.giphy.com/media/JIX9t2j0ZTN9S/giphy.gif");
            assert_eq!(
                thumb_url.as_deref(),
                Some("https://b.thumbs.redditmedia.com/gph1.jpg")
            );
        }
        other => panic!("expected Giphy Image media, got {other:?}"),
    }
    let sub_spec = project_submission_card(
        &parsed_html.submissions[0],
        &RedditSettings::default(),
        TimestampDisplayMode::Relative,
        &std::collections::HashSet::new(),
        MediaExpansionMode::Thumbnail,
        false,
        false,
        false,
    );
    let sub_grid = sub_spec.media_grid.expect("Giphy submission must project media_grid");
    assert!(sub_grid.tiles[0].is_gif);
    assert_eq!(sub_grid.tiles[0].badge.as_deref(), Some("▶ GIF"));

    // 3. JSON submission Giphy classification
    let sub_json = serde_json::json!({
        "id": "gph2",
        "subreddit": "gifs",
        "author": "gif_op2",
        "title": "JSON Giphy post",
        "url": "https://giphy.com/gifs/reaction-JIX9t2j0ZTN9S",
        "domain": "giphy.com",
        "is_self": false
    });
    let sub_from_json = RedditSubmission::from_json_data(&sub_json).expect("valid json sub");
    assert!(matches!(
        sub_from_json.media,
        RedditMediaKind::Image { ref url, .. } if url == "https://media.giphy.com/media/JIX9t2j0ZTN9S/giphy.gif"
    ));

    // 4. Inline comment Giphy (`![gif](giphy|ID|downsized)`) + `media_metadata` inline image
    let comment_json = serde_json::json!({
        "id": "cm_gif",
        "name": "t1_cm_gif",
        "parent_id": "t3_gph1",
        "author": "memer",
        "body": "Look at this:\n\n![gif](giphy|JIX9t2j0ZTN9S|downsized)\n\n![img](img999)",
        "score": 42,
        "created_utc": 1700000100,
        "depth": 0,
        "media_metadata": {
            "img999": {
                "e": "Image",
                "s": { "u": "https://preview.redd.it/inline_pic.png?auto=webp&amp;s=abc", "x": 640, "y": 480 },
                "p": [{ "u": "https://preview.redd.it/inline_thumb.png?width=108&amp;s=def", "x": 108, "y": 81 }]
            }
        }
    });
    let comment = scry_plugin_reddit::model::comment::parse_comment_data(&comment_json, 0)
        .expect("comment must parse");
    assert_eq!(comment.body, "Look at this:");
    assert_eq!(comment.inline_media.len(), 2);
    assert!(comment.inline_media.iter().any(|m| {
        m.is_gif && m.url == "https://media.giphy.com/media/JIX9t2j0ZTN9S/giphy.gif"
    }));
    assert!(comment.inline_media.iter().any(|m| {
        !m.is_gif && m.url == "https://preview.redd.it/inline_pic.png?auto=webp&s=abc"
    }));

    let c_spec = project_comment_card(
        &comment,
        false,
        0,
        false,
        &RedditSettings::default(),
        TimestampDisplayMode::Relative,
        false,
        false,
    );
    let c_grid = c_spec
        .media_grid
        .expect("comment with inline Giphy/image must project media_grid");
    assert_eq!(c_grid.tiles.len(), 2);
    assert!(c_grid.tiles.iter().any(|t| t.is_gif));

    // 5. MediaFetched registers bytes in MediaStore & ActivateMediaTile / ToggleMediaZoom update expansion
    let mut core = RedditCore::new();
    let tab_id: TabId = 77;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let _ = tabs.entry_or_default(tab_id, false);
    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // Tiny valid 1x1 GIF89a payload
    let gif_bytes = vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255, 0x2c,
        0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3b,
    ];
    let gif_url = "https://media.giphy.com/media/JIX9t2j0ZTN9S/giphy.gif".to_string();
    let key = scry_plugin_reddit::core::reddit_media_key(tab_id, false, &gif_url);
    let _ = core.update(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        RedditMessage::MediaFetched {
            tab_id,
            key: key.clone(),
            url: gif_url.clone(),
            is_orig: false,
            bytes: Some(gif_bytes),
        },
    );
    assert!(media.has_private_bytes(&key));
    assert_eq!(
        tabs.get(tab_id).and_then(|s| s.media_key_for_url(&gif_url)),
        Some(key)
    );

    // ActivateMediaTile expands Thumbnail -> Fit, ToggleMediaZoom toggles Fit -> FullResolution
    let _ = core.update(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        RedditMessage::ActivateMediaTile {
            tab_id,
            item_key: 0,
            attachment_idx: 0,
            full_url: gif_url.clone(),
            is_video: false,
        },
    );
    assert_eq!(
        tabs.get(tab_id)
            .map(|s| s.stream.media_expansion_mode(0, None)),
        Some(MediaExpansionMode::Fit)
    );

    let _ = core.update(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        RedditMessage::ToggleMediaZoom {
            tab_id,
            item_key: 0,
            attachment_idx: 0,
            full_url: gif_url,
        },
    );
    assert_eq!(
        tabs.get(tab_id)
            .map(|s| s.stream.media_expansion_mode(0, None)),
        Some(MediaExpansionMode::FullResolution)
    );
}

#[test]
fn test_reddit_flat_chronological_thread_mode_parent_jumps_and_toggle() {
    use scry_core::{PluginTabStore, TabId, TimestampDisplayMode};
    use scry_plugin_reddit::{
        RedditCore, RedditLinkTarget, RedditMessage, RedditSettings, RedditTabSession,
        RedditThreadViewMode,
    };
    use scry_runtime::{
        MediaStore, PluginCore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ShellWorkspace,
    };

    let mut core = RedditCore::new();
    let tab_id: TabId = 88;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    // build_deep_thread_fixture has comments with timestamps:
    //   c1 (1010), c1a (1020), c1ai (1030), c1b (1040), c2 (1050)
    // Re-stamp c2 to 1005 so chronological order (c2, c1, c1a, c1ai, c1b) differs from DFS order!
    let mut tree = build_deep_thread_fixture();
    if let Some(scry_plugin_reddit::RedditCommentNode::Comment { comment, .. }) =
        tree.roots.get_mut(1)
    {
        comment.created_utc = 1_700_000_005;
    }
    sess.thread = Some(tree);

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // Default is Flat: project_thread_tree returns None; pressing `v` toggles to Threaded and back to Flat.
    assert_eq!(
        tabs.get(tab_id)
            .map(|s| s.effective_thread_view_mode(&core.settings)),
        Some(RedditThreadViewMode::Flat)
    );
    assert!(
        tabs.get(tab_id)
            .and_then(|s| s.project_thread_tree(&core.settings, TimestampDisplayMode::Relative))
            .is_none(),
        "Flat mode must delegate to flat project_cards rendering"
    );

    // Press `v` (`toggle_thread_mode`) -> switches to Threaded mode
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction("toggle_thread_mode".to_string()),
    );
    assert_eq!(
        tabs.get(tab_id)
            .map(|s| s.effective_thread_view_mode(&core.settings)),
        Some(RedditThreadViewMode::Threaded)
    );
    assert!(
        tabs.get(tab_id)
            .and_then(|s| s.project_thread_tree(&core.settings, TimestampDisplayMode::Relative))
            .is_some()
    );

    // Press `v` again -> switches back to Flat chronological mode
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction("toggle_thread_mode".to_string()),
    );
    assert_eq!(
        tabs.get(tab_id)
            .map(|s| s.effective_thread_view_mode(&core.settings)),
        Some(RedditThreadViewMode::Flat)
    );
    assert!(
        tabs.get(tab_id)
            .and_then(|s| s.project_thread_tree(&core.settings, TimestampDisplayMode::Relative))
            .is_none(),
        "Flat mode must delegate to flat project_cards rendering"
    );

    // Verify chronological ordering: OP (sub99), c2 (1005), c1, c1a, c1b, c2a
    let cards = tabs
        .get(tab_id)
        .expect("tab exists")
        .project_cards(&core.settings, TimestampDisplayMode::Relative);
    let keys: Vec<&str> = cards.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, vec!["sub:sub99", "c:c2", "c:c1", "c:c1a", "c:c1b", "c:c2a"]);
    for (_, spec) in &cards {
        assert_eq!(spec.nesting_depth, 0, "all flat cards must have nesting_depth 0");
    }

    // Verify c2a (idx 5) carries a clickable parent jump link to c2 (idx 1)
    let has_parent_jump = cards[5].1.body_spans.iter().any(|sp| {
        matches!(
            &sp.link,
            Some(RedditLinkTarget::JumpToComment(pid)) if pid == "c2"
        )
    });
    assert!(has_parent_jump, "flat comment must include clickable parent jump link");

    // In Flat mode, `G` lands on the last chronological card (5)
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_BOTTOM.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(5));

    // Clicking parent jump link to `c2` jumps focus to idx 1 and records origin (5) in jump_list
    let _ = core.update(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        RedditMessage::OpenLink {
            tab_id,
            target: RedditLinkTarget::JumpToComment("c2".to_string()),
        },
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));

    // Ctrl+o returns to idx 5
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_JUMP_BACK.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(5));

    // Settings default round-trip
    let _ = core.update(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        RedditMessage::SetDefaultThreadViewMode(RedditThreadViewMode::Flat),
    );
    assert_eq!(core.settings.thread_view_mode, RedditThreadViewMode::Flat);
    let ser = serde_json::to_string(&core.settings).expect("serialize settings");
    let de: RedditSettings = serde_json::from_str(&ser).expect("deserialize settings");
    assert_eq!(de.thread_view_mode, RedditThreadViewMode::Flat);
}

#[test]
fn test_reddit_flat_mode_inline_reply_nesting_c_shift_c_d_h_l() {
    use scry_core::{
        PluginTabStore, STREAM_ACTION_CLOSE_NESTED, STREAM_ACTION_JUMP_TO_NESTED_POST,
        STREAM_ACTION_NEST_CHILD, STREAM_ACTION_NEST_PARENT, STREAM_ACTION_TOGGLE_POST_NESTING,
        STREAM_ACTION_TOGGLE_ROOT_NESTING, TabId, TimestampDisplayMode,
    };
    use scry_plugin_reddit::{
        RedditCore, RedditLinkTarget, RedditTabSession, RedditThreadViewMode,
    };
    use scry_runtime::{
        MediaStore, PluginCore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ShellWorkspace,
    };

    let mut core = RedditCore::new();
    let tab_id: TabId = 89;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    // build_deep_thread_fixture: c1 -> (c1a, c1b), c2 -> (c2a)
    // Add a grandchild c1a_child under c1a so we can test 2-level inline nesting + Shift+C!
    let mut tree = build_deep_thread_fixture();
    if let Some(scry_plugin_reddit::RedditCommentNode::Comment { replies, .. }) =
        tree.roots.first_mut()
        && let Some(scry_plugin_reddit::RedditCommentNode::Comment {
            replies: c1a_replies,
            ..
        }) = replies.first_mut()
    {
        c1a_replies.push(scry_plugin_reddit::RedditCommentNode::Comment {
            comment: scry_plugin_reddit::RedditComment {
                id: "c1ai".to_string(),
                fullname: "t1_c1ai".to_string(),
                parent_id: "t1_c1a".to_string(),
                author: "grandchild_author".to_string(),
                body: "Grandchild reply to c1a".to_string(),
                score: 7,
                created_utc: 1_700_000_060,
                depth: 2,
                is_submitter: false,
                distinguished: None,
                permalink: "/r/rust/comments/sub99/_/c1ai/".to_string(),
                stickied: false,
                author_flair: None,
                inline_media: Vec::new(),
            },
            replies: Vec::new(),
        });
    }
    sess.thread = Some(tree);
    sess.thread_view_mode = Some(RedditThreadViewMode::Flat);

    let ws = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };
    let mut send_key = |core: &mut RedditCore,
                        tabs: &mut PluginTabStore<RedditTabSession>,
                        action_id: &str| {
        let state = PluginStateRef {
            tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
            media: &mut media,
        };
        core.on_event(
            ctx,
            state,
            PluginEvent::KeybindAction(action_id.to_string()),
        )
    };

    // Initially nothing is expanded inline -> project_thread_tree returns None; c1 has clickable
    // ToggleFlatReplies footer pill.
    assert!(
        tabs.get(tab_id)
            .and_then(|s| s.project_thread_tree(&core.settings, TimestampDisplayMode::Relative))
            .is_none()
    );
    let initial_cards = tabs
        .get(tab_id)
        .expect("tab")
        .project_cards(&core.settings, TimestampDisplayMode::Relative);
    let c1_idx = initial_cards
        .iter()
        .position(|(k, _)| k == "c:c1")
        .expect("c1 present");
    assert!(
        initial_cards[c1_idx].1.footer_pills.iter().any(|p| {
            matches!(
                &p.action,
                Some(RedditLinkTarget::ToggleFlatReplies(path)) if path == &vec!["c1".to_string()]
            )
        }),
        "flat comment with replies must expose clickable ToggleFlatReplies pill"
    );

    // Focus c1 and press `c` (TogglePostNesting) -> expands c1's direct replies (c1a, c1b) inline
    tabs.get_mut(tab_id).expect("tab").stream.focused_idx = c1_idx;
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_TOGGLE_POST_NESTING);
    let (_, roots) = tabs
        .get(tab_id)
        .and_then(|s| s.project_thread_tree(&core.settings, TimestampDisplayMode::Relative))
        .expect("Flat mode with expanded inline replies must project_thread_tree");
    let c1_node = roots.iter().find(|n| n.card_key == "c:c1").expect("c1 node");
    let child_keys: Vec<&str> = c1_node.children.iter().map(|c| c.card_key.as_str()).collect();
    assert_eq!(child_keys, vec!["flat_inline:c1/c1a", "flat_inline:c1/c1b"]);

    // Press `l` (NestChild) on c1 -> steps focus into first inline child `flat_inline:c1/c1a`
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_NEST_CHILD);
    let cards_after_l1 = tabs
        .get(tab_id)
        .expect("tab")
        .project_cards(&core.settings, TimestampDisplayMode::Relative);
    let focused_key = &cards_after_l1[tabs.get(tab_id).expect("tab").stream.focused_idx].0;
    assert_eq!(focused_key, "flat_inline:c1/c1a");

    // Press `l` (NestChild) again on `flat_inline:c1/c1a` -> auto-expands c1a's reply (`c1ai`)
    // inline AND steps focus into `flat_inline:c1/c1a/c1ai`!
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_NEST_CHILD);
    let cards_after_l2 = tabs
        .get(tab_id)
        .expect("tab")
        .project_cards(&core.settings, TimestampDisplayMode::Relative);
    let focused_key = &cards_after_l2[tabs.get(tab_id).expect("tab").stream.focused_idx].0;
    assert_eq!(focused_key, "flat_inline:c1/c1a/c1ai");

    // Press `h` (NestParent) -> steps focus back to inline parent `flat_inline:c1/c1a`
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_NEST_PARENT);
    let focused_key = &cards_after_l2[tabs.get(tab_id).expect("tab").stream.focused_idx].0;
    assert_eq!(focused_key, "flat_inline:c1/c1a");

    // Press `d` (CloseNested) on `flat_inline:c1/c1a/c1ai` -> collapses `c1a`'s inline replies and
    // returns focus to `flat_inline:c1/c1a`
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_NEST_CHILD);
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_CLOSE_NESTED);
    let cards_after_d = tabs
        .get(tab_id)
        .expect("tab")
        .project_cards(&core.settings, TimestampDisplayMode::Relative);
    let focused_key = &cards_after_d[tabs.get(tab_id).expect("tab").stream.focused_idx].0;
    assert_eq!(focused_key, "flat_inline:c1/c1a");
    assert!(
        !cards_after_d
            .iter()
            .any(|(k, _)| k == "flat_inline:c1/c1a/c1ai"),
        "`d` must collapse the focused nested reply's parent inline expansion"
    );

    // Press `T` (`JumpToNestedPost`) while focused on `flat_inline:c1/c1a` -> opens `c1a`'s permalink
    let t_out = send_key(&mut core, &mut tabs, STREAM_ACTION_JUMP_TO_NESTED_POST);
    assert!(
        t_out.nav_actions.iter().any(|(_, act)| matches!(
            act,
            scry_core::NavAction::OpenNew {
                route: RedditRoute::Thread {
                    comment_id: Some(cid),
                    ..
                },
                ..
            } if cid == "c1a"
        )),
        "`T` on an inline-nested flat comment must open that comment's canonical permalink"
    );

    // Press `Shift+C` (ToggleRootNesting) while focused on `flat_inline:c1/c1a` -> collapses the
    // root `c1` inline expansion completely and restores focus to `c:c1`!
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_TOGGLE_ROOT_NESTING);
    let cards_after_shift_c = tabs
        .get(tab_id)
        .expect("tab")
        .project_cards(&core.settings, TimestampDisplayMode::Relative);
    let focused_key = &cards_after_shift_c[tabs.get(tab_id).expect("tab").stream.focused_idx].0;
    assert_eq!(focused_key, "c:c1");
    assert!(
        tabs.get(tab_id)
            .expect("tab")
            .flat_expanded_replies
            .is_empty(),
        "Shift+C from inside an inline child must collapse the root comment's inline replies"
    );
    assert!(
        tabs.get(tab_id)
            .and_then(|s| s.project_thread_tree(&core.settings, TimestampDisplayMode::Relative))
            .is_none()
    );

    // `Hide` filter hiding `c2a` (the only reply to `c2`) must suppress `c2`'s reply pill and
    // prevent phantom expansion on `c`.
    core.settings.filter_rules.push(scry_plugin_reddit::RedditFilterRule {
        pattern: "Child 2a".to_string(),
        action: scry_plugin_reddit::RedditFilterAction::Hide,
        enabled: true,
    });
    let filtered_cards = tabs
        .get(tab_id)
        .expect("tab")
        .project_cards(&core.settings, TimestampDisplayMode::Relative);
    let c2_idx = filtered_cards
        .iter()
        .position(|(k, _)| k == "c:c2")
        .expect("c2 present");
    assert!(
        filtered_cards[c2_idx].1.footer_pills.is_empty(),
        "hidden replies must not produce a phantom reply count pill"
    );
    tabs.get_mut(tab_id).expect("tab").stream.focused_idx = c2_idx;
    let _ = send_key(&mut core, &mut tabs, STREAM_ACTION_TOGGLE_POST_NESTING);
    assert!(
        tabs.get(tab_id)
            .expect("tab")
            .flat_expanded_replies
            .is_empty(),
        "pressing `c` on a comment whose only replies are Hide-filtered must not create a phantom expansion"
    );
}

#[cfg(any(feature = "iced", feature = "egui"))]
fn make_synthetic_listing(count: usize) -> scry_plugin_reddit::model::submission::RedditListingPage {
    use scry_plugin_reddit::model::submission::RedditListingPage;

    let submissions = (0..count)
        .map(|i| RedditSubmission {
            id: format!("sub_{i:04}"),
            fullname: format!("t3_sub_{i:04}"),
            subreddit: "rust".to_string(),
            author: format!("user_{i}"),
            title: format!("Synthetic Reddit submission #{i} for virtualized stream testing"),
            selftext: format!("Body prose for item #{i} with enough text to wrap cleanly."),
            permalink: format!("/r/rust/comments/sub_{i:04}/item_{i}/"),
            url: format!("https://www.reddit.com/r/rust/comments/sub_{i:04}/item_{i}/"),
            domain: "self.rust".to_string(),
            score: 100 + i as i64,
            num_comments: (i % 50) as u64,
            created_utc: 1_700_000_000 + i as i64 * 60,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            flair_text: None,
            media: RedditMediaKind::SelfText,
            crosspost: None,
        })
        .collect();
    RedditListingPage {
        submissions,
        after: Some("t3_next_page".to_string()),
        before: None,
    }
}

#[cfg(any(feature = "iced", feature = "egui"))]
fn make_synthetic_thread(root_count: usize) -> RedditCommentTree {
    use scry_plugin_reddit::model::comment::{RedditComment, RedditCommentNode};

    let submission = RedditSubmission {
        id: "thread_200".to_string(),
        fullname: "t3_thread_200".to_string(),
        subreddit: "rust".to_string(),
        author: "op_author".to_string(),
        title: "Large 200-root-comment thread for virtualization verification".to_string(),
        selftext: "OP selftext discussing stream virtualization across Iced and egui.".to_string(),
        permalink: "/r/rust/comments/thread_200/large_thread/".to_string(),
        url: "https://www.reddit.com/r/rust/comments/thread_200/large_thread/".to_string(),
        domain: "self.rust".to_string(),
        score: 999,
        num_comments: (root_count * 2) as u64,
        created_utc: 1_700_000_000,
        over_18: false,
        spoiler: false,
        stickied: false,
        locked: false,
        archived: false,
        flair_text: None,
        media: RedditMediaKind::SelfText,
        crosspost: None,
    };

    let roots = (0..root_count)
        .map(|i| {
            let root_id = format!("rc_{i:04}");
            let child_id = format!("cc_{i:04}");
            RedditCommentNode::Comment {
                comment: RedditComment {
                    id: root_id.clone(),
                    fullname: format!("t1_{root_id}"),
                    parent_id: "t3_thread_200".to_string(),
                    author: format!("commenter_{i}"),
                    body: format!("Top-level comment #{i} in the virtualized thread."),
                    score: 50 - (i % 40) as i64,
                    created_utc: 1_700_000_100 + i as i64 * 10,
                    depth: 0,
                    is_submitter: false,
                    stickied: false,
                    distinguished: None,
                    author_flair: None,
                    permalink: format!("/r/rust/comments/thread_200/large_thread/{root_id}/"),
                    inline_media: Vec::new(),
                },
                replies: vec![RedditCommentNode::Comment {
                    comment: RedditComment {
                        id: child_id.clone(),
                        fullname: format!("t1_{child_id}"),
                        parent_id: format!("t1_{root_id}"),
                        author: "op_author".to_string(),
                        body: format!("Nested reply to comment #{i}."),
                        score: 12,
                        created_utc: 1_700_000_105 + i as i64 * 10,
                        depth: 1,
                        is_submitter: true,
                        stickied: false,
                        distinguished: None,
                        author_flair: None,
                        permalink: format!(
                            "/r/rust/comments/thread_200/large_thread/{child_id}/"
                        ),
                        inline_media: Vec::new(),
                    },
                    replies: Vec::new(),
                }],
            }
        })
        .collect();

    RedditCommentTree { submission, roots }
}

#[cfg(feature = "iced")]
#[test]
fn test_iced_reddit_virtualized_200_listing_and_200_root_thread() {
    use scry_core::{ImageScalingMode, PluginTabStore, ScrollPrefs, TabId};
    use scry_iced::{AppPalette, MediaCache, PluginView, PluginViewContext};
    use scry_plugin_reddit::iced_view::RedditIcedView;
    use scry_runtime::{PluginSnapshot, PluginTopology, ShellWorkspace};

    let core = RedditCore::new();
    let mut view = RedditIcedView::new();
    let workspace = ShellWorkspace::new();
    let media_cache = MediaCache::new();

    // 1. 200-item listing
    let listing_tab: TabId = 10;
    let listing_route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    {
        let sess = tabs.entry_or_default(listing_tab, false);
        sess.route = listing_route.clone();
        sess.listing = Some(make_synthetic_listing(200));
        sess.stream.viewport_height = 720.0;
    }

    let snap = PluginSnapshot {
        tabs: &tabs,
        topology: PluginTopology::new(&workspace, "reddit", Some(listing_tab), &[]),
        media: &media_cache,
    };
    let vctx = PluginViewContext {
        is_private: false,
        search: None,
        hint_mode: None,
        palette: AppPalette::default(),
        window_size: iced::Size::new(1280.0, 800.0),
        sidebar_width: 240.0,
        scale_factor: 1.0,
        post_font_size: scry_core::DEFAULT_POST_FONT_SIZE_PT,
        image_scaling_mode: ImageScalingMode::default(),
        timestamp_display_mode: TimestampDisplayMode::Relative,
        scroll: ScrollPrefs::default(),
        smooth_wheel_scrolling: false,
        smooth_keyboard_scrolling: false,
        quote_hover_preview: true,
        modifiers: iced::keyboard::Modifiers::empty(),
    };
    let listing_el = view.view(&core, listing_tab, &listing_route, snap, vctx);
    drop(listing_el);

    let listing_cache = view
        .layout_cache(listing_tab)
        .expect("listing tab should allocate a per-tab MeasuredLayoutCache");
    {
        let guard = listing_cache.read().expect("read listing layout cache");
        let exact_count = guard.card_heights.len();
        let est_count = guard.estimated_heights.len();
        assert!(
            exact_count > 0 && exact_count < 200,
            "200-item Iced listing should mount only a virtualized slice (got {exact_count} exact, {est_count} estimated)"
        );
        assert_eq!(
            est_count, 200,
            "all 200 listing items should have estimated heights in MeasuredLayoutCache"
        );
    }

    // 2. 200-root-comment thread (201 top-level virtual items: OP + 200 root subtrees)
    let thread_tab: TabId = 11;
    let thread_route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "thread_200".to_string(),
        slug: Some("large_thread".to_string()),
        comment_id: None,
        sort: None,
    };
    {
        let sess = tabs.entry_or_default(thread_tab, false);
        sess.route = thread_route.clone();
        sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
        sess.thread = Some(make_synthetic_thread(200));
        sess.stream.viewport_height = 720.0;
    }

    let thread_snap = PluginSnapshot {
        tabs: &tabs,
        topology: PluginTopology::new(&workspace, "reddit", Some(thread_tab), &[]),
        media: &media_cache,
    };
    let thread_vctx = PluginViewContext {
        is_private: false,
        search: None,
        hint_mode: None,
        palette: AppPalette::default(),
        window_size: iced::Size::new(1280.0, 800.0),
        sidebar_width: 240.0,
        scale_factor: 1.0,
        post_font_size: scry_core::DEFAULT_POST_FONT_SIZE_PT,
        image_scaling_mode: ImageScalingMode::default(),
        timestamp_display_mode: TimestampDisplayMode::Relative,
        scroll: ScrollPrefs::default(),
        smooth_wheel_scrolling: false,
        smooth_keyboard_scrolling: false,
        quote_hover_preview: true,
        modifiers: iced::keyboard::Modifiers::empty(),
    };
    let thread_el = view.view(&core, thread_tab, &thread_route, thread_snap, thread_vctx);
    drop(thread_el);

    let thread_cache = view
        .layout_cache(thread_tab)
        .expect("thread tab should allocate a per-tab MeasuredLayoutCache");
    {
        let guard = thread_cache.read().expect("read thread layout cache");
        let exact_count = guard.card_heights.len();
        let est_count = guard.estimated_heights.len();
        assert!(
            exact_count > 0 && exact_count < 201,
            "200-root Iced thread should mount only a virtualized slice (got {exact_count} exact, {est_count} estimated)"
        );
        assert_eq!(
            est_count, 201,
            "OP + 200 root comment subtrees should all have estimated heights in MeasuredLayoutCache"
        );
    }

    // Verify per-tab cache cleanup on tab close
    view.on_tab_closed(listing_tab);
    assert!(
        view.layout_cache(listing_tab).is_none(),
        "closed tab cache should be evicted"
    );
    assert!(
        view.layout_cache(thread_tab).is_some(),
        "other open tab cache should remain intact"
    );
}

#[cfg(feature = "egui")]
#[test]
fn test_egui_reddit_virtualized_200_listing_and_200_root_thread() {
    use scry_core::{ImageScalingMode, KeyModifiers, PluginTabStore, ScrollPrefs, TabId};
    use scry_egui::{AppPalette, EguiViewContext, PluginView};
    use scry_plugin_reddit::egui_view::RedditEguiView;
    use scry_runtime::{MediaStore, PluginSnapshot, PluginTopology, ShellWorkspace};

    let core = RedditCore::new();
    let mut view = RedditEguiView::new();
    let workspace = ShellWorkspace::new();
    let media = MediaStore::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();

    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 800.0),
        )),
        ..Default::default()
    };

    // 1. 200-item listing
    let listing_tab: TabId = 20;
    let listing_route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    {
        let sess = tabs.entry_or_default(listing_tab, false);
        sess.route = listing_route.clone();
        sess.listing = Some(make_synthetic_listing(200));
    }

    let egui_ctx = egui::Context::default();
    let mut emitted = Vec::new();
    for _ in 0..2 {
        let snap = PluginSnapshot {
            tabs: &tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(listing_tab), &[]),
            media: &media,
        };
        let mut out = egui_ctx.run_ui(raw_input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let vctx = EguiViewContext {
                    is_private: false,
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
                view.ui(ui, &core, listing_tab, &listing_route, snap, &vctx, &mut |m| {
                    emitted.push(m);
                });
            });
        });
        out.textures_delta.clear();
    }

    {
        let st = view
            .stream_state(listing_tab)
            .expect("listing tab should allocate EguiVirtualStreamState");
        let rendered = st.last_rendered_range.len();
        assert!(
            rendered > 0 && rendered < 200,
            "200-item egui listing should render only a virtualized slice (got {rendered} rows)"
        );
        assert!(
            !st.measured_heights.is_empty(),
            "egui listing should record measured heights for rendered rows"
        );
        assert!(
            !st.estimated_heights.is_empty(),
            "egui listing should populate estimated heights for offscreen rows"
        );
    }

    // 2. 200-root-comment thread
    let thread_tab: TabId = 21;
    let thread_route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "thread_200".to_string(),
        slug: Some("large_thread".to_string()),
        comment_id: None,
        sort: None,
    };
    {
        let sess = tabs.entry_or_default(thread_tab, false);
        sess.route = thread_route.clone();
        sess.thread = Some(make_synthetic_thread(200));
    }

    let thread_ctx = egui::Context::default();
    for _ in 0..2 {
        let snap = PluginSnapshot {
            tabs: &tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(thread_tab), &[]),
            media: &media,
        };
        let mut out = thread_ctx.run_ui(raw_input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let vctx = EguiViewContext {
                    is_private: false,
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
                view.ui(ui, &core, thread_tab, &thread_route, snap, &vctx, &mut |m| {
                    emitted.push(m);
                });
            });
        });
        out.textures_delta.clear();
    }

    {
        let st = view
            .stream_state(thread_tab)
            .expect("thread tab should allocate EguiVirtualStreamState");
        let rendered = st.last_rendered_range.len();
        assert!(
            rendered > 0 && rendered < 201,
            "200-root egui thread should render only a virtualized slice (got {rendered} rows)"
        );
        assert!(
            !st.measured_heights.is_empty(),
            "egui thread should record measured heights for rendered rows"
        );
        assert!(
            !st.estimated_heights.is_empty(),
            "egui thread should populate estimated heights for offscreen rows"
        );
    }

    // Verify per-tab stream state cleanup on tab close
    view.on_tab_closed(listing_tab);
    assert!(
        view.stream_state(listing_tab).is_none(),
        "closed tab stream state should be evicted"
    );
    assert!(
        view.stream_state(thread_tab).is_some(),
        "other open tab stream state should remain intact"
    );
}

#[test]
fn test_reddit_op_image_expand_and_zoom_keybinds() {
    use scry_core::{
        MediaExpansionMode, PluginTabStore, STREAM_ACTION_ACTIVATE,
        STREAM_ACTION_TOGGLE_INLINE_EXPAND, STREAM_ACTION_ZOOM_MEDIA, TabId,
    };
    use scry_runtime::{
        MediaStore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ShellWorkspace,
    };

    let mut core = RedditCore::new();
    let tab_id: TabId = 99;
    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "img1".to_string(),
        slug: Some("direct_image_post".to_string()),
        comment_id: None,
        sort: None,
    };

    let thread_json = serde_json::json!([
        {
            "kind": "Listing",
            "data": {
                "children": [{
                    "kind": "t3",
                    "data": {
                        "id": "img1",
                        "subreddit": "rust",
                        "author": "ferris",
                        "title": "Direct image post",
                        "selftext": "",
                        "permalink": "/r/rust/comments/img1/direct_image_post/",
                        "url": "https://i.redd.it/example.png",
                        "domain": "i.redd.it",
                        "score": 120,
                        "num_comments": 0,
                        "created_utc": 1700000100.0,
                        "is_self": false,
                        "over_18": false,
                        "spoiler": false,
                        "post_hint": "image"
                    }
                }]
            }
        },
        {
            "kind": "Listing",
            "data": { "children": [] }
        }
    ]);

    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route;
    sess.thread = RedditCommentTree::from_thread_json(&thread_json);

    let ws = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };
    let mut dispatch_keybind = |core: &mut RedditCore,
                                tabs: &mut PluginTabStore<RedditTabSession>,
                                action_id: &str| {
        let state = PluginStateRef {
            tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
            media: &mut media,
        };
        core.on_event(
            ctx,
            state,
            PluginEvent::KeybindAction(action_id.to_string()),
        )
    };

    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Thumbnail
    );

    // `e` expands OP image Thumbnail -> Fit
    dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_TOGGLE_INLINE_EXPAND);
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Fit
    );

    // `z` zooms OP image Fit -> FullResolution
    dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_ZOOM_MEDIA);
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::FullResolution
    );

    // `z` again toggles FullResolution -> Fit
    dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_ZOOM_MEDIA);
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Fit
    );

    // `e` again collapses Fit -> Thumbnail
    dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_TOGGLE_INLINE_EXPAND);
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Thumbnail
    );

    // `o` / `Enter` (`STREAM_ACTION_ACTIVATE`) on a thread OP image expands inline instead of
    // opening the raw `i.redd.it` link in the external web browser.
    let act_out = dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_ACTIVATE);
    assert!(
        act_out.nav_actions.is_empty(),
        "activating an inline-expandable OP image must not launch an external browser URL"
    );
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Fit
    );

    // `o` / `Enter` again collapses Fit -> Thumbnail
    let act_out2 = dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_ACTIVATE);
    assert!(act_out2.nav_actions.is_empty());
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Thumbnail
    );

    // NSFW OP image: first `o` reveals blur (stays Thumbnail), second `o` expands to Fit
    if let Some(th) = tabs.get_mut(tab_id).and_then(|s| s.thread.as_mut()) {
        th.submission.over_18 = true;
    }
    let nsfw_reveal = dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_ACTIVATE);
    assert!(nsfw_reveal.cross_url_actions.is_empty());
    assert!(
        tabs.get(tab_id)
            .expect("tab")
            .revealed_sensitive
            .contains("img1"),
        "first `o` on NSFW OP image must reveal blur first"
    );
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Thumbnail
    );
    let _ = dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_ACTIVATE);
    assert_eq!(
        tabs.get(tab_id)
            .expect("tab")
            .stream
            .media_expansion_mode(0, None),
        MediaExpansionMode::Fit
    );

    // ExternalLink OP: `o` still launches the external URL in the web browser
    if let Some(th) = tabs.get_mut(tab_id).and_then(|s| s.thread.as_mut()) {
        th.submission.over_18 = false;
        th.submission.domain = "example.com".to_string();
        th.submission.url = "https://example.com/article".to_string();
        th.submission.media = scry_plugin_reddit::RedditMediaKind::ExternalLink {
            url: "https://example.com/article".to_string(),
            domain: "example.com".to_string(),
            thumb_url: None,
        };
    }
    let ext_out = dispatch_keybind(&mut core, &mut tabs, STREAM_ACTION_ACTIVATE);
    assert!(
        ext_out
            .cross_url_actions
            .iter()
            .any(|req| req.url == "https://example.com/article"),
        "`o` on an ExternalLink OP must still open the article URL in the external browser"
    );
}


#[test]
fn test_settings_global_archive_inheritance_override() {
    use scry_core::PluginTabStore;
    use scry_runtime::plugin::{PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellWorkspace};
    use scry_plugin_reddit::RedditMessage;
    // 1. Fresh RedditSettings::default() inherits global archive settings
    let fresh = RedditSettings::default();
    assert!(fresh.archive_override.inherit_global);
    assert_eq!(fresh.archive_override, scry_core::PluginArchiveOverride::inherited());

    // 2. RedditCore inherits ShellSettings::archive via on_shell_settings_changed, then overrides locally
    let mut core = RedditCore::new();
    let shell = scry_core::ShellSettings {
        archive: scry_core::ArchiveSettings {
            retention_policy: RetentionPolicy::ArchiveEverything,
            rolling_max_age_days: 14,
            rolling_max_size_mib: 512,
            archive_full_media_by_default: true,
        },
        ..Default::default()
    };
    core.on_shell_settings_changed(&shell);
    assert_eq!(core.effective_archive(), shell.archive);

    // Storage section shows Inherit Global toggle while inheriting
    let spec_inherited = format!("{:?}", core.settings_section_spec("storage")).to_ascii_lowercase();
    assert!(spec_inherited.contains("inherit global archiving & rolling cache"));
    assert!(spec_inherited.contains("archive everything"));

    // Disable inheritance -> seeds from global and reveals per-plugin override controls
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let ws = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext::default();
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", None, &[]),
        media: &mut media,
    };
    let out = core.update(
        ctx,
        state,
        RedditMessage::ArchiveSettings(scry_runtime::ArchiveSettingsAction::SetInheritGlobal(
            false,
        )),
    );
    assert!(out.save_settings);
    assert!(!core.settings.archive_override.inherit_global);
    assert_eq!(core.effective_archive(), shell.archive);

    let spec_custom = format!("{:?}", core.settings_section_spec("storage")).to_ascii_lowercase();
    assert!(spec_custom.contains("retention policy"));
    assert!(spec_custom.contains("rolling cache max age (days)"));
    assert!(spec_custom.contains("rolling cache max size (mib)"));
    assert!(spec_custom.contains("download full media on archive"));

    // Override per-plugin values independently of global shell settings
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", None, &[]),
        media: &mut media,
    };
    core.update(
        ctx,
        state,
        RedditMessage::ArchiveSettings(scry_runtime::ArchiveSettingsAction::SetRetentionPolicy(
            RetentionPolicy::ArchivedOnly,
        )),
    );
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", None, &[]),
        media: &mut media,
    };
    core.update(
        ctx,
        state,
        RedditMessage::ArchiveSettings(scry_runtime::ArchiveSettingsAction::InputMaxAgeDays(
            "7".to_string(),
        )),
    );
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", None, &[]),
        media: &mut media,
    };
    core.update(
        ctx,
        state,
        RedditMessage::ArchiveSettings(scry_runtime::ArchiveSettingsAction::InputMaxSizeMib(
            "256".to_string(),
        )),
    );
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", None, &[]),
        media: &mut media,
    };
    core.update(
        ctx,
        state,
        RedditMessage::ArchiveSettings(scry_runtime::ArchiveSettingsAction::ToggleFullMedia(false)),
    );

    let eff = core.effective_archive();
    assert_eq!(eff.retention_policy, RetentionPolicy::ArchivedOnly);
    assert_eq!(eff.rolling_max_age_days, 7);
    assert_eq!(eff.rolling_max_size_mib, 256);
    assert!(!eff.archive_full_media_by_default);
}

#[test]
fn test_shared_keybinds_alt_a_unarchive_semantics_across_all_three_policies() {
    use scry_core::{PluginTabStore, TabId};
    use scry_runtime::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellWorkspace};
    use scry_plugin_reddit::RedditMessage;
    let sandbox = scry_core::TestSandbox::new("reddit_t5_unarchive_semantics");
    let mut core = RedditCore::with_base_url("http://127.0.0.1:9", sandbox.path().to_path_buf());

    // Local "archive_thread" keybind must be retired in favor of SharedKeybind
    assert!(
        core.keybind_specs()
            .iter()
            .all(|k| k.action_id != "archive_thread"),
        "local archive_thread keybind must be replaced by SharedKeybind"
    );

    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "arch1".to_string(),
        slug: Some("arch_test".to_string()),
        comment_id: None,
        sort: None,
    };
    let make_tree = || RedditCommentTree {
        submission: RedditSubmission {
            id: "arch1".to_string(),
            fullname: "t3_arch1".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris".to_string(),
            title: "Archive semantics test".to_string(),
            selftext: "Body".to_string(),
            permalink: "/r/rust/comments/arch1/arch_test/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/arch1/arch_test/".to_string(),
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

    let tab_id: TabId = 77;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route.clone();
    sess.thread = Some(make_tree());

    let ws = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    let rt = tokio::runtime::Runtime::new().expect("tokio rt");
    let drive_tasks = |core: &mut RedditCore,
                       tabs: &mut PluginTabStore<RedditTabSession>,
                       media: &mut MediaStore,
                       task: scry_runtime::plugin::PluginTask<RedditMessage>| {
        let (immediate, futures) = task.into_parts();
        let msgs = rt.block_on(async move {
            let mut out = immediate;
            for fut in futures {
                out.push(fut.await);
            }
            out
        });
        for msg in msgs {
            let state = PluginStateRef {
                tabs,
                topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
                media,
            };
            core.update(ctx, state, msg);
        }
    };

    // --- Policy 1: RollingWithArchived ---
    // Ctrl+Alt+a archives, Ctrl+Alt+a again demotes to rolling cache (archived = false, row still exists)
    core.global_archive.retention_policy = RetentionPolicy::RollingWithArchived;
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let out = core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(tabs.get(tab_id).expect("tab").archive_state.is_archived);
    drive_tasks(&mut core, &mut tabs, &mut media, out.tasks);
    assert!(core.store().load_thread("arch1").expect("load").expect("row").archived);
    assert_eq!(core.cached_store_stats.archived_threads, 1);

    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let out = core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(!tabs.get(tab_id).expect("tab").archive_state.is_archived);
    drive_tasks(&mut core, &mut tabs, &mut media, out.tasks);
    let demoted = core
        .store()
        .load_thread("arch1")
        .expect("load")
        .expect("demoted row remains in rolling cache");
    assert!(!demoted.archived);
    assert_eq!(core.cached_store_stats.archived_threads, 0);

    // --- Policy 2: ArchivedOnly ---
    // Ctrl+Alt+a archives, Ctrl+Alt+a again deletes DB row while keeping open tab in RAM
    core.global_archive.retention_policy = RetentionPolicy::ArchivedOnly;
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let out = core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(tabs.get(tab_id).expect("tab").archive_state.is_archived);
    drive_tasks(&mut core, &mut tabs, &mut media, out.tasks);
    assert!(core.store().load_thread("arch1").expect("load").is_some());

    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let out = core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(!tabs.get(tab_id).expect("tab").archive_state.is_archived);
    drive_tasks(&mut core, &mut tabs, &mut media, out.tasks);
    assert!(
        tabs.get(tab_id).expect("tab").thread.is_some(),
        "open tab must remain in RAM after unarchive under ArchivedOnly"
    );
    assert!(
        core.store().load_thread("arch1").expect("load").is_none(),
        "ArchivedOnly unarchive must delete row from reddit_threads"
    );

    // --- Policy 3: ArchiveEverything ---
    // Archive -> Unarchive sets explicitly_unarchived = true -> subsequent ThreadFetched does NOT re-archive
    core.global_archive.retention_policy = RetentionPolicy::ArchiveEverything;
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let out = core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(tabs.get(tab_id).expect("tab").archive_state.is_archived);
    drive_tasks(&mut core, &mut tabs, &mut media, out.tasks);

    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let out = core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    assert!(!tabs.get(tab_id).expect("tab").archive_state.is_archived);
    assert!(tabs.get(tab_id).expect("tab").archive_state.explicitly_unarchived);
    drive_tasks(&mut core, &mut tabs, &mut media, out.tasks);
    assert!(core.store().load_thread("arch1").expect("load").is_none());

    // Live refresh (ThreadFetched) must respect explicitly_unarchived and NOT immediately re-archive
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let out = core.update(
        ctx,
        state,
        RedditMessage::ThreadFetched {
            tab_id,
            route: route.clone(),
            result: Ok(Box::new(make_tree())),
        },
    );
    drive_tasks(&mut core, &mut tabs, &mut media, out.tasks);
    assert!(
        !tabs.get(tab_id).expect("tab").archive_state.is_archived,
        "refresh must not re-archive explicitly_unarchived tab under ArchiveEverything"
    );
    assert!(core.store().load_thread("arch1").expect("load").is_none());
}

#[test]
fn test_archive_full_media_downloads_submission_and_comment_media_and_live_refresh() {
    use scry_core::{PluginTabStore, TabId};
    use scry_runtime::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellWorkspace};
    use scry_plugin_reddit::{RedditCommentNode, RedditMessage};
    // Tiny valid 1x1 PNG bytes for verified_io magic-byte validation
    let png_bytes: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let png_for_srv = png_bytes.clone();

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let stop_srv = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_srv_bg = std::sync::Arc::clone(&stop_srv);
    let server_handle = std::thread::spawn(move || {
        use std::io::{Read, Write};
        while !stop_srv_bg.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok((mut stream, _)) = listener.accept() {
                if stop_srv_bg.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    png_for_srv.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&png_for_srv);
            }
        }
    });

    let base_url = format!("http://{addr}");
    let sub_img_url = format!("{base_url}/sub_img.png");
    let c1_img_url = format!("{base_url}/c1_img.png");
    let c2_img_url = format!("{base_url}/c2_new.png");

    let sandbox = scry_core::TestSandbox::new("reddit_t5_archive_full_media");
    let mut core = RedditCore::with_base_url(&base_url, sandbox.path().to_path_buf());
    core.settings.enforce_rate_limits = false;
    core.client.set_rate_limit_config(10, false);

    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "full1".to_string(),
        slug: None,
        comment_id: None,
        sort: None,
    };

    let make_comment = |id: &str, media_url: &str| RedditCommentNode::Comment {
        comment: scry_plugin_reddit::RedditComment {
            id: id.to_string(),
            fullname: format!("t1_{id}"),
            parent_id: "t3_full1".to_string(),
            author: "alice".to_string(),
            body: format!("Comment {id}"),
            score: 5,
            created_utc: 1_700_000_010,
            depth: 0,
            is_submitter: false,
            distinguished: None,
            author_flair: None,
            stickied: false,
            permalink: format!("/r/rust/comments/full1/_/{id}/"),
            inline_media: vec![scry_plugin_reddit::RedditInlineMedia {
                id: format!("m_{id}"),
                url: media_url.to_string(),
                thumb_url: None,
                width: Some(1),
                height: Some(1),
                is_gif: false,
            }],
        },
        replies: Vec::new(),
    };

    let initial_tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "full1".to_string(),
            fullname: "t3_full1".to_string(),
            subreddit: "rust".to_string(),
            author: "op".to_string(),
            title: "Full media test".to_string(),
            selftext: String::new(),
            permalink: "/r/rust/comments/full1/".to_string(),
            url: sub_img_url.clone(),
            domain: "i.redd.it".to_string(),
            score: 99,
            num_comments: 1,
            created_utc: 1_700_000_000,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::Image {
                url: sub_img_url.clone(),
                thumb_url: None,
                width: Some(1),
                height: Some(1),
            },
            crosspost: None,
        },
        roots: vec![make_comment("c1", &c1_img_url)],
    };

    let tab_id: TabId = 88;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.route = route.clone();
    sess.thread = Some(initial_tree.clone());

    let ws = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // Trigger Alt+Shift+a (STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA)
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let outcome = core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA.to_string()),
    );
    assert!(tabs.get(tab_id).expect("tab").archive_state.is_archived);
    assert!(tabs.get(tab_id).expect("tab").archive_state.is_full_media_archived);

    let rt = tokio::runtime::Runtime::new().expect("tokio rt");
    let (immediate, futures) = outcome.tasks.into_parts();
    let msgs = rt.block_on(async move {
        let mut out = immediate;
        for fut in futures {
            out.push(fut.await);
        }
        out
    });
    for msg in msgs {
        let state = PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
            media: &mut media,
        };
        core.update(ctx, state, msg);
    }

    assert!(
        core.store()
            .load_thread("full1")
            .expect("load")
            .expect("saved")
            .full_media_archived
    );
    assert!(
        core.store().has_persisted_media(&sub_img_url),
        "submission image must be persisted locally on Archive Full"
    );
    assert!(
        core.store().has_persisted_media(&c1_img_url),
        "inline comment image must be persisted locally on Archive Full"
    );
    assert_eq!(tabs.get(tab_id).expect("tab").full_media_inflight, 0);
    assert!(
        !tabs
            .get(tab_id)
            .expect("tab")
            .archive_state
            .full_media_downloading
    );
    assert!(
        !tabs.get(tab_id).expect("tab").has_missing_archive_media(),
        "all media verified after Archive Full"
    );

    // Live refresh arrives with a new comment `c2` containing `c2_img_url`
    let mut refreshed_tree = initial_tree;
    refreshed_tree.roots.push(make_comment("c2", &c2_img_url));
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    let refresh_outcome = core.update(
        ctx,
        state,
        RedditMessage::ThreadFetched {
            tab_id,
            route,
            result: Ok(Box::new(refreshed_tree)),
        },
    );
    let (refresh_immediate, refresh_futures) = refresh_outcome.tasks.into_parts();
    let refresh_msgs = rt.block_on(async move {
        let mut out = refresh_immediate;
        for fut in refresh_futures {
            out.push(fut.await);
        }
        out
    });
    for msg in refresh_msgs {
        let state = PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
            media: &mut media,
        };
        core.update(ctx, state, msg);
    }
    assert!(
        core.store().has_persisted_media(&c2_img_url),
        "newly arriving comment media must be automatically downloaded on FullMediaArchive refresh"
    );

    stop_srv.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = std::net::TcpStream::connect(addr);
    let _ = server_handle.join();
}

#[test]
fn test_private_tab_zero_disk_write_and_archive_controls_noop() {
    use scry_core::{PluginTabStore, TabId};
    use scry_runtime::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellWorkspace};
    use scry_plugin_reddit::RedditMessage;
    let sandbox = scry_core::TestSandbox::new("reddit_t5_private_tab");
    let data_dir = sandbox.path().join("reddit_priv_data");
    let mut core = RedditCore::with_base_url("http://127.0.0.1:9", data_dir.clone());
    core.global_archive.retention_policy = RetentionPolicy::ArchiveEverything;
    core.global_archive.archive_full_media_by_default = true;

    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "priv1".to_string(),
        slug: None,
        comment_id: None,
        sort: None,
    };
    let tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "priv1".to_string(),
            fullname: "t3_priv1".to_string(),
            subreddit: "rust".to_string(),
            author: "anon".to_string(),
            title: "Private thread".to_string(),
            selftext: "Secret".to_string(),
            permalink: "/r/rust/comments/priv1/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/priv1/".to_string(),
            domain: "self.rust".to_string(),
            score: 1,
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

    let tab_id: TabId = 99;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    tabs.entry_or_default(tab_id, true).route = route.clone();

    let ws = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // ThreadFetched in PrivateTab writes zero bytes even under ArchiveEverything
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    core.update(
        ctx,
        state,
        RedditMessage::ThreadFetched {
            tab_id,
            route,
            result: Ok(Box::new(tree)),
        },
    );

    // Alt+a and Alt+Shift+a are strict no-ops in PrivateTab
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD.to_string()),
    );
    let state = PluginStateRef {
        tabs: &mut tabs,
        topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
        media: &mut media,
    };
    core.on_event(
        ctx,
        state,
        PluginEvent::KeybindAction(scry_core::STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA.to_string()),
    );

    let sess = tabs.get(tab_id).expect("private tab");
    assert!(!sess.archive_state.is_archived);
    assert!(!sess.archive_state.is_full_media_archived);
    assert!(
        !data_dir.join("reddit_store.sqlite").exists(),
        "PrivateTab must never create reddit_store.sqlite"
    );
    assert!(
        !data_dir.join("media").exists(),
        "PrivateTab must never create media directory"
    );
}

fn minimal_valid_png_bytes() -> Vec<u8> {
    // 1x1 transparent PNG
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

#[test]
fn test_saved_media_quick_save_collision_gallery_and_private_tab() {
    use scry_core::{
        EphemeralMediaRole, PluginTabStore, STREAM_ACTION_NEXT_ATTACHMENT,
        STREAM_ACTION_SAVE_FOCUSED_MEDIA, ShellSettings, TabId,
    };
    use scry_plugin_reddit::core::reddit_media_key;
    use scry_plugin_reddit::RedditGalleryItem;
    use scry_runtime::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellProfile, ShellWorkspace};

    let sandbox = scry_core::TestSandbox::new("reddit_saved_media_quick_save");
    let profile = ShellProfile::sandboxed("scry-test", "scry-test", false, sandbox.path());
    let mut shell_settings = ShellSettings::default();
    let pctx = profile.plugin_context("reddit");

    let mut core = RedditCore::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let _ = core.init(&pctx, RedditSettings::default(), &mut tabs);
    assert_eq!(core.saved_media_dir, pctx.saved_media_dir);

    // Override via on_shell_settings_changed and revert cleanly when cleared
    let override_dir = sandbox.path().join("custom_exports");
    shell_settings.saved_media_dir_override = Some(override_dir.clone());
    core.on_shell_settings_changed(&shell_settings);
    assert_eq!(core.saved_media_dir, override_dir);

    shell_settings.saved_media_dir_override = None;
    core.on_shell_settings_changed(&shell_settings);
    assert_eq!(core.saved_media_dir, pctx.saved_media_dir);

    // Set up a gallery submission on a public tab
    let url0 = "https://i.redd.it/gal_0.png".to_string();
    let url1 = "https://i.redd.it/gal_1.png".to_string();
    let sub = RedditSubmission {
        id: "gal42".to_string(),
        fullname: "t3_gal42".to_string(),
        subreddit: "rust".to_string(),
        author: "ferris".to_string(),
        title: "Gallery post".to_string(),
        selftext: String::new(),
        permalink: "/r/rust/comments/gal42/gallery_post/".to_string(),
        url: "https://www.reddit.com/gallery/gal42".to_string(),
        domain: "reddit.com".to_string(),
        score: 42,
        num_comments: 0,
        created_utc: 1_700_000_000,
        flair_text: None,
        over_18: false,
        spoiler: false,
        stickied: false,
        locked: false,
        archived: false,
        media: RedditMediaKind::Gallery {
            items: vec![
                RedditGalleryItem {
                    media_id: "m0".to_string(),
                    url: url0.clone(),
                    thumb_url: None,
                    width: Some(1),
                    height: Some(1),
                    caption: Some("First".to_string()),
                },
                RedditGalleryItem {
                    media_id: "m1".to_string(),
                    url: url1.clone(),
                    thumb_url: None,
                    width: Some(1),
                    height: Some(1),
                    caption: Some("Second".to_string()),
                },
            ],
        },
        crosspost: None,
    };

    let pub_tab: TabId = 10;
    let mut media = MediaStore::new();
    let png_bytes = minimal_valid_png_bytes();

    {
        let sess = tabs.entry_or_default(pub_tab, false);
        sess.thread = Some(RedditCommentTree {
            submission: sub.clone(),
            roots: Vec::new(),
        });
        let k0 = reddit_media_key(pub_tab, true, &url0);
        let k1 = reddit_media_key(pub_tab, true, &url1);
        media.store_ephemeral_bytes(pub_tab, EphemeralMediaRole::FullOriginal, false, &k0, png_bytes.clone());
        media.store_ephemeral_bytes(pub_tab, EphemeralMediaRole::FullOriginal, false, &k1, png_bytes.clone());
        sess.downloaded_media.insert(url0.clone(), k0);
        sess.downloaded_media.insert(url1.clone(), k1);
    }

    let ws = ShellWorkspace::new();
    let pub_ctx = PluginUpdateContext {
        active_tab: Some(pub_tab),
        ..Default::default()
    };

    // 1. First Quick-Save (`Alt+Shift+m`) emits SavedMediaExportRequest for attachment 0 -> `rust_gal42_0.png`
    let out1 = core.on_event(
        pub_ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(pub_tab), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA.to_string()),
    );
    assert_eq!(out1.saved_media_exports.len(), 1);
    let req0 = &out1.saved_media_exports[0];
    assert_eq!(req0.tab_id, Some(pub_tab));
    assert_eq!(req0.cached_key, Some(reddit_media_key(pub_tab, true, &url0)));
    assert_eq!(req0.fallback_key, None);
    assert_eq!(
        req0.disk_candidates,
        vec![
            core.store().media_path_for_url(&url0),
            core.store().rolling_media_path_for_url(&url0),
        ]
    );
    assert!(req0.remote_fetcher.is_some());
    assert_eq!(req0.suggested_filename, "rust_gal42_0.png");
    assert!(!req0.save_as);
    assert!(!req0.from_lightbox);

    // 2. Cycle gallery attachment (`}`) -> Quick-Save emits request for index 1 (`rust_gal42_1.png`)
    let _ = core.on_event(
        pub_ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(pub_tab), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_NEXT_ATTACHMENT.to_string()),
    );
    let out3 = core.on_event(
        pub_ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(pub_tab), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA.to_string()),
    );
    assert_eq!(out3.saved_media_exports.len(), 1);
    let req1 = &out3.saved_media_exports[0];
    assert_eq!(req1.tab_id, Some(pub_tab));
    assert_eq!(req1.cached_key, Some(reddit_media_key(pub_tab, true, &url1)));
    assert_eq!(req1.suggested_filename, "rust_gal42_1.png");
    assert!(!req1.save_as);

    // 3. PrivateTab Quick-Save emits SavedMediaExportRequest with empty disk_candidates and never touches RedditStore files
    let priv_sandbox = scry_core::TestSandbox::new("reddit_saved_media_private");
    let priv_data_dir = priv_sandbox.path().join("reddit_priv_store");
    let mut priv_core = RedditCore::with_base_url("http://127.0.0.1:9", priv_data_dir.clone());
    priv_core.is_sandboxed = true;
    let priv_tab: TabId = 77;
    let mut priv_tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let mut priv_media = MediaStore::new();
    {
        let sess = priv_tabs.entry_or_default(priv_tab, true);
        sess.thread = Some(RedditCommentTree {
            submission: sub,
            roots: Vec::new(),
        });
        let k0 = reddit_media_key(priv_tab, true, &url0);
        priv_media.store_ephemeral_bytes(
            priv_tab,
            EphemeralMediaRole::FullOriginal,
            true,
            &k0,
            png_bytes.clone(),
        );
        sess.downloaded_media.insert(url0.clone(), k0);
    }
    let priv_ctx = PluginUpdateContext {
        active_tab: Some(priv_tab),
        ..Default::default()
    };
    let priv_out = priv_core.on_event(
        priv_ctx,
        PluginStateRef {
            tabs: &mut priv_tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(priv_tab), &[]),
            media: &mut priv_media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA.to_string()),
    );
    assert_eq!(priv_out.saved_media_exports.len(), 1);
    let priv_req = &priv_out.saved_media_exports[0];
    assert_eq!(priv_req.tab_id, Some(priv_tab));
    assert_eq!(priv_req.cached_key, Some(reddit_media_key(priv_tab, true, &url0)));
    assert!(
        priv_req.disk_candidates.is_empty(),
        "PrivateTab Quick-Save must not probe disk cache candidates"
    );
    assert_eq!(priv_req.suggested_filename, "rust_gal42_0.png");
    assert!(!priv_req.save_as);
    assert!(
        !priv_data_dir.join("reddit_store.sqlite").exists(),
        "PrivateTab Quick-Save must never create reddit_store.sqlite"
    );
    assert!(
        !priv_data_dir.join("media").exists(),
        "PrivateTab Quick-Save must never create permanent media dir"
    );
    assert!(
        !priv_data_dir.join("rolling_media").exists(),
        "PrivateTab Quick-Save must never create rolling_media dir"
    );
}

#[test]
fn test_save_media_as_dialog_emission_and_write() {
    use scry_core::{
        EphemeralMediaRole, PluginTabStore, STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS, TabId,
    };
    use scry_plugin_reddit::core::reddit_media_key;
    use scry_plugin_reddit::RedditMessage;
    use scry_runtime::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellWorkspace};

    let sandbox = scry_core::TestSandbox::new("reddit_save_media_as");
    let data_dir = sandbox.path().join("reddit_data");
    let mut core = RedditCore::with_base_url("http://127.0.0.1:9", data_dir);
    core.is_sandboxed = true;

    let url = "https://i.redd.it/sample_img.png".to_string();
    let sub = RedditSubmission {
        id: "img1".to_string(),
        fullname: "t3_img1".to_string(),
        subreddit: "rust".to_string(),
        author: "ferris".to_string(),
        title: "Single image".to_string(),
        selftext: String::new(),
        permalink: "/r/rust/comments/img1/single_image/".to_string(),
        url: url.clone(),
        domain: "i.redd.it".to_string(),
        score: 10,
        num_comments: 0,
        created_utc: 1_700_000_000,
        flair_text: None,
        over_18: false,
        spoiler: false,
        stickied: false,
        locked: false,
        archived: false,
        media: RedditMediaKind::Image {
            url: url.clone(),
            thumb_url: None,
            width: Some(1),
            height: Some(1),
        },
        crosspost: None,
    };

    let tab_id: TabId = 21;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let mut media = MediaStore::new();
    let png_bytes = minimal_valid_png_bytes();
    let key = reddit_media_key(tab_id, true, &url);
    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.thread = Some(RedditCommentTree {
            submission: sub,
            roots: Vec::new(),
        });
        media.store_ephemeral_bytes(tab_id, EphemeralMediaRole::FullOriginal, false, &key, png_bytes);
        sess.downloaded_media.insert(url.clone(), key.clone());
    }

    let ws = ShellWorkspace::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // Ctrl+Alt+m emits SavedMediaExportRequest { save_as: true, .. }
    let out = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS.to_string()),
    );
    assert!(out.file_dialogs.is_empty());
    assert_eq!(out.saved_media_exports.len(), 1);
    let req = &out.saved_media_exports[0];
    assert_eq!(req.tab_id, Some(tab_id));
    assert_eq!(req.cached_key, Some(key.clone()));
    assert_eq!(req.suggested_filename, "rust_img1_0.png");
    assert!(req.save_as);
    assert!(!req.from_lightbox);
    assert!(req.remote_fetcher.is_some());

    // Direct SaveMedia { save_as: true } (emitted by 💾 button) also emits SavedMediaExportRequest
    let btn_out = core.update(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        RedditMessage::SaveMedia {
            tab_id,
            url,
            suggested_name: "rust_img1_0.png".to_string(),
            save_as: true,
        },
    );
    assert!(btn_out.file_dialogs.is_empty());
    assert_eq!(btn_out.saved_media_exports.len(), 1);
    assert_eq!(btn_out.saved_media_exports[0].tab_id, Some(tab_id));
    assert_eq!(btn_out.saved_media_exports[0].cached_key, Some(key));
    assert_eq!(btn_out.saved_media_exports[0].suggested_filename, "rust_img1_0.png");
    assert!(btn_out.saved_media_exports[0].save_as);
}

#[test]
fn test_open_file_explorer_target_resolution() {
    use scry_core::{ArchiveSettings, PluginTabStore, STREAM_ACTION_OPEN_FILE_EXPLORER, TabId};
    use scry_runtime::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellWorkspace};

    let sandbox = scry_core::TestSandbox::new("reddit_ctrl_e_target");
    let data_dir = sandbox.path().join("reddit_data");
    let mut core = RedditCore::with_base_url("http://127.0.0.1:9", data_dir.clone());
    core.is_sandboxed = true;

    let tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "thr1".to_string(),
            fullname: "t3_thr1".to_string(),
            subreddit: "rust".to_string(),
            author: "alice".to_string(),
            title: "Thread".to_string(),
            selftext: "Body".to_string(),
            permalink: "/r/rust/comments/thr1/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/thr1/".to_string(),
            domain: "self.rust".to_string(),
            score: 5,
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

    let mut sess = RedditTabSession {
        thread: Some(tree.clone()),
        ..Default::default()
    };

    // 1. Strict no-op in PrivateTab
    assert_eq!(core.resolve_file_explorer_target(Some(&sess), true), None);

    // 2. Uncached thread -> falls back to saved_media_dir without creating permanent folders
    assert_eq!(
        core.resolve_file_explorer_target(Some(&sess), false),
        Some(core.saved_media_dir.clone())
    );
    assert!(!data_dir.exists(), "Resolving target must not create empty folders");

    // 3. Thread in RollingCache -> root_dir if rolling_media_dir doesn't exist, else rolling_media_dir
    core.store()
        .save_thread(&tree, ArchiveSettings::default(), false, false, 1_700_000_000)
        .expect("save rolling");
    assert_eq!(
        core.resolve_file_explorer_target(Some(&sess), false),
        Some(core.store().root_dir().to_path_buf())
    );
    std::fs::create_dir_all(core.store().rolling_media_dir()).expect("mkdir rolling_media");
    assert_eq!(
        core.resolve_file_explorer_target(Some(&sess), false),
        Some(core.store().rolling_media_dir().to_path_buf())
    );

    // 4. Permanently archived thread -> root_dir if media_dir doesn't exist, else media_dir
    sess.archive_state.is_archived = true;
    assert_eq!(
        core.resolve_file_explorer_target(Some(&sess), false),
        Some(core.store().root_dir().to_path_buf())
    );
    std::fs::create_dir_all(core.store().media_dir()).expect("mkdir media");
    assert_eq!(
        core.resolve_file_explorer_target(Some(&sess), false),
        Some(core.store().media_dir().to_path_buf())
    );

    // 5. KeybindAction dispatch in sandboxed mode never panics or spawns OS explorer
    let tab_id: TabId = 55;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    *tabs.entry_or_default(tab_id, false) = sess;
    let ws = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let _ = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_id),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_OPEN_FILE_EXPLORER.to_string()),
    );
}

#[test]
fn test_reddit_agent_bridge_claims_archives_search_fetch_and_save_media() {
    use scry_core::{ArchiveSettings, ShellSettings, TestSandbox};
    use scry_plugin_reddit::model::comment::{
        RedditComment, RedditCommentNode, RedditInlineMedia,
    };
    use scry_runtime::{
        AgentFetchOptions, AgentSearchOptions, AgentSearchScope,
        ShellProfile, sha256_hex,
    };

    // Valid minimal 1x1 PNG bytes so `verify_media_payload` succeeds.
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let sandbox = TestSandbox::new("reddit_agent_bridge");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let shell_settings = ShellSettings::default();
    let ctx = profile.plugin_context_for("reddit", &shell_settings);
    let core = RedditCore::new();

    // 1. claims_cli_url
    assert!(core.claims_cli_url(&ctx, "https://www.reddit.com/r/rust/comments/abc123/title/"));
    assert!(core.claims_cli_url(&ctx, "https://old.reddit.com/r/rust/hot"));
    assert!(core.claims_cli_url(&ctx, "https://redd.it/abc123"));
    assert!(core.claims_cli_url(&ctx, "r/rust"));
    assert!(!core.claims_cli_url(&ctx, "https://boards.4chan.org/g/"));
    assert!(!core.claims_cli_url(&ctx, "https://x.com/rustlang"));

    // Seed RedditStore with:
    // - rolling (unarchived) thread `roll1`
    // - archived thread `arch_old` (full_media_archived = false)
    // - archived thread `arch_new` (full_media_archived = true) with image + nested comments + cached media
    let store = RedditStore::new_with_rolling_dir(
        ctx.plugin_data_dir.clone(),
        ctx.rolling_cache_dir.clone(),
    );
    let img_url = "https://i.redd.it/ferris_arch.png";
    let comment_img_url = "https://i.redd.it/comment_pic.png";

    let rolling_tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "roll1".to_string(),
            fullname: "t3_roll1".to_string(),
            subreddit: "rust".to_string(),
            author: "temp_op".to_string(),
            title: "Rolling unarchived thread".to_string(),
            selftext: "Should not appear in permanent archive list".to_string(),
            permalink: "/r/rust/comments/roll1/rolling_unarchived/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/roll1/rolling_unarchived/".to_string(),
            domain: "self.rust".to_string(),
            score: 5,
            num_comments: 0,
            created_utc: 1_700_000_050,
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
    let old_archived_tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "arch_old".to_string(),
            fullname: "t3_arch_old".to_string(),
            subreddit: "programming".to_string(),
            author: "old_op".to_string(),
            title: "Older archived design notes".to_string(),
            selftext: "Memory safety discussion".to_string(),
            permalink: "/r/programming/comments/arch_old/older_archived/".to_string(),
            url: "https://www.reddit.com/r/programming/comments/arch_old/older_archived/"
                .to_string(),
            domain: "self.programming".to_string(),
            score: 77,
            num_comments: 1,
            created_utc: 1_700_000_100,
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
    let new_archived_tree = RedditCommentTree {
        submission: RedditSubmission {
            id: "arch_new".to_string(),
            fullname: "t3_arch_new".to_string(),
            subreddit: "rust".to_string(),
            author: "ferris_op".to_string(),
            title: "Async Rust Architecture Guide".to_string(),
            selftext: "Deep dive into async runtime internals.".to_string(),
            permalink: "/r/rust/comments/arch_new/async_rust_architecture/".to_string(),
            url: img_url.to_string(),
            domain: "i.redd.it".to_string(),
            score: 350,
            num_comments: 2,
            created_utc: 1_700_000_200,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::Image {
                url: img_url.to_string(),
                thumb_url: None,
                width: Some(640),
                height: Some(480),
            },
            crosspost: None,
        },
        roots: vec![RedditCommentNode::Comment {
            comment: RedditComment {
                id: "c10".to_string(),
                fullname: "t1_c10".to_string(),
                parent_id: "t3_arch_new".to_string(),
                author: "alice".to_string(),
                body: "Great writeup on tokio work stealing!".to_string(),
                score: 42,
                created_utc: 1_700_000_210,
                depth: 0,
                is_submitter: false,
                stickied: false,
                distinguished: None,
                author_flair: None,
                permalink: "/r/rust/comments/arch_new/async_rust_architecture/c10/".to_string(),
                inline_media: Vec::new(),
            },
            replies: vec![RedditCommentNode::Comment {
                comment: RedditComment {
                    id: "c11".to_string(),
                    fullname: "t1_c11".to_string(),
                    parent_id: "t1_c10".to_string(),
                    author: "bob".to_string(),
                    body: "Here is a diagram of the scheduler queue.".to_string(),
                    score: 19,
                    created_utc: 1_700_000_220,
                    depth: 1,
                    is_submitter: false,
                    stickied: false,
                    distinguished: None,
                    author_flair: None,
                    permalink: "/r/rust/comments/arch_new/async_rust_architecture/c11/".to_string(),
                    inline_media: vec![RedditInlineMedia {
                        id: "m_inline".to_string(),
                        url: comment_img_url.to_string(),
                        thumb_url: None,
                        is_gif: false,
                        width: Some(320),
                        height: Some(240),
                    }],
                },
                replies: Vec::new(),
            }],
        }],
    };

    let archive_cfg = ArchiveSettings::default();
    store
        .save_thread(&rolling_tree, archive_cfg, false, false, 1_700_000_050)
        .expect("save rolling");
    store
        .save_thread(&old_archived_tree, archive_cfg, true, false, 1_700_000_100)
        .expect("save old archived");
    store
        .save_thread(&new_archived_tree, archive_cfg, true, true, 1_700_000_200)
        .expect("save new archived");
    let cached_op_img = store
        .persist_verified_image_for_submission(Some("arch_new"), img_url, TINY_PNG, 1_700_000_201)
        .expect("persist OP media");
    let cached_comment_img = store
        .persist_verified_image_for_submission(
            Some("arch_new"),
            comment_img_url,
            TINY_PNG,
            1_700_000_202,
        )
        .expect("persist comment media");

    // 2. agent_list_archives: newest-first, excludes rolling, honors query / full_media_only / max_rows
    let ops = core.agent_ops().expect("reddit agent_ops");
    let all_arch = ops
        .agent_list_archives(&ctx, &scry_runtime::PluginArchiveScanOptions::default())
        .expect("list archives");
    assert_eq!(all_arch.len(), 2);
    assert_eq!(all_arch[0].thread_id, "arch_new");
    assert_eq!(all_arch[0].plugin_id, "reddit");
    assert_eq!(all_arch[0].container, "r/rust");
    assert!(all_arch[0].is_full_media_archived);
    assert_eq!(all_arch[1].thread_id, "arch_old");
    assert!(!all_arch[1].is_full_media_archived);

    let full_only = ops
        .agent_list_archives(
            &ctx,
            &scry_runtime::PluginArchiveScanOptions {
                full_media_only: true,
                ..Default::default()
            },
        )
        .expect("list full media only");
    assert_eq!(full_only.len(), 1);
    assert_eq!(full_only[0].thread_id, "arch_new");

    let queried = ops
        .agent_list_archives(
            &ctx,
            &scry_runtime::PluginArchiveScanOptions {
                query: Some("memory safety".to_string()),
                ..Default::default()
            },
        )
        .expect("list queried");
    assert_eq!(queried.len(), 1);
    assert_eq!(queried[0].thread_id, "arch_old");

    let capped = ops
        .agent_list_archives(
            &ctx,
            &scry_runtime::PluginArchiveScanOptions {
                max_rows: 1,
                ..Default::default()
            },
        )
        .expect("list capped");
    assert_eq!(capped.len(), 1);
    assert_eq!(capped[0].thread_id, "arch_new");

    // 3. agent_search(Archive)
    let search_hits = ops
        .agent_search(
            &ctx,
            &AgentSearchOptions {
                query: "work stealing".to_string(),
                scope: AgentSearchScope::Archive,
                plugin: Some("reddit".to_string()),
                target: None,
                limit: 10,
            },
        )
        .expect("archive search");
    assert_eq!(search_hits.len(), 1);
    assert_eq!(search_hits[0].plugin_id, "reddit");
    assert_eq!(search_hits[0].source, "archive");
    assert!(search_hits[0].is_archived);
    assert!(search_hits[0].is_full_media_archived);
    assert!(search_hits[0].snippet.contains("work stealing"));

    // 4. agent_fetch on archived thread (full, paginated, post_ids, media_only)
    let thread_url = "https://www.reddit.com/r/rust/comments/arch_new/async_rust_architecture/";
    let doc = ops
        .agent_fetch(&ctx, thread_url, &AgentFetchOptions::default())
        .expect("fetch archived thread");
    assert_eq!(doc.plugin_id, "reddit");
    assert_eq!(doc.route_kind, "thread");
    assert!(doc.is_archived);
    assert!(doc.is_full_media_archived);
    assert_eq!(doc.total_items, 3);
    assert_eq!(doc.items.len(), 3);
    assert!(doc.items[0].is_op);
    assert_eq!(doc.items[0].id, "arch_new");
    assert_eq!(doc.items[0].parent_id, None);
    assert_eq!(doc.items[0].score, Some(350));
    assert_eq!(doc.items[0].media.len(), 1);
    assert_eq!(doc.items[0].media[0].local_path, Some(cached_op_img.clone()));
    assert_eq!(doc.items[1].id, "c10");
    assert_eq!(doc.items[1].parent_id.as_deref(), Some("arch_new"));
    assert_eq!(doc.items[2].id, "c11");
    assert_eq!(doc.items[2].parent_id.as_deref(), Some("c10"));
    assert_eq!(
        doc.items[2].media[0].local_path,
        Some(cached_comment_img.clone())
    );

    let paged_doc = ops
        .agent_fetch(
            &ctx,
            thread_url,
            &AgentFetchOptions {
                offset: 1,
                limit: Some(1),
                ..Default::default()
            },
        )
        .expect("fetch paged");
    assert_eq!(paged_doc.total_items, 3);
    assert_eq!(paged_doc.items.len(), 1);
    assert_eq!(paged_doc.items[0].id, "c10");

    let media_only_doc = ops
        .agent_fetch(
            &ctx,
            thread_url,
            &AgentFetchOptions {
                media_only: true,
                ..Default::default()
            },
        )
        .expect("fetch media only");
    assert_eq!(media_only_doc.total_items, 2);
    assert_eq!(media_only_doc.items[0].id, "arch_new");
    assert_eq!(media_only_doc.items[1].id, "c11");

    let by_id_doc = ops
        .agent_fetch(
            &ctx,
            thread_url,
            &AgentFetchOptions {
                post_ids: vec!["c11".to_string()],
                ..Default::default()
            },
        )
        .expect("fetch by post_id");
    assert_eq!(by_id_doc.total_items, 1);
    assert_eq!(by_id_doc.items[0].id, "c11");

    // 5. agent_save_media from local RedditStore into SavedMedia (OP & comment media)
    let saved_op = ops
        .agent_save_media(&ctx, thread_url, None, 0, None)
        .expect("save OP media into SavedMedia");
    assert_eq!(saved_op.plugin_id, "reddit");
    assert_eq!(saved_op.source_url, img_url);
    assert_eq!(saved_op.bytes, TINY_PNG.len());
    assert_eq!(saved_op.sha256, sha256_hex(TINY_PNG));
    assert!(saved_op.saved_path.starts_with(&ctx.saved_media_dir));
    assert_eq!(std::fs::read(&saved_op.saved_path).expect("read saved"), TINY_PNG);

    let explicit_out = sandbox.path().join("exports").join("diagram.png");
    let saved_comment = ops
        .agent_save_media(&ctx, thread_url, Some("c11"), 0, Some(&explicit_out))
        .expect("save comment media to explicit path");
    assert_eq!(saved_comment.saved_path, explicit_out);
    assert_eq!(saved_comment.source_url, comment_img_url);
    assert_eq!(saved_comment.sha256, sha256_hex(TINY_PNG));
    assert_eq!(std::fs::read(&explicit_out).expect("read explicit"), TINY_PNG);
}

#[test]
fn reddit_tab_restored_undo_close_emits_scroll_to_y() {
    use scry_core::{ShellTabKind, TabTree, TestSandbox, WindowGeometry};
    use scry_plugin_reddit::REDDIT_PLUGIN_ID;
    use scry_runtime::{
        MediaStore, PluginEvent, PluginRoute, PluginUpdateContext, RuntimeRouter, RuntimeWindowId,
        ScrollIntent, ScrollOp, ShellWorkspace, StreamScrollerKind,
    };

    let sandbox = TestSandbox::new("reddit-tab-restored-scroll");
    let mut router = RuntimeRouter::new();
    router.register_plugin(RedditCore::with_base_url(
        "http://127.0.0.1:9",
        sandbox.root().join("reddit"),
    ));

    let typed_route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };
    let route = PluginRoute::from_typed(
        REDDIT_PLUGIN_ID,
        scry_runtime::PluginRouteMeta {
            canonical_uri: Some(typed_route.canonical_url()),
            default_title: typed_route.default_title(),
            icon: String::new(),
            display_type: "Subreddit".to_string(),
        },
        &typed_route,
    )
    .expect("encode reddit route");

    let mut tree = TabTree::new();
    let tab_id = tree.add_tab(
        None,
        "r/rust".to_string(),
        ShellTabKind::View(route.clone()),
    );
    let (ws, _) =
        ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, WindowGeometry::default());

    {
        let sess = router
            .plugin_tabs_mut::<RedditCore>(REDDIT_PLUGIN_ID)
            .expect("reddit tabs")
            .entry_or_default(tab_id, false);
        sess.route = typed_route;
        sess.listing = Some(scry_plugin_reddit::RedditListingPage::default());
        sess.stream.scroll_y = 612.5;
    }

    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..PluginUpdateContext::default()
    };

    // 1. TabActivated restores scroll_y = 612.5 via PluginCore::tab_scroll_restore
    let out_act = router.dispatch_event(
        &ws,
        REDDIT_PLUGIN_ID,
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
            op: ScrollOp::ScrollToY(612.5),
        }]
    );

    // 2. Stash (close) then TabRestored (undo-close) automatically restores scroll_y = 612.5
    router
        .plugin_tabs_mut::<RedditCore>(REDDIT_PLUGIN_ID)
        .expect("reddit tabs")
        .stash_tab(tab_id, false);
    let out_rest = router.dispatch_event(
        &ws,
        REDDIT_PLUGIN_ID,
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
            op: ScrollOp::ScrollToY(612.5),
        }]
    );
}

#[cfg(feature = "iced")]
#[tokio::test]
async fn reddit_iced_view_renders_shared_four_action_auth_recovery_banner() {
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Layout, Widget};
    use scry_core::{
        AuthRecoveryState, BrowserKind, CookieImportSource, CookieImportSourceOption,
        ImageScalingMode, PluginTabStore, ScrollPrefs, TabId,
    };
    use scry_iced::{
        AppPalette, MediaCache, PluginView, PluginViewContext, auth_recovery_banner_id,
        auth_recovery_import_cookies_btn_id, auth_recovery_open_browser_btn_id,
        auth_recovery_paste_cookies_btn_id, auth_recovery_retry_btn_id,
        auth_recovery_source_chip_id,
    };
    use scry_plugin_reddit::REDDIT_PLUGIN_ID;
    use scry_plugin_reddit::iced_view::RedditIcedView;
    use scry_runtime::{PluginSnapshot, PluginTopology, ShellWorkspace};

    struct BannerInspector {
        ids: Vec<iced::widget::Id>,
        texts: Vec<String>,
    }

    impl Operation<()> for BannerInspector {
        fn container(
            &mut self,
            id: Option<&iced::widget::Id>,
            _bounds: iced::Rectangle,
            _viewport: &iced::Rectangle,
        ) {
            if let Some(id) = id {
                self.ids.push(id.clone());
            }
        }

        fn text(
            &mut self,
            id: Option<&iced::widget::Id>,
            _bounds: iced::Rectangle,
            text: &mut dyn iced::advanced::widget::operation::Text,
        ) {
            if let Some(id) = id {
                self.ids.push(id.clone());
            }
            self.texts.push(text.text().to_string());
        }

        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
            operate(self);
        }
    }

    let core = RedditCore::new();
    core.cookies.set_available_import_sources(vec![
        CookieImportSourceOption::new(CookieImportSource::Auto, "Auto (detected)"),
        CookieImportSourceOption::new(
            CookieImportSource::Browser(BrowserKind::Firefox),
            "Firefox",
        ),
    ]);
    core.cookies
        .set_cookie_import_source(CookieImportSource::Auto);

    let view = RedditIcedView::new();
    let workspace = ShellWorkspace::new();
    let media_cache = MediaCache::new();
    let tab_id: TabId = 42;
    let route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };

    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = route.clone();
        sess.auth_recovery = Some(
            AuthRecoveryState::site_challenge("reddit.com", "https://www.reddit.com/r/rust/")
                .with_detail(
                    "HTTP 403 blocked by Reddit — import cookies or paste Cookie header.",
                ),
        );
    }

    let snap = PluginSnapshot {
        tabs: &tabs,
        topology: PluginTopology::new(&workspace, REDDIT_PLUGIN_ID, Some(tab_id), &[]),
        media: &media_cache,
    };
    let vctx = PluginViewContext {
        is_private: false,
        search: None,
        hint_mode: None,
        palette: AppPalette::default(),
        window_size: iced::Size::new(1280.0, 800.0),
        sidebar_width: 240.0,
        scale_factor: 1.0,
        post_font_size: scry_core::DEFAULT_POST_FONT_SIZE_PT,
        image_scaling_mode: ImageScalingMode::default(),
        timestamp_display_mode: TimestampDisplayMode::Relative,
        scroll: ScrollPrefs::default(),
        smooth_wheel_scrolling: false,
        smooth_keyboard_scrolling: false,
        quote_hover_preview: true,
        modifiers: iced::keyboard::Modifiers::empty(),
    };

    let mut el = view.view(&core, tab_id, &route, snap, vctx);
    let mut tree = Tree::empty();
    tree.diff(&mut el);

    let renderer =
        <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
            .await
            .expect("headless tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::ZERO,
        iced::Size::new(1040.0, 800.0),
    );
    let vp = iced::Rectangle::with_size(iced::Size::new(1040.0, 800.0));
    el.layout(&mut tree, &renderer, &limits);
    let sz = tree.size;
    let mut inspector = BannerInspector {
        ids: Vec::new(),
        texts: Vec::new(),
    };
    el.operate(
        &mut tree,
        Layout::new(sz),
        &vp,
        &renderer,
        &mut iced::advanced::widget::operation::black_box(&mut inspector),
    );

    let scope = format!("reddit_tab_{tab_id}");
    assert!(
        inspector.ids.contains(&auth_recovery_banner_id(&scope)),
        "RedditIcedView must mount shared scry_iced::AuthRecoveryBanner"
    );
    assert!(
        inspector
            .ids
            .contains(&auth_recovery_open_browser_btn_id(&scope)),
        "AuthRecoveryBanner must mount Open in Browser action"
    );
    assert!(
        inspector
            .ids
            .contains(&auth_recovery_import_cookies_btn_id(&scope)),
        "AuthRecoveryBanner must mount Import Cookies action"
    );
    assert!(
        inspector
            .ids
            .contains(&auth_recovery_paste_cookies_btn_id(&scope)),
        "AuthRecoveryBanner must mount Paste from Clipboard action"
    );
    assert!(
        inspector.ids.contains(&auth_recovery_retry_btn_id(&scope)),
        "AuthRecoveryBanner must mount Retry action"
    );
    assert!(
        inspector
            .ids
            .contains(&auth_recovery_source_chip_id(&scope, 0)),
        "AuthRecoveryBanner must mount inline CookieImportSource selector chip"
    );

    let joined_text = inspector.texts.join("\n");
    assert!(
        joined_text.contains("Paste from Clipboard"),
        "rendered banner text must include 'Paste from Clipboard', got:\n{joined_text}"
    );
    assert!(
        joined_text.contains("Auto (detected)") && joined_text.contains("Firefox"),
        "rendered banner text must include CookieImportSource selector options, got:\n{joined_text}"
    );
}

#[test]
fn test_reddit_h_keybind_on_top_level_comment_stays_on_comment_and_does_not_jump_to_op() {
    use scry_plugin_reddit::model::comment::{RedditComment, RedditCommentNode};
    let mut sess = RedditTabSession::default();
    let settings = RedditSettings::default();
    sess.thread = Some(RedditCommentTree {
        submission: RedditSubmission {
            id: "op1".to_string(),
            fullname: "t3_op1".to_string(),
            subreddit: "rust".to_string(),
            author: "op_user".to_string(),
            title: "OP Post".to_string(),
            selftext: "Body".to_string(),
            permalink: "/r/rust/comments/op1/op_post/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/op1/op_post/".to_string(),
            domain: "self.rust".to_string(),
            score: 10,
            num_comments: 2,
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
        roots: vec![RedditCommentNode::Comment {
            comment: RedditComment {
                id: "c1".to_string(),
                fullname: "t1_c1".to_string(),
                parent_id: "t3_op1".to_string(),
                author: "top_commenter".to_string(),
                body: "Top-level comment".to_string(),
                score: 5,
                created_utc: 1_700_000_010,
                depth: 0,
                is_submitter: false,
                distinguished: None,
                stickied: false,
                author_flair: None,
                permalink: String::new(),
                inline_media: Vec::new(),
            },
            replies: vec![RedditCommentNode::Comment {
                comment: RedditComment {
                    id: "c2".to_string(),
                    fullname: "t1_c2".to_string(),
                    parent_id: "t1_c1".to_string(),
                    author: "nested_replier".to_string(),
                    body: "Nested reply".to_string(),
                    score: 3,
                    created_utc: 1_700_000_020,
                    depth: 1,
                    is_submitter: false,
                    distinguished: None,
                    stickied: false,
                    author_flair: None,
                    permalink: String::new(),
                    inline_media: Vec::new(),
                },
                replies: Vec::new(),
            }],
        }],
    });

    // item_key 0 = OP, 1 = c1 (top-level comment), 2 = c2 (nested reply)
    sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
    let top_nav = sess
        .find_comment_nav_neighbors(&settings, 1)
        .expect("top-level comment nav neighbors");
    assert_eq!(
        top_nav.parent_key, None,
        "h (NestParent) on a top-level comment must not jump to OP (item_key 0)"
    );

    let child_nav = sess
        .find_comment_nav_neighbors(&settings, 2)
        .expect("nested reply nav neighbors");
    assert_eq!(
        child_nav.parent_key,
        Some(1),
        "h (NestParent) on a nested reply must still jump to its parent comment"
    );
}

#[test]
fn test_reddit_threaded_j_then_k_returns_to_op_and_markdown_unescapes_and_strips_fffc() {
    use scry_core::{
        PluginTabStore, STREAM_ACTION_NEST_PARENT, STREAM_ACTION_NEXT, STREAM_ACTION_PREV, TabId,
    };
    use scry_plugin_reddit::{
        RedditComment, RedditCommentNode, RedditCommentTree, RedditMediaKind, RedditSubmission,
    };
    use scry_runtime::{
        MediaStore, PluginCore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ScrollOp, ShellWorkspace,
    };

    let mut core = RedditCore::new();
    let tab_id: TabId = 77;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let sess = tabs.entry_or_default(tab_id, false);
    sess.thread = Some(RedditCommentTree {
        submission: RedditSubmission {
            id: "1ygvism".to_string(),
            fullname: "t3_1ygvism".to_string(),
            subreddit: "nottheonion".to_string(),
            author: "op".to_string(),
            title: "OP title".to_string(),
            selftext: String::new(),
            permalink: "/r/nottheonion/comments/1ygvism/".to_string(),
            url: "https://www.reddit.com/r/nottheonion/comments/1ygvism/".to_string(),
            domain: "self.nottheonion".to_string(),
            score: 100,
            num_comments: 2,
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
        roots: vec![RedditCommentNode::Comment {
            comment: RedditComment {
                id: "c1".to_string(),
                fullname: "t1_c1".to_string(),
                parent_id: "t3_1ygvism".to_string(),
                author: "Mesoscales92".to_string(),
                body: "\\> Quoted lead-in with \u{FFFC} stray object marker".to_string(),
                score: 50,
                created_utc: 1_700_000_010,
                depth: 0,
                is_submitter: false,
                distinguished: None,
                stickied: false,
                author_flair: None,
                permalink: String::new(),
                inline_media: Vec::new(),
            },
            replies: vec![RedditCommentNode::Comment {
                comment: RedditComment {
                    id: "c2".to_string(),
                    fullname: "t1_c2".to_string(),
                    parent_id: "t1_c1".to_string(),
                    author: "replier".to_string(),
                    body: "Child reply".to_string(),
                    score: 10,
                    created_utc: 1_700_000_020,
                    depth: 1,
                    is_submitter: false,
                    distinguished: None,
                    stickied: false,
                    author_flair: None,
                    permalink: String::new(),
                    inline_media: Vec::new(),
                },
                replies: Vec::new(),
            }],
        }],
    });
    sess.thread_view_mode = Some(scry_plugin_reddit::RedditThreadViewMode::Threaded);
    sess.stream.focused_idx = 0;

    // Verify comment card body renders literal '>' (no leading '\') and strips U+FFFC
    let cards = sess.project_cards(&core.settings, scry_core::TimestampDisplayMode::SystemTime);
    let c1_text: String = cards[1]
        .1
        .body_spans
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(
        c1_text.starts_with("> Quoted lead-in"),
        "expected literal '>' without leading backslash, got: {c1_text:?}"
    );
    assert!(
        !c1_text.contains('\u{FFFC}'),
        "expected U+FFFC to be stripped, got: {c1_text:?}"
    );

    let workspace = ShellWorkspace::new();
    let mut media = MediaStore::new();
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // j from OP (0) -> first top-level comment (1)
    let out_j = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_NEXT.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));
    assert!(matches!(
        out_j.scroll_intents.first().map(|i| &i.op),
        Some(ScrollOp::AlignItem { item_key: 1, .. })
    ));

    // h on top-level comment (1) must NOT jump to OP
    let _ = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_NEST_PARENT.to_string()),
    );
    assert_eq!(tabs.get(tab_id).map(|s| s.stream.focused_idx), Some(1));

    // k on first top-level comment (1) MUST return to OP (0) with a scroll intent to item 0
    let out_k = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_PREV.to_string()),
    );
    assert_eq!(
        tabs.get(tab_id).map(|s| s.stream.focused_idx),
        Some(0),
        "k after j from OP must return focus to OP (0)"
    );
    assert!(
        matches!(
            out_k.scroll_intents.first().map(|i| &i.op),
            Some(ScrollOp::AlignItem { item_key: 0, .. })
        ),
        "k returning to OP must emit AlignItem(0) ScrollIntent, got: {:?}",
        out_k.scroll_intents
    );
}

#[test]
fn test_reddit_fetch_media_bytes_uses_reddit_browser_ua_and_image_accept_referer_headers() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    let (captured_req, bytes) = rt.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local mock");
        let addr = listener.local_addr().expect("local addr");

        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buf = vec![0u8; 4096];
            let n = stream.read(&mut buf).await.expect("read req");
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
            // Minimal valid 1x1 PNG header bytes
            let png_bytes: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png_bytes.len()
            );
            stream.write_all(header.as_bytes()).await.expect("write hdr");
            stream.write_all(png_bytes).await.expect("write body");
            req_text
        });

        let cookies = scry_runtime::cookies::SharedCookieStore::in_memory();
        cookies.write(|store| {
            store.set_domain_user_agent(
                "reddit.com",
                Some("Mozilla/5.0 (X11; Linux x86_64) TestBrowser/131.0".to_string()),
            );
        });
        let client = RedditClient::with_base_url(format!("http://{addr}"), cookies, 100, false);
        let url = format!("http://{addr}/media/sample.png");
        let body = client
            .fetch_media_bytes(&url, "scry-reddit/0.1 (desktop reader)")
            .await
            .expect("fetch_media_bytes should succeed");
        let req_text = server.await.expect("server join");
        (req_text, body)
    });

    assert!(!bytes.is_empty());
    let lower = captured_req.to_ascii_lowercase();
    assert!(
        lower.contains("user-agent: mozilla/5.0 (x11; linux x86_64) testbrowser/131.0"),
        "fetch_media_bytes must reuse the imported reddit.com browser User-Agent instead of bare scry UA, got:\n{captured_req}"
    );
    assert!(
        lower.contains("accept: image/webp"),
        "fetch_media_bytes must send image Accept header (without avif), got:\n{captured_req}"
    );
    assert!(
        lower.contains("referer: https://www.reddit.com/"),
        "fetch_media_bytes must send Reddit Referer header, got:\n{captured_req}"
    );
}

#[test]
fn test_reddit_nested_comment_parent_widening_and_readable_width_floor() {
    use scry_core::CardWidthMode;
    use scry_plugin_reddit::core::card_spec::{
        RedditCardSpec, RedditNestedCardNode, effective_reddit_nested_root_max_width,
        min_readable_nested_comment_width_px,
    };

    let make_spec = |max_width_px: f32| RedditCardSpec {
        header_items: Vec::new(),
        body_spans: Vec::new(),
        media_grid: None,
        embedded_quote: None,
        footer_pills: Vec::new(),
        nesting_depth: 0,
        is_focused: false,
        is_selected: false,
        is_stub: false,
        width_mode: CardWidthMode::Fixed,
        max_width_px,
    };

    let leaf = RedditNestedCardNode {
        item_key: 1,
        card_key: "c1".to_string(),
        raw_depth: 0,
        spec: make_spec(820.0),
        children: Vec::new(),
    };
    assert_eq!(
        effective_reddit_nested_root_max_width(&leaf, 5, 48.0, 1400.0),
        820.0,
        "standalone comment with no nested replies must keep configured max_width_px"
    );

    let deep = RedditNestedCardNode {
        item_key: 1,
        card_key: "c1".to_string(),
        raw_depth: 0,
        spec: make_spec(820.0),
        children: vec![RedditNestedCardNode {
            item_key: 2,
            card_key: "c2".to_string(),
            raw_depth: 1,
            spec: make_spec(820.0),
            children: vec![RedditNestedCardNode {
                item_key: 3,
                card_key: "c3".to_string(),
                raw_depth: 2,
                spec: make_spec(820.0),
                children: vec![RedditNestedCardNode {
                    item_key: 4,
                    card_key: "c4".to_string(),
                    raw_depth: 3,
                    spec: make_spec(820.0),
                    children: Vec::new(),
                }],
            }],
        }],
    };
    assert_eq!(deep.max_descendant_depth(), 3);
    assert_eq!(
        effective_reddit_nested_root_max_width(&deep, 5, 48.0, 1400.0),
        820.0 + 3.0 * 48.0,
        "parent comment with 3 nested reply levels must widen into unused viewport space"
    );
    assert_eq!(
        effective_reddit_nested_root_max_width(&deep, 5, 48.0, 900.0),
        900.0,
        "widened parent comment must clamp cleanly to stream_avail_w"
    );
    assert!(
        min_readable_nested_comment_width_px(1.0) >= 360.0,
        "readable nested comment width floor must prevent squeezing below 360px at 1.0x"
    );
}

#[test]
fn test_reddit_tab_activated_rehydrates_evicted_media_and_prunes_stale_keys() {
    use scry_core::{EphemeralMediaRole, PluginTabStore, TabId};
    use scry_plugin_reddit::core::reddit_media_key;
    use scry_plugin_reddit::{REDDIT_PLUGIN_ID, RedditMessage};
    use scry_runtime::{
        MediaStore, PluginCore, PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext,
        ShellWorkspace,
    };

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    rt.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local mock");
        let addr = listener.local_addr().expect("local addr");
        let png_bytes: &'static [u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE,
        ];
        let _server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = vec![0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    png_bytes.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(png_bytes).await;
            }
        });

        let sandbox = scry_core::TestSandbox::new("reddit_rehydrate_test");
        let unique_dir = sandbox.path().to_path_buf();
        let mut core = RedditCore::with_base_url(format!("http://{addr}"), unique_dir.clone());
        let ws = ShellWorkspace::new();
        let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();

        let tab_a: TabId = 501;
        let thumb_url = format!("http://{addr}/thumb.png");
        let full_url = format!("http://{addr}/full.png");
        let route_a = RedditRoute::Thread {
            subreddit: "rust".to_string(),
            submission_id: "evict1".to_string(),
            slug: None,
            comment_id: None,
            sort: None,
        };

        let thumb_key = reddit_media_key(tab_a, false, &thumb_url);
        let full_key = reddit_media_key(tab_a, true, &full_url);
        media.store_ephemeral_bytes(tab_a, EphemeralMediaRole::Thumbnail, false, &thumb_key, png_bytes);
        media.store_ephemeral_bytes(tab_a, EphemeralMediaRole::FullOriginal, false, &full_key, png_bytes);

        {
            let sess = tabs.entry_or_default(tab_a, false);
            sess.route = route_a.clone();
            sess.thread = Some(RedditCommentTree {
                submission: RedditSubmission {
                    id: "evict1".to_string(),
                    fullname: "t3_evict1".to_string(),
                    subreddit: "rust".to_string(),
                    author: "op".to_string(),
                    title: "Eviction Test".to_string(),
                    selftext: String::new(),
                    permalink: "/r/rust/comments/evict1/".to_string(),
                    url: full_url.clone(),
                    domain: "i.redd.it".to_string(),
                    score: 10,
                    num_comments: 0,
                    created_utc: 1_700_000_000,
                    flair_text: None,
                    over_18: false,
                    spoiler: false,
                    stickied: false,
                    locked: false,
                    archived: false,
                    media: RedditMediaKind::Image {
                        url: full_url.clone(),
                        thumb_url: Some(thumb_url.clone()),
                        width: Some(100),
                        height: Some(100),
                    },
                    crosspost: None,
                },
                roots: Vec::new(),
            });
            sess.downloaded_media.insert(thumb_url.clone(), thumb_key.clone());
            sess.downloaded_media.insert(full_url.clone(), full_key.clone());
            sess.stream
                .set_media_expansion_mode(0, None, scry_core::MediaExpansionMode::Fit);
        }

        // Simulate MediaStore eviction of Tab A's ephemeral bytes (e.g. stash/budget sweep)
        let _ = media.purge_tab_ephemeral(tab_a);
        assert!(!media.has_private_bytes(&thumb_key));
        assert!(!media.has_private_bytes(&full_key));

        // Switching back to Tab A (`TabActivated`) MUST prune stale keys and rehydrate both!
        let out = core.on_event(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, REDDIT_PLUGIN_ID, Some(tab_a), &[]),
                media: &mut media,
            },
            PluginEvent::TabActivated {
                tab_id: tab_a,
                route: route_a.clone(),
                is_private: false,
            },
        );
        let mut pending = out.tasks;
        while !pending.is_empty() {
            let mut next = Vec::new();
            for m in pending.collect_all().await {
                let u = core.update(
                    PluginUpdateContext::default(),
                    PluginStateRef {
                        tabs: &mut tabs,
                        topology: PluginTopology::new(&ws, REDDIT_PLUGIN_ID, Some(tab_a), &[]),
                        media: &mut media,
                    },
                    m,
                );
                if !u.tasks.is_empty() {
                    next.push(u.tasks);
                }
            }
            pending = scry_plugin_sdk::PluginTask::batch(next);
        }

        let tk = tabs
            .get(tab_a)
            .and_then(|s| s.media_key_for_url(&thumb_url))
            .expect("thumb_key rehydrated");
        let fk = tabs
            .get(tab_a)
            .and_then(|s| s.media_key_for_url(&full_url))
            .expect("full_key rehydrated");
        assert!(
            media.has_private_bytes(&tk),
            "TabActivated must rehydrate evicted Reddit thumbnail media"
        );
        assert!(
            media.has_private_bytes(&fk),
            "TabActivated must rehydrate evicted Reddit expanded original media"
        );

        // Also verify ActivateMediaTile re-downloads if an expanded original was evicted
        let _ = media.purge_tab_ephemeral_originals(tab_a);
        assert!(!media.has_private_bytes(&fk));
        let out_click = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, REDDIT_PLUGIN_ID, Some(tab_a), &[]),
                media: &mut media,
            },
            RedditMessage::ActivateMediaTile {
                tab_id: tab_a,
                item_key: 0,
                attachment_idx: 0,
                full_url: full_url.clone(),
                is_video: false,
            },
        );
        // First click collapses, second click re-expands and must re-download evicted original
        let _ = out_click.tasks.collect_all().await;
        let out_click2 = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, REDDIT_PLUGIN_ID, Some(tab_a), &[]),
                media: &mut media,
            },
            RedditMessage::ActivateMediaTile {
                tab_id: tab_a,
                item_key: 0,
                attachment_idx: 0,
                full_url: full_url.clone(),
                is_video: false,
            },
        );
        for m in out_click2.tasks.collect_all().await {
            let _ = core.update(
                PluginUpdateContext::default(),
                PluginStateRef {
                    tabs: &mut tabs,
                    topology: PluginTopology::new(&ws, REDDIT_PLUGIN_ID, Some(tab_a), &[]),
                    media: &mut media,
                },
                m,
            );
        }
        assert!(
            media.has_private_bytes(&fk),
            "Re-expanding a previously evicted Reddit image must re-download its bytes"
        );
    });
}

#[test]
fn test_reddit_collapsing_comment_hides_children_not_itself() {
    use scry_plugin_reddit::{RedditComment, RedditSettings, project_comment_card};

    let comment = RedditComment {
        id: "c1".to_string(),
        fullname: "t1_c1".to_string(),
        parent_id: "t3_post1".to_string(),
        author: "alice".to_string(),
        body: "Parent comment body stays visible when children are collapsed.".to_string(),
        score: 42,
        created_utc: 1_700_000_000,
        depth: 0,
        is_submitter: false,
        distinguished: None,
        author_flair: None,
        stickied: false,
        permalink: String::new(),
        inline_media: Vec::new(),
    };
    let settings = RedditSettings::default();
    let spec = project_comment_card(
        &comment,
        true,
        3,
        true,
        &settings,
        scry_core::TimestampDisplayMode::SystemTime,
        true,
        false,
    );
    let expanded_with_replies = project_comment_card(
        &comment,
        false,
        0,
        true,
        &settings,
        scry_core::TimestampDisplayMode::SystemTime,
        false,
        false,
    );
    assert!(
        expanded_with_replies
            .footer_pills
            .iter()
            .any(|p| p.label == "− Collapse"),
        "expanded comment with replies must render '− Collapse' button"
    );

    assert!(
        !spec.is_stub,
        "Collapsing a comment must collapse its children, NOT turn the comment itself into a stub"
    );
    let body_text: String = spec
        .body_spans
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("");
    assert!(
        body_text.contains("Parent comment body stays visible"),
        "Collapsed comment must retain its own body text, got: {body_text:?}"
    );
    assert!(
        spec.footer_pills.iter().any(|p| p.label.contains("3")),
        "Collapsed comment must show a footer pill indicating 3 hidden replies, got: {:?}",
        spec.footer_pills
    );
}

#[cfg(feature = "egui")]
#[test]
fn test_reddit_flat_expanded_reply_renders_indented_under_parent() {
    use scry_core::{ImageScalingMode, KeyModifiers, PluginTabStore, ScrollPrefs, TabId};
    use scry_egui::{AppPalette, EguiViewContext, PluginView};
    use scry_plugin_reddit::egui_view::RedditEguiView;
    use scry_plugin_reddit::RedditThreadViewMode;
    use scry_runtime::{MediaStore, PluginSnapshot, PluginTopology, ShellWorkspace};

    let core = RedditCore::new();
    let mut view = RedditEguiView::new();
    let workspace = ShellWorkspace::new();
    let media = MediaStore::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();

    let tab_id: TabId = 901;
    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "sub99".to_string(),
        slug: None,
        comment_id: None,
        sort: None,
    };

    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = route.clone();
        sess.thread_view_mode = Some(RedditThreadViewMode::Flat);
        // build_deep_thread_fixture: c1 ("Root 1") -> (c1a "Child 1a", c1b "Child 1b"), c2 -> (c2a)
        sess.thread = Some(build_deep_thread_fixture());
        sess.flat_expanded_replies.insert(vec!["c1".to_string()]);
    }

    let egui_ctx = egui::Context::default();
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 900.0),
        )),
        ..Default::default()
    };
    let mut parent_text_x: Option<f32> = None;
    let mut close_btn_x: Option<f32> = None;
    let mut child_xs: Vec<f32> = Vec::new();
    for _ in 0..2 {
        parent_text_x = None;
        close_btn_x = None;
        child_xs.clear();
        let snap = PluginSnapshot {
            tabs: &tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &media,
        };
        let mut out = egui_ctx.run_ui(raw_input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let vctx = EguiViewContext {
                    is_private: false,
                    search: None,
                    hint_mode: None,
                    palette: AppPalette::default(),
                    window_size: egui::Vec2::new(1280.0, 900.0),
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
                view.ui(ui, &core, tab_id, &route, snap, &vctx, &mut |_| {});
            });
        });
        fn walk(
            shape: &egui::epaint::Shape,
            parent_x: &mut Option<f32>,
            close_x: &mut Option<f32>,
            child_xs: &mut Vec<f32>,
        ) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    let s = t.galley.text();
                    if s.contains("Root comment 1") {
                        *parent_x = Some(t.pos.x);
                    }
                    if s.trim() == "Close" {
                        *close_x = Some(t.pos.x);
                    }
                    if s.contains("Child 1a") {
                        child_xs.push(t.pos.x);
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk(s, parent_x, close_x, child_xs);
                    }
                }
                _ => {}
            }
        }
        for cs in &out.shapes {
            walk(&cs.shape, &mut parent_text_x, &mut close_btn_x, &mut child_xs);
        }
        out.textures_delta.clear();
    }

    let px = parent_text_x.expect("parent comment text rendered");
    let cx = close_btn_x.expect("expanded inline reply 'Close' button rendered");
    assert!(
        cx > px + 16.0,
        "Expanded inline reply in Flat mode must be nested/indented right of parent (parent_x={px}, inline_close_x={cx}, child_xs={child_xs:?})"
    );
    assert_eq!(
        child_xs.len(),
        2,
        "Expected both inline expanded reply and chronological root comment for Child 1a, got {child_xs:?}"
    );
    assert!(
        child_xs[0] > px + 16.0 && (child_xs[1] - px).abs() < 1.0,
        "Inline reply must be indented right of parent ({px}) while chronological root stays flush-left: child_xs={child_xs:?}"
    );
}

#[cfg(feature = "egui")]
#[test]
fn test_reddit_thread_expanded_image_stretches_to_fit_viewport() {
    use scry_core::{
        ImageScalingMode, KeyModifiers, MediaExpansionMode, MediaKey, PluginTabStore, ScrollPrefs,
        TabId,
    };
    use scry_egui::{AppPalette, EguiViewContext, PluginView};
    use scry_plugin_reddit::egui_view::RedditEguiView;
    use scry_runtime::{MediaStore, PluginSnapshot, PluginTopology, ShellWorkspace};

    let core = RedditCore::new();
    let mut view = RedditEguiView::new();
    let workspace = ShellWorkspace::new();
    let media = MediaStore::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();

    let tab_id: TabId = 902;
    let route = RedditRoute::Thread {
        subreddit: "rust".to_string(),
        submission_id: "img_fit".to_string(),
        slug: None,
        comment_id: None,
        sort: None,
    };

    // Write a real 1024x1024 PNG in a TestSandbox so EguiMediaStore loads real image bytes.
    let sandbox = scry_core::TestSandbox::new("reddit_expanded_img_fit");
    let img_path = sandbox.path().join("full_1024.png");
    std::fs::write(
        &img_path,
        include_bytes!("../../../assets/icons/dark/scry-1024.png"),
    )
    .expect("save 1024x1024 png");

    let full_url = "https://i.redd.it/full_1024x1024.png".to_string();
    let thumb_url = "https://preview.redd.it/thumb_1024x1024.png".to_string();

    let sub = RedditSubmission {
        id: "img_fit".to_string(),
        fullname: "t3_img_fit".to_string(),
        subreddit: "rust".to_string(),
        author: "ferris".to_string(),
        title: "High-res image thread".to_string(),
        selftext: String::new(),
        permalink: "/r/rust/comments/img_fit/high_res_image_thread/".to_string(),
        url: full_url.clone(),
        domain: "i.redd.it".to_string(),
        score: 42,
        num_comments: 0,
        created_utc: 1_700_000_000,
        over_18: false,
        spoiler: false,
        stickied: false,
        locked: false,
        archived: false,
        flair_text: None,
        media: RedditMediaKind::Image {
            url: full_url.clone(),
            thumb_url: Some(thumb_url.clone()),
            width: Some(1024),
            height: Some(1024),
        },
        crosspost: None,
    };

    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = route.clone();
        sess.thread = Some(RedditCommentTree {
            submission: sub,
            roots: Vec::new(),
        });
        sess.downloaded_media
            .insert(full_url.clone(), MediaKey::Disk(img_path.clone()));
        sess.downloaded_media
            .insert(thumb_url, MediaKey::Disk(img_path));
        sess.stream
            .set_media_expansion_mode(0, None, MediaExpansionMode::Fit);
    }

    let egui_ctx = egui::Context::default();
    scry_egui::install_scry_image_loaders(&egui_ctx, media.private_bytes().clone());
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1400.0, 1000.0),
        )),
        ..Default::default()
    };

    fn find_largest_image_rect(shapes: &[egui::epaint::ClippedShape]) -> Option<egui::Rect> {
        fn walk(shape: &egui::epaint::Shape, best: &mut Option<egui::Rect>) {
            match shape {
                egui::epaint::Shape::Mesh(mesh) => {
                    if mesh.texture_id != egui::TextureId::Managed(0) {
                        let r = mesh.calc_bounds();
                        if best.is_none_or(|b| r.width() * r.height() > b.width() * b.height()) {
                            *best = Some(r);
                        }
                    }
                }
                egui::epaint::Shape::Rect(rect_shape) => {
                    if rect_shape.fill_texture_id() != egui::TextureId::Managed(0) {
                        let r = rect_shape.rect;
                        if best.is_none_or(|b| r.width() * r.height() > b.width() * b.height()) {
                            *best = Some(r);
                        }
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk(s, best);
                    }
                }
                _ => {}
            }
        }
        let mut best = None;
        for cs in shapes {
            walk(&cs.shape, &mut best);
        }
        best
    }

    let mut run_frame = |tabs: &PluginTabStore<RedditTabSession>| -> Option<egui::Rect> {
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &media,
        };
        let mut out = egui_ctx.run_ui(raw_input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let vctx = EguiViewContext {
                    is_private: false,
                    search: None,
                    hint_mode: None,
                    palette: AppPalette::default(),
                    window_size: egui::Vec2::new(1400.0, 1000.0),
                    sidebar_width: 0.0,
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
                view.ui(ui, &core, tab_id, &route, snap, &vctx, &mut |_| {});
            });
        });
        let rect = find_largest_image_rect(&out.shapes);
        out.textures_delta.clear();
        rect
    };

    let mut max_textured_rect: Option<egui::Rect> = None;
    for frame in 0..20 {
        if frame > 0 {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        max_textured_rect = run_frame(&tabs);
        if max_textured_rect.is_some_and(|r| r.width() >= 100.0) {
            break;
        }
    }

    let rect = max_textured_rect.expect("expanded Reddit image must render a textured quad");
    // In a 1400x1000 viewport (max_expanded_height = 1000 - 140 = 860), a 1024x1024 (1:1) image
    // expanded in Fit mode must stretch to fit the viewport (~860x860), NOT stay stuck at 263x263
    // inside a narrow Tight card or hardcoded 520px cap.
    assert!(
        rect.width() >= 840.0 && rect.height() >= 840.0,
        "Expanded Reddit 1024x1024 image in 1400x1000 viewport did not stretch to fit viewport: got {:.1}x{:.1}",
        rect.width(),
        rect.height()
    );

    // Also verify missing JSON dimensions (width: None, height: None) still resolve real disk
    // dimensions via MediaStore and stretch to ~860x860 instead of falling back to 320x240.
    if let Some(sess) = tabs.get_mut(tab_id)
        && let Some(ref mut tree) = sess.thread
        && let RedditMediaKind::Image {
            ref mut width,
            ref mut height,
            ..
        } = tree.submission.media
    {
        *width = None;
        *height = None;
    }
    let mut no_meta_rect: Option<egui::Rect> = None;
    for _ in 0..3 {
        no_meta_rect = run_frame(&tabs);
    }
    let no_meta = no_meta_rect.expect("expanded image without JSON dims must still render");
    assert!(
        no_meta.width() >= 840.0 && no_meta.height() >= 840.0,
        "Expanded Reddit image without JSON dims must resolve disk dims and fit viewport: got {:.1}x{:.1}",
        no_meta.width(),
        no_meta.height()
    );
}

#[test]
fn test_stream_card_expanded_media_and_nested_child_width_resolution() {
    use scry_core::{
        CardMediaTileKind, CardPadding, CardWidthMode, MediaExpansionMode, NestedCardNode,
        StreamCardSpec, StreamMediaGridSpec, StreamMediaTileSpec, compute_universal_card_width,
        resolve_nested_card_tree_widths,
    };

    let make_card = |item_key: u64, raw_depth: u16| StreamCardSpec::<()> {
        key: format!("c:{item_key}"),
        item_key,
        title: None,
        header_chips: Vec::new(),
        body_spans: Vec::new(),
        media_grid: None,
        quoted_card: None,
        media_pills: Vec::new(),
        embeds: Vec::new(),
        footer_pills: Vec::new(),
        raw_depth,
        is_focused: false,
        is_selected: false,
        is_matched: false,
        is_op: raw_depth == 0,
        is_sticky: false,
        is_category_header: false,
        dimmed: false,
        is_filtered_stub: false,
        filtered_stub_label: None,
        on_reveal_stub: None,
        on_click: None,
        on_middle_click: None,
        width_mode: CardWidthMode::Tight,
        max_width_px: 760,
        hover_target_key: None,
    };

    let parent = make_card(1, 0);
    let mut child = make_card(2, 1);
    child.media_grid = Some(StreamMediaGridSpec {
        tiles: vec![StreamMediaTileSpec {
            attachment_idx: 0,
            thumbnail: None,
            full_media: None,
            natural_dims: Some((1200, 900)),
            kind: CardMediaTileKind::Image,
            badge_label: None,
            expansion_mode: None,
            is_sub_focused: false,
            on_press: None,
            on_toggle_zoom: None,
            on_reveal_sensitive: None,
        }],
        expansion_mode: MediaExpansionMode::Fit,
        sensitive_blurred: false,
        max_expanded_height: 520.0,
    });

    let root = NestedCardNode {
        card_idx: 0,
        item_key: 1,
        raw_depth: 0,
        spec: parent,
        children: vec![NestedCardNode {
            card_idx: 1,
            item_key: 2,
            raw_depth: 1,
            spec: child,
            children: Vec::new(),
        }],
    };

    let tree = resolve_nested_card_tree_widths(
        &root,
        1360.0,
        5,
        CardPadding::new(8.0, 12.0, 8.0, 12.0),
        CardPadding::new(6.0, 10.0, 6.0, 10.0),
        36.0,
        32.0,
        &|spec| spec.width_mode,
        &|spec| spec.effective_max_width_px(false),
        &|spec, padding, avail_w| {
            let u_spec = spec.to_universal_card_spec_with_media(1.0, padding, false, 1000.0, |t| {
                t.natural_dims
            });
            compute_universal_card_width(&u_spec, avail_w, spec.effective_max_width_px(false), None)
        },
    );

    let child_w = tree.children[0].outer_width;
    assert!(
        child_w > 1000.0,
        "Expanded 1200x900 child image in 1360x1000 viewport must stretch past 760px cap, got {child_w}"
    );
    assert!(
        tree.outer_width >= child_w + 36.0 - 0.5,
        "Parent card ({}) must expand to enclose expanded child ({child_w} + 36 rail overhead)",
        tree.outer_width
    );
}

#[cfg(feature = "egui")]
#[test]
fn test_reddit_egui_catalog_tile_border_fully_encloses_card() {
    use scry_core::{
        ImageScalingMode, KeyModifiers, ListingViewMode, MediaKey, PluginTabStore, ScrollPrefs,
        TabId,
    };
    use scry_egui::{AppPalette, EguiViewContext, PluginView};
    use scry_plugin_reddit::egui_view::RedditEguiView;
    use scry_plugin_reddit::model::submission::RedditListingPage;
    use scry_runtime::{MediaStore, PluginSnapshot, PluginTopology, ShellWorkspace};

    let core = RedditCore::new();
    let mut view = RedditEguiView::new();
    let workspace = ShellWorkspace::new();
    let media = MediaStore::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();

    let tab_id: TabId = 903;
    let route = RedditRoute::Subreddit {
        subreddit: "rust".to_string(),
        sort: RedditListingSort::Hot,
        time: None,
    };

    let sandbox = scry_core::TestSandbox::new("reddit_egui_catalog_border");
    let img_path = sandbox.path().join("thumb.png");
    std::fs::write(
        &img_path,
        include_bytes!("../../../assets/icons/dark/scry-256.png"),
    )
    .expect("save thumb png");
    let thumb_url = "https://preview.redd.it/cat_thumb.png".to_string();

    let sub = RedditSubmission {
        id: "cat1".to_string(),
        fullname: "t3_cat1".to_string(),
        subreddit: "rust".to_string(),
        author: "ferris_the_crab".to_string(),
        title: "A catalog post with flair, thumbnail, and stats line".to_string(),
        selftext: "Teaser text inside catalog card.".to_string(),
        permalink: "/r/rust/comments/cat1/catalog_post/".to_string(),
        url: thumb_url.clone(),
        domain: "i.redd.it".to_string(),
        score: 123,
        num_comments: 45,
        created_utc: 1_700_000_000,
        over_18: false,
        spoiler: false,
        stickied: false,
        locked: false,
        archived: false,
        flair_text: Some("Discussion".to_string()),
        media: RedditMediaKind::Image {
            url: thumb_url.clone(),
            thumb_url: Some(thumb_url.clone()),
            width: Some(256),
            height: Some(256),
        },
        crosspost: None,
    };

    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = route.clone();
        sess.listing_view_mode = Some(ListingViewMode::Catalog);
        sess.listing = Some(RedditListingPage {
            submissions: vec![sub],
            after: None,
            before: None,
        });
        sess.downloaded_media
            .insert(thumb_url, MediaKey::Disk(img_path));
    }

    let egui_ctx = egui::Context::default();
    scry_egui::install_scry_image_loaders(&egui_ctx, media.private_bytes().clone());
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 900.0),
        )),
        ..Default::default()
    };

    let mut tile_borders: Vec<(egui::Rect, egui::Rect, f32)> = Vec::new();
    for _ in 0..2 {
        tile_borders.clear();
        let snap = PluginSnapshot {
            tabs: &tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &media,
        };
        let mut out = egui_ctx.run_ui(raw_input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let vctx = EguiViewContext {
                    is_private: false,
                    search: None,
                    hint_mode: None,
                    palette: AppPalette::default(),
                    window_size: egui::Vec2::new(1280.0, 900.0),
                    sidebar_width: 0.0,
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
                view.ui(ui, &core, tab_id, &route, snap, &vctx, &mut |_| {});
            });
        });

        fn collect_tile_borders(
            clip: egui::Rect,
            shape: &egui::epaint::Shape,
            out: &mut Vec<(egui::Rect, egui::Rect, f32)>,
        ) {
            match shape {
                egui::epaint::Shape::Rect(rs) => {
                    if rs.stroke.width >= 1.0 && rs.rect.width() >= 150.0 && rs.rect.height() >= 150.0
                    {
                        out.push((rs.rect, clip, rs.stroke.width));
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_tile_borders(clip, s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in &out.shapes {
            collect_tile_borders(cs.clip_rect, &cs.shape, &mut tile_borders);
        }
        out.textures_delta.clear();
    }

    assert!(
        !tile_borders.is_empty(),
        "Expected at least one catalog tile border rect"
    );
    for (rect, clip, sw) in &tile_borders {
        // Every side of the stroked tile border (including half-stroke extent) must fit inside
        // its clip_rect so no edge (bottom/right/top/left) is clipped off!
        assert!(
            rect.min.x >= clip.min.x - 0.1
                && rect.min.y >= clip.min.y - 0.1
                && rect.max.x <= clip.max.x + 0.1
                && rect.max.y <= clip.max.y + 0.1,
            "Catalog tile border is clipped! rect={rect:?}, clip={clip:?}, stroke_w={sw}"
        );
    }
}

#[test]
fn reddit_gif_posts_and_comment_gifs_play_on_activate_keybind() {
    use scry_core::{MediaExpansionMode, PluginTabStore, STREAM_ACTION_ACTIVATE, TabId};
    use scry_plugin_reddit::model::comment::RedditComment;
    use scry_plugin_sdk::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{MediaStore, ShellWorkspace};

    // 1. RedGIFs post with `preview.reddit_video_preview` must parse as Video (not ExternalLink).
    let redgifs_json = serde_json::json!({
        "id": "rg1",
        "subreddit": "gifs",
        "author": "gif_op",
        "title": "RedGIFs animated clip",
        "selftext": "",
        "permalink": "/r/gifs/comments/rg1/redgifs_clip/",
        "url": "https://www.redgifs.com/watch/exampleclip",
        "domain": "redgifs.com",
        "score": 420,
        "num_comments": 12,
        "created_utc": 1700001000.0,
        "is_self": false,
        "is_video": false,
        "preview": {
            "images": [{
                "source": {
                    "url": "https://external-preview.redd.it/poster.jpg?auto=webp&amp;s=abc",
                    "width": 720,
                    "height": 1280
                }
            }],
            "reddit_video_preview": {
                "fallback_url": "https://v.redd.it/preview123/DASH_720.mp4",
                "dash_url": "https://v.redd.it/preview123/DASHPlaylist.mpd",
                "duration": 8,
                "width": 720,
                "height": 1280,
                "is_gif": true
            }
        }
    });
    let redgifs_sub = RedditSubmission::from_json_data(&redgifs_json).expect("parse redgifs");
    assert!(
        matches!(
            &redgifs_sub.media,
            RedditMediaKind::Video { fallback_url, .. }
                if fallback_url == "https://v.redd.it/preview123/DASH_720.mp4"
        ),
        "RedGIFs with preview.reddit_video_preview must parse as Video, got {:?}",
        redgifs_sub.media
    );

    // 2. Imgur `.gifv` link (including `m.imgur.com` & mixed-case `.Gifv`) resolves to MP4 Video.
    let imgur_gifv_json = serde_json::json!({
        "id": "ig1",
        "subreddit": "gifs",
        "author": "imgur_op",
        "title": "Imgur gifv clip",
        "selftext": "",
        "permalink": "/r/gifs/comments/ig1/imgur_gifv/",
        "url": "https://m.imgur.com/sample99.Gifv",
        "domain": "m.imgur.com",
        "score": 88,
        "num_comments": 3,
        "created_utc": 1700001010.0,
        "is_self": false,
        "is_video": false
    });
    let imgur_sub = RedditSubmission::from_json_data(&imgur_gifv_json).expect("parse imgur gifv");
    assert!(
        matches!(
            &imgur_sub.media,
            RedditMediaKind::Video { fallback_url, .. }
                if fallback_url == "https://i.imgur.com/sample99.mp4"
        ),
        "Imgur .gifv must parse as Video with .mp4 fallback_url, got {:?}",
        imgur_sub.media
    );

    // 2b. HTML-scraped Subreddit listings must also classify RedGIFs & Imgur .gifv as Video.
    let scraped_html = r#"
        <html><body>
        <shreddit-post id="t3_hrg1" post-title="HTML RedGIFs" author="op1" subreddit-prefixed-name="r/gifs"
            permalink="/r/gifs/comments/hrg1/html_redgifs/" content-href="https://www.redgifs.com/watch/htmlclip"
            domain="redgifs.com" score="12" comment-count="1" post-type="link" created-timestamp="2024-01-01T00:00:00Z">
        </shreddit-post>
        <shreddit-post id="t3_hig1" post-title="HTML Imgur gifv" author="op2" subreddit-prefixed-name="r/gifs"
            permalink="/r/gifs/comments/hig1/html_imgur/" content-href="https://i.imgur.com/html99.gifv"
            domain="i.imgur.com" score="9" comment-count="0" post-type="link" created-timestamp="2024-01-01T00:00:00Z">
        </shreddit-post>
        </body></html>
    "#;
    let scraped = scry_plugin_reddit::model::html_scrape::parse_subreddit_html(scraped_html, "gifs")
        .expect("parse shreddit html");
    assert_eq!(scraped.submissions.len(), 2);
    assert!(
        matches!(
            &scraped.submissions[0].media,
            RedditMediaKind::Video { fallback_url, .. }
                if fallback_url == "https://www.redgifs.com/watch/htmlclip"
        ),
        "HTML-scraped RedGIFs must parse as Video, got {:?}",
        scraped.submissions[0].media
    );
    assert!(
        matches!(
            &scraped.submissions[1].media,
            RedditMediaKind::Video { fallback_url, .. }
                if fallback_url == "https://i.imgur.com/html99.mp4"
        ),
        "HTML-scraped Imgur .gifv must parse as Video, got {:?}",
        scraped.submissions[1].media
    );

    // 3. Crosspost wrapping a `v.redd.it` video/GIF must inherit Video from crosspost_parent_list.
    let xpost_vid_json = serde_json::json!({
        "id": "xpv1",
        "subreddit": "all",
        "author": "xposter",
        "title": "Crossposted v.redd.it GIF",
        "selftext": "",
        "permalink": "/r/all/comments/xpv1/crossposted_gif/",
        "url": "https://v.redd.it/parentclip",
        "domain": "v.redd.it",
        "score": 50,
        "num_comments": 2,
        "created_utc": 1700001020.0,
        "is_self": false,
        "is_video": false,
        "crosspost_parent_list": [{
            "id": "orig_v1",
            "subreddit": "gifs",
            "author": "orig_op",
            "title": "Original GIF",
            "permalink": "/r/gifs/comments/orig_v1/original_gif/",
            "score": 900,
            "num_comments": 40,
            "created_utc": 1700000500.0,
            "is_video": true,
            "secure_media": {
                "reddit_video": {
                    "fallback_url": "https://v.redd.it/parentclip/DASH_480.mp4",
                    "duration": 6,
                    "is_gif": true
                }
            }
        }]
    });
    let xpost_sub = RedditSubmission::from_json_data(&xpost_vid_json).expect("parse xpost video");
    assert!(
        matches!(
            &xpost_sub.media,
            RedditMediaKind::Video { fallback_url, .. }
                if fallback_url == "https://v.redd.it/parentclip/DASH_480.mp4"
        ),
        "Crosspost wrapping v.redd.it must parse as Video, got {:?}",
        xpost_sub.media
    );

    // 4. RedGIFs watch URL without `preview.reddit_video_preview` still parses as Video.
    let redgifs_bare_json = serde_json::json!({
        "id": "rg2",
        "subreddit": "gifs",
        "author": "gif_op",
        "title": "Bare RedGIFs clip",
        "selftext": "",
        "permalink": "/r/gifs/comments/rg2/bare_redgifs/",
        "url": "https://www.redgifs.com/watch/bareclip",
        "domain": "redgifs.com",
        "score": 10,
        "num_comments": 1,
        "created_utc": 1700001030.0,
        "is_self": false,
        "is_video": false
    });
    let redgifs_bare = RedditSubmission::from_json_data(&redgifs_bare_json).expect("parse bare redgifs");
    assert!(
        matches!(
            &redgifs_bare.media,
            RedditMediaKind::Video { fallback_url, .. }
                if fallback_url == "https://www.redgifs.com/watch/bareclip"
        ),
        "Bare RedGIFs watch URL must parse as Video, got {:?}",
        redgifs_bare.media
    );

    // 5. Inside a thread, pressing lowercase 'o' (`STREAM_ACTION_ACTIVATE`):
    //    - On a RedGIFs OP post -> must NOT open external browser (`cross_url_actions` empty).
    //    - On a comment with an inline Giphy GIF -> must expand the comment GIF inline!
    let mut core = RedditCore::new();
    core.is_sandboxed = true;
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let mut media = MediaStore::new();
    let workspace = ShellWorkspace::new();
    let route = RedditRoute::Thread {
        subreddit: "gifs".to_string(),
        submission_id: "rg1".to_string(),
        slug: None,
        comment_id: None,
        sort: None,
    };
    let tab_id: TabId = 904;
    let comment_with_gif = RedditComment {
        id: "c_gif".to_string(),
        fullname: "t1_c_gif".to_string(),
        parent_id: "t3_rg1".to_string(),
        author: "commenter".to_string(),
        body: "Nice clip!".to_string(),
        score: 15,
        created_utc: 1700001050,
        depth: 0,
        is_submitter: false,
        stickied: false,
        distinguished: None,
        author_flair: None,
        permalink: "/r/gifs/comments/rg1/redgifs_clip/c_gif/".to_string(),
        inline_media: vec![scry_plugin_reddit::model::comment::RedditInlineMedia {
            id: "giphy|abc12345".to_string(),
            url: "https://media.giphy.com/media/abc12345/giphy.gif".to_string(),
            thumb_url: Some("https://media.giphy.com/media/abc12345/200w.gif".to_string()),
            is_gif: true,
            width: Some(480),
            height: Some(360),
        }],
    };
    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = route.clone();
        sess.thread = Some(RedditCommentTree {
            submission: redgifs_sub,
            roots: vec![scry_plugin_reddit::model::comment::RedditCommentNode::Comment {
                comment: comment_with_gif,
                replies: Vec::new(),
            }],
        });
        sess.stream.focused_idx = 0;
    }

    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };

    // Press 'o' on OP (RedGIFs video): must NOT open external browser.
    let out_op = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_ACTIVATE.to_string()),
    );
    assert!(
        out_op.cross_url_actions.is_empty(),
        "Pressing 'o' on RedGIFs OP must play video, not open external browser: {:?}",
        out_op.cross_url_actions
    );

    assert!(
        !tabs.get(tab_id).unwrap().has_expanded_gif(&core.settings),
        "No GIF should be reported expanded before activating the comment GIF"
    );

    // Move focus to comment 1 (with inline Giphy GIF) and press 'o': must expand inline!
    tabs.get_mut(tab_id).unwrap().stream.focused_idx = 1;
    let _out_comment = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_ACTIVATE.to_string()),
    );
    assert_eq!(
        tabs.get(tab_id)
            .unwrap()
            .stream
            .media_expansion_mode(1, None),
        MediaExpansionMode::Fit,
        "Pressing 'o' on a comment with an inline GIF must expand & play the GIF inline"
    );
    assert!(
        tabs.get(tab_id).unwrap().has_expanded_gif(&core.settings),
        "Expanded inline GIF must report has_expanded_gif() == true so iced ticks animation frames"
    );
}

#[cfg(feature = "egui")]
#[test]
fn reddit_expanding_image_with_e_scrolls_expanded_media_into_view() {
    use scry_core::{
        ImageScalingMode, KeyModifiers, MediaKey, PluginTabStore,
        STREAM_ACTION_TOGGLE_INLINE_EXPAND, ScrollPrefs, TabId, TimestampDisplayMode,
    };
    use scry_egui::{AppPalette, EguiViewContext, PluginView};
    use scry_plugin_reddit::egui_view::RedditEguiView;
    use scry_plugin_reddit::model::submission::RedditListingPage;
    use scry_plugin_sdk::plugin::{
        PluginEvent, PluginSnapshot, PluginStateRef, PluginTopology, PluginUpdateContext,
    };
    use scry_plugin_sdk::{ScrollAlignMode, ScrollOp, ScrollSlot};
    use scry_runtime::{MediaStore, ShellWorkspace};

    let sb = scry_core::TestSandbox::new("reddit_expand_scroll_e");
    let img_path = sb.path().join("tall_post.png");
    std::fs::write(
        &img_path,
        include_bytes!("../../../assets/icons/dark/scry-256.png"),
    )
    .expect("write png");

    let mut core = RedditCore::new();
    core.is_sandboxed = true;
    let mut view = RedditEguiView::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let mut media = MediaStore::new();
    let workspace = ShellWorkspace::new();
    let route = RedditRoute::Thread {
        subreddit: "pics".to_string(),
        submission_id: "tall1".to_string(),
        slug: None,
        comment_id: None,
        sort: None,
    };
    let tab_id: TabId = 905;
    let img_url = "https://i.redd.it/tall_post.png".to_string();

    // OP post with multi-line selftext BEFORE the image so that when the image expands inside a
    // 700px viewport, card_height > viewport_height while card_top is near the top of the viewport.
    let op_sub = RedditSubmission {
        id: "tall1".to_string(),
        fullname: "t3_tall1".to_string(),
        subreddit: "pics".to_string(),
        author: "photographer".to_string(),
        title: "Tall photo with long description above it".to_string(),
        selftext: "Line 1 of context.\n\nLine 2 of context.\n\nLine 3 of context.\n\nLine 4 of context.\n\nLine 5 of context.\n\nLine 6 of context.".to_string(),
        permalink: "/r/pics/comments/tall1/tall_photo/".to_string(),
        url: img_url.clone(),
        domain: "i.redd.it".to_string(),
        score: 500,
        num_comments: 2,
        created_utc: 1_700_000_000,
        over_18: false,
        spoiler: false,
        stickied: false,
        locked: false,
        archived: false,
        flair_text: None,
        media: RedditMediaKind::Image {
            url: img_url.clone(),
            thumb_url: Some(img_url.clone()),
            width: Some(800),
            height: Some(1200),
        },
        crosspost: None,
    };

    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = route.clone();
        sess.thread = Some(RedditCommentTree {
            submission: op_sub,
            roots: Vec::new(),
        });
        sess.listing = Some(RedditListingPage::default());
        sess.stream.focused_idx = 0;
        sess.downloaded_media
            .insert(img_url.clone(), MediaKey::Disk(img_path));
    }

    let egui_ctx = egui::Context::default();
    scry_egui::install_scry_image_loaders(&egui_ctx, media.private_bytes().clone());
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 700.0),
        )),
        ..Default::default()
    };

    let run_frame = |egui_ctx: &egui::Context,
                     view: &mut RedditEguiView,
                     core: &RedditCore,
                     tabs: &PluginTabStore<RedditTabSession>,
                     workspace: &ShellWorkspace,
                     media: &MediaStore| {
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, "reddit", Some(tab_id), &[]),
            media,
        };
        let mut out = egui_ctx.run_ui(raw_input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let vctx = EguiViewContext {
                    is_private: false,
                    search: None,
                    hint_mode: None,
                    palette: AppPalette::default(),
                    window_size: egui::Vec2::new(1280.0, 700.0),
                    sidebar_width: 0.0,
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
                view.ui(ui, core, tab_id, &route, snap, &vctx, &mut |_| {});
            });
        });
        out.textures_delta.clear();
    };

    // Prime initial collapsed layout.
    for _ in 0..2 {
        run_frame(&egui_ctx, &mut view, &core, &tabs, &workspace, &media);
    }

    // Press 'e' (`STREAM_ACTION_TOGGLE_INLINE_EXPAND`) on the OP card.
    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };
    let outcome = core.on_event(
        ctx,
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        PluginEvent::KeybindAction(STREAM_ACTION_TOGGLE_INLINE_EXPAND.to_string()),
    );

    // 1. Assert ScrollIntent targets the Media slot with ExpandedMedia alignment (not Card/ExpandedCard).
    assert!(
        outcome.scroll_intents.iter().any(|intent| matches!(
            &intent.op,
            ScrollOp::AlignItem {
                item_key: 0,
                slot: ScrollSlot::Media | ScrollSlot::MediaAttachment(_),
                mode: ScrollAlignMode::ExpandedMedia { is_expanded: true, .. },
                ..
            }
        )),
        "Expanding Reddit image with 'e' must emit ScrollAlignMode::ExpandedMedia on Media slot, got {:?}",
        outcome.scroll_intents
    );

    for intent in &outcome.scroll_intents {
        view.on_scroll_intent(intent);
    }
    for _ in 0..3 {
        run_frame(&egui_ctx, &mut view, &core, &tabs, &workspace, &media);
    }

    // 2. Assert viewport actually scrolled down so the expanded image below the selftext is in view!
    let scroll_y = view
        .stream_state(tab_id)
        .map(|s| s.stream.scroll_y)
        .unwrap_or(0.0);
    assert!(
        scroll_y > 20.0,
        "Expected viewport to scroll down to reveal expanded image below selftext, but scroll_y={scroll_y}"
    );

    // 3. Assert async `MediaFetched { is_orig: true }` for the focused expanded card also re-emits
    //    `ScrollAlignMode::ExpandedMedia` on `ScrollSlot::Media` so images without upfront dims align.
    let fetched_out = core.update(
        PluginUpdateContext {
            active_tab: Some(tab_id),
            ..Default::default()
        },
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&workspace, "reddit", Some(tab_id), &[]),
            media: &mut media,
        },
        scry_plugin_reddit::RedditMessage::MediaFetched {
            tab_id,
            key: MediaKey::ephemeral("reddit_async_test"),
            url: img_url,
            is_orig: true,
            bytes: Some(include_bytes!("../../../assets/icons/dark/scry-256.png").to_vec()),
        },
    );
    assert!(
        fetched_out.scroll_intents.iter().any(|intent| matches!(
            &intent.op,
            ScrollOp::AlignItem {
                item_key: 0,
                slot: ScrollSlot::Media,
                mode: ScrollAlignMode::ExpandedMedia { is_expanded: true, .. },
                ..
            }
        )),
        "Async MediaFetched for focused expanded card must re-emit ExpandedMedia scroll intent, got {:?}",
        fetched_out.scroll_intents
    );
}

#[test]
fn test_reddit_gallery_multi_image_selection_expand_zoom_and_paging() {
    use scry_core::{
        EphemeralMediaRole, MediaExpansionMode, PluginTabStore, STREAM_ACTION_ACTIVATE,
        STREAM_ACTION_COPY_MEDIA, STREAM_ACTION_NEXT_ATTACHMENT, STREAM_ACTION_OPEN_LIGHTBOX,
        STREAM_ACTION_PREV_ATTACHMENT, STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
        STREAM_ACTION_TOGGLE_INLINE_EXPAND, STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
        STREAM_ACTION_ZOOM_MEDIA, StreamPageBody, TabId,
    };
    use scry_plugin_reddit::core::page_spec::{
        compute_reddit_state_hash, project_reddit_page_spec,
    };
    use scry_plugin_reddit::core::reddit_media_key;
    use scry_plugin_reddit::{RedditCommentSort, RedditGalleryItem, RedditListingPage};
    use scry_runtime::plugin::{PluginEvent, PluginStateRef, PluginTopology, PluginUpdateContext};
    use scry_runtime::{ClipboardPayload, MediaStore, ShellProfile, ShellWorkspace};

    let sandbox = scry_core::TestSandbox::new("reddit_gallery_multi_image_selection");
    let profile = ShellProfile::sandboxed("scry-test", "scry-test", false, sandbox.path());
    let pctx = profile.plugin_context("reddit");
    let mut core = RedditCore::new();
    let mut tabs: PluginTabStore<RedditTabSession> = PluginTabStore::new();
    let _ = core.init(&pctx, RedditSettings::default(), &mut tabs);
    let mut media = MediaStore::new();
    let ws = ShellWorkspace::new();

    let make_gallery = |id: &str, count: usize| {
        let items = (0..count)
            .map(|i| RedditGalleryItem {
                media_id: format!("m{i}"),
                url: format!("https://i.redd.it/{id}_{i}.png"),
                thumb_url: None,
                width: Some(800),
                height: Some(600),
                caption: Some(format!("Slide {}", i + 1)),
            })
            .collect();
        RedditSubmission {
            id: id.to_string(),
            fullname: format!("t3_{id}"),
            subreddit: "pics".to_string(),
            author: "op".to_string(),
            title: format!("{count}-image gallery"),
            selftext: String::new(),
            permalink: format!("/r/pics/comments/{id}/gallery/"),
            url: format!("https://www.reddit.com/gallery/{id}"),
            domain: "reddit.com".to_string(),
            score: 100,
            num_comments: 5,
            created_utc: 1_700_000_000,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: RedditMediaKind::Gallery { items },
            crosspost: None,
        }
    };

    let sub3 = make_gallery("gal3", 3);
    let tab_id: TabId = 101;
    let png = include_bytes!("../../../assets/icons/dark/scry-256.png").to_vec();
    {
        let sess = tabs.entry_or_default(tab_id, false);
        sess.route = RedditRoute::Subreddit {
            subreddit: "pics".to_string(),
            sort: RedditListingSort::Hot,
            time: None,
        };
        sess.listing = Some(RedditListingPage {
            submissions: vec![sub3.clone()],
            after: None,
            before: None,
        });
        for i in 0..3 {
            let u = format!("https://i.redd.it/gal3_{i}.png");
            let k = reddit_media_key(tab_id, true, &u);
            media.store_ephemeral_bytes(
                tab_id,
                EphemeralMediaRole::FullOriginal,
                false,
                &k,
                png.clone(),
            );
            sess.downloaded_media.insert(u, k);
        }
    }

    let ctx = PluginUpdateContext {
        active_tab: Some(tab_id),
        ..Default::default()
    };
    macro_rules! dispatch {
        ($action:expr) => {
            core.on_event(
                ctx.clone(),
                PluginStateRef {
                    tabs: &mut tabs,
                    topology: PluginTopology::new(&ws, "reddit", Some(tab_id), &[]),
                    media: &mut media,
                },
                PluginEvent::KeybindAction($action.to_string()),
            )
        };
    }

    let inspect_tiles = |core: &RedditCore, tabs: &PluginTabStore<RedditTabSession>| {
        let sess = tabs.get(tab_id).expect("session");
        let page = project_reddit_page_spec(
            core,
            tab_id,
            &sess.route,
            sess,
            false,
            false,
            false,
            TimestampDisplayMode::SystemTime,
        );
        match page.body {
            StreamPageBody::Stream { roots, .. } => {
                let card = &roots[0].spec;
                let grid = card.media_grid.as_ref().expect("media_grid");
                let has_exp = card.has_expanded_media();
                let tiles: Vec<_> = grid
                    .tiles
                    .iter()
                    .map(|t| {
                        (
                            t.badge_label.clone(),
                            grid.tile_expansion_mode(t),
                            t.is_sub_focused,
                        )
                    })
                    .collect();
                (has_exp, tiles)
            }
            _ => panic!("expected Stream body"),
        }
    };

    // 1. `{`/`}` cycles active attachment, updates state hash, and moves the inline sub-focus ring
    let hash0 = {
        let sess = tabs.get(tab_id).expect("sess");
        compute_reddit_state_hash(&core, &sess.route, sess, TimestampDisplayMode::SystemTime)
    };
    let (_, tiles0) = inspect_tiles(&core, &tabs);
    assert_eq!(
        tiles0,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Thumbnail, true),
            (Some("2/3".into()), MediaExpansionMode::Thumbnail, false),
            (Some("3/3".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );

    let _ = dispatch!(STREAM_ACTION_NEXT_ATTACHMENT);
    let hash1 = {
        let sess = tabs.get(tab_id).expect("sess");
        compute_reddit_state_hash(&core, &sess.route, sess, TimestampDisplayMode::SystemTime)
    };
    assert_ne!(
        hash0, hash1,
        "Cycling `}}` must invalidate compute_reddit_state_hash"
    );
    let (_, tiles1) = inspect_tiles(&core, &tabs);
    assert_eq!(
        tiles1,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Thumbnail, false),
            (Some("2/3".into()), MediaExpansionMode::Thumbnail, true),
            (Some("3/3".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );

    let _ = dispatch!(STREAM_ACTION_NEXT_ATTACHMENT);
    assert_eq!(
        tabs.get(tab_id)
            .expect("sess")
            .stream
            .active_attachment_at_path(&[0], 3),
        2
    );
    let _ = dispatch!(STREAM_ACTION_PREV_ATTACHMENT);
    assert_eq!(
        tabs.get(tab_id)
            .expect("sess")
            .stream
            .active_attachment_at_path(&[0], 3),
        1
    );

    // 2. `e` expands ONLY tile 1 (`2/3`), leaving tiles 0 & 2 as Thumbnails
    let _ = dispatch!(STREAM_ACTION_TOGGLE_INLINE_EXPAND);
    let (has_exp, tiles_after_e) = inspect_tiles(&core, &tabs);
    assert!(has_exp);
    assert_eq!(
        tiles_after_e,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Thumbnail, false),
            (Some("2/3".into()), MediaExpansionMode::Fit, true),
            (Some("3/3".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );

    // 3. `z` zooms ONLY tile 1 (`2/3`) to FullResolution
    let _ = dispatch!(STREAM_ACTION_ZOOM_MEDIA);
    let (_, tiles_after_z) = inspect_tiles(&core, &tabs);
    assert_eq!(
        tiles_after_z,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Thumbnail, false),
            (Some("2/3".into()), MediaExpansionMode::FullResolution, true),
            (Some("3/3".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );

    // 4. `Alt+e` (`TogglePostMediaExpand`) expands ALL 3 gallery tiles, and a second press collapses all 3
    let _ = dispatch!(STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND);
    let (_, tiles_after_post_expand) = inspect_tiles(&core, &tabs);
    assert_eq!(
        tiles_after_post_expand,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Fit, false),
            (Some("2/3".into()), MediaExpansionMode::Fit, true),
            (Some("3/3".into()), MediaExpansionMode::Fit, false),
        ]
    );
    let _ = dispatch!(STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND);
    let (has_exp_after_collapse, tiles_after_post_collapse) = inspect_tiles(&core, &tabs);
    assert!(!has_exp_after_collapse);
    assert_eq!(
        tiles_after_post_collapse,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Thumbnail, false),
            (Some("2/3".into()), MediaExpansionMode::Thumbnail, true),
            (Some("3/3".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );

    // 5. `E` (`ToggleAllMediaExpand`) expands all 3 gallery tiles across the stream and collapses them back
    let _ = dispatch!(STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND);
    let (_, tiles_all_exp) = inspect_tiles(&core, &tabs);
    assert!(
        tiles_all_exp
            .iter()
            .all(|(_, m, _)| *m == MediaExpansionMode::Fit)
    );
    let _ = dispatch!(STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND);
    let (_, tiles_all_col) = inspect_tiles(&core, &tabs);
    assert!(
        tiles_all_col
            .iter()
            .all(|(_, m, _)| *m == MediaExpansionMode::Thumbnail)
    );

    // 6. Lightbox (`L`) opens at index 1 with all 3 items; CopyMedia (`c`) copies tile 1
    let lb = dispatch!(STREAM_ACTION_OPEN_LIGHTBOX)
        .open_lightbox
        .expect("lightbox");
    assert_eq!(lb.items.len(), 3);
    assert_eq!(lb.initial_index, 1);
    let copy_out = dispatch!(STREAM_ACTION_COPY_MEDIA);
    assert!(matches!(
        copy_out.clipboard_write,
        Some(ClipboardPayload::Text(ref s)) if s == "https://i.redd.it/gal3_1.png"
    ));

    // 7. Thread view OP gallery: `}` then `o` expands ONLY tile 1
    {
        let sess = tabs.get_mut(tab_id).expect("sess");
        sess.route = RedditRoute::Thread {
            subreddit: "pics".to_string(),
            submission_id: "gal3".to_string(),
            slug: None,
            comment_id: None,
            sort: Some(RedditCommentSort::Best),
        };
        sess.thread = Some(RedditCommentTree {
            submission: sub3,
            roots: Vec::new(),
        });
        sess.stream.expanded_media.clear();
        sess.stream.zoomed_media.clear();
        sess.stream.active_attachments.clear();
    }
    let _ = dispatch!(STREAM_ACTION_NEXT_ATTACHMENT);
    let _ = dispatch!(STREAM_ACTION_ACTIVATE);
    let (_, thread_tiles) = inspect_tiles(&core, &tabs);
    assert_eq!(
        thread_tiles,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Thumbnail, false),
            (Some("2/3".into()), MediaExpansionMode::Fit, true),
            (Some("3/3".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );

    // 8. >4-image gallery (6 images): `{`/`}` slides the 4-tile inline window to page 2 (`5/6`, `6/6`)
    let sub6 = make_gallery("gal6", 6);
    {
        let sess = tabs.get_mut(tab_id).expect("sess");
        sess.route = RedditRoute::Subreddit {
            subreddit: "pics".to_string(),
            sort: RedditListingSort::Hot,
            time: None,
        };
        sess.thread = None;
        sess.listing = Some(RedditListingPage {
            submissions: vec![sub6],
            after: None,
            before: None,
        });
        sess.stream.expanded_media.clear();
        sess.stream.zoomed_media.clear();
        sess.stream.active_attachments.clear();
    }
    let (_, page1_tiles) = inspect_tiles(&core, &tabs);
    assert_eq!(page1_tiles.len(), 4);
    assert_eq!(
        page1_tiles[0],
        (Some("1/6".into()), MediaExpansionMode::Thumbnail, true)
    );
    assert_eq!(page1_tiles[3].0.as_deref(), Some("4/6"));

    for _ in 0..4 {
        let _ = dispatch!(STREAM_ACTION_NEXT_ATTACHMENT);
    }
    let (_, page2_tiles) = inspect_tiles(&core, &tabs);
    assert_eq!(
        page2_tiles,
        vec![
            (Some("5/6".into()), MediaExpansionMode::Thumbnail, true),
            (Some("6/6".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );

    // Expanding tile 4 (`5/6`) on page 2 expands ONLY `5/6`, preserves logical attachment_idx=4,
    // and survives `project_reddit_screenshot_cards` (hashed item_key) without reverting to Thumbnail!
    let _ = dispatch!(STREAM_ACTION_TOGGLE_INLINE_EXPAND);
    let (_, page2_exp) = inspect_tiles(&core, &tabs);
    assert_eq!(
        page2_exp,
        vec![
            (Some("5/6".into()), MediaExpansionMode::Fit, true),
            (Some("6/6".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );
    {
        let sess = tabs.get(tab_id).expect("sess");
        let cards = sess.project_cards(&core.settings, TimestampDisplayMode::SystemTime);
        let shot_cards = scry_plugin_reddit::core::page_spec::project_reddit_screenshot_cards(
            tab_id, &cards, sess,
        );
        let shot_grid = shot_cards[0].media_grid.as_ref().expect("shot media_grid");
        assert_eq!(shot_grid.tiles.len(), 2, "screenshot must keep active page 2");
        assert_eq!(shot_grid.tiles[0].attachment_idx, 4);
        assert_eq!(
            shot_grid.tile_expansion_mode(&shot_grid.tiles[0]),
            MediaExpansionMode::Fit
        );
        assert_eq!(
            shot_grid.tile_expansion_mode(&shot_grid.tiles[1]),
            MediaExpansionMode::Thumbnail
        );
        assert!(!shot_grid.tiles[0].is_sub_focused, "screenshots must suppress sub-focus ring");
    }

    // Stepping `}` twice more wraps back to page 1 (`1/6`..`4/6`) with `1/6` sub-focused
    let _ = dispatch!(STREAM_ACTION_NEXT_ATTACHMENT);
    let _ = dispatch!(STREAM_ACTION_NEXT_ATTACHMENT);
    let (_, wrapped_tiles) = inspect_tiles(&core, &tabs);
    assert_eq!(wrapped_tiles.len(), 4);
    assert_eq!(
        wrapped_tiles[0],
        (Some("1/6".into()), MediaExpansionMode::Thumbnail, true)
    );

    // 9. `selected_only` mode: selecting the 2nd post (unfiltered idx 1 -> filtered idx 0) still
    //    syncs `{`/`}` and `e` against the filtered index 0.
    let sub_a = make_gallery("gala", 2);
    let sub_b = make_gallery("galb", 3);
    {
        let sess = tabs.get_mut(tab_id).expect("sess");
        sess.listing = Some(RedditListingPage {
            submissions: vec![sub_a, sub_b],
            after: None,
            before: None,
        });
        sess.stream.expanded_media.clear();
        sess.stream.zoomed_media.clear();
        sess.stream.active_attachments.clear();
        sess.stream.focused_idx = 0;
        let key_b = scry_plugin_reddit::core::reddit_card_stream_key("sub:galb");
        sess.stream.selection.selected_keys.insert(key_b);
        sess.stream.selection.selected_only = true;
    }
    let _ = dispatch!(STREAM_ACTION_NEXT_ATTACHMENT);
    let _ = dispatch!(STREAM_ACTION_TOGGLE_INLINE_EXPAND);
    let (_, sel_tiles) = inspect_tiles(&core, &tabs);
    assert_eq!(
        sel_tiles,
        vec![
            (Some("1/3".into()), MediaExpansionMode::Thumbnail, false),
            (Some("2/3".into()), MediaExpansionMode::Fit, true),
            (Some("3/3".into()), MediaExpansionMode::Thumbnail, false),
        ]
    );
}
