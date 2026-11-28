#![recursion_limit = "512"]

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use bough_core::{AuthRecoveryKind, TestSandbox};
use bough_plugin_x::client::conversation::{
    compute_syndication_token, fetch_conversation_thread, fetch_expand_reply_cursor,
};
use bough_plugin_x::client::graphql_ops::GraphQlOpsRegistry;
use bough_plugin_x::client::{XClient, XEndpoints};
use bough_plugin_x::{ConversationDisplayMode, XCookieStore, XMediaKind, XStreamItem};
use bough_runtime::EndpointRateLimiter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mock_server<F>(handler: F) -> String
where
    F: Fn(&str, &str, &[(String, String)]) -> (u16, Vec<(String, String)>, Vec<u8>)
        + Send
        + Sync
        + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let handler = Arc::new(handler);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32_768];
                let mut total = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") || total == buf.len() {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]);
                let mut lines = raw.split("\r\n");
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");
                let mut headers = Vec::new();
                for line in lines {
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                    }
                }
                let (status, extra_headers, body) = h(method, path, &headers);
                let reason = match status {
                    200 => "OK",
                    403 => "Forbidden",
                    404 => "Not Found",
                    503 => "Service Unavailable",
                    _ => "OK",
                };
                let mut head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (hk, hv) in extra_headers {
                    head.push_str(&format!("{hk}: {hv}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });
    format!("http://{addr}")
}

fn signing_html() -> String {
    let mut key_bytes = [0x11u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    )
}

#[tokio::test]
async fn authenticated_tweet_detail_parses_ancestors_focal_notetweet_4media_quote_poll_cursors_and_modes() {
    let _sandbox = TestSandbox::new("x_auth_conversation");

    type HeaderCaptureLog = Vec<Vec<(String, String)>>;
    let cdn_headers_log: Arc<Mutex<HeaderCaptureLog>> = Arc::new(Mutex::new(Vec::new()));
    let cdn_headers_clone = Arc::clone(&cdn_headers_log);

    let cdn_base = spawn_mock_server(move |_m, _p, headers| {
        cdn_headers_clone
            .lock()
            .expect("lock")
            .push(headers.to_vec());
        (200, vec![("Content-Type".into(), "image/png".into())], vec![0x89, b'P', b'N', b'G'])
    })
    .await;

    let api_base = spawn_mock_server(move |_m, path, _headers| {
        let p = path.split('?').next().unwrap_or(path);
        match p {
            "/" | "/i/embed" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                signing_html().into_bytes(),
            ),
            "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            _ if p.ends_with("/TweetDetail") => {
                if path.contains("cursor_more_replies_1") {
                    let expanded = serde_json::json!({
                        "data": {
                            "threaded_conversation_with_injections_v2": {
                                "instructions": [{
                                    "type": "TimelineAddToModule",
                                    "moduleItems": [{
                                        "entryId": "conversationthread-300-tweet-302",
                                        "item": {
                                            "itemContent": {
                                                "itemType": "TimelineTweet",
                                                "tweet_results": {
                                                    "result": {
                                                        "__typename": "Tweet",
                                                        "rest_id": "302",
                                                        "core": {
                                                            "user_results": {
                                                                "result": {
                                                                    "rest_id": "u3",
                                                                    "legacy": {
                                                                        "name": "Deep Reply Author",
                                                                        "screen_name": "deep_dev",
                                                                        "description": ""
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        "legacy": {
                                                            "id_str": "302",
                                                            "full_text": "Expanded nested reply!",
                                                            "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                            "in_reply_to_status_id_str": "300",
                                                            "in_reply_to_screen_name": "bob_reply",
                                                            "favorite_count": 7,
                                                            "retweet_count": 0,
                                                            "reply_count": 0,
                                                            "bookmark_count": 0
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }]
                                }]
                            }
                        }
                    });
                    return (
                        200,
                        vec![("Content-Type".into(), "application/json".into())],
                        expanded.to_string().into_bytes(),
                    );
                }

                let payload = serde_json::json!({
                    "data": {
                        "threaded_conversation_with_injections_v2": {
                            "instructions": [{
                                "type": "TimelineAddEntries",
                                "entries": [
                                    {
                                        "entryId": "tweet-100",
                                        "content": {
                                            "entryType": "TimelineTimelineItem",
                                            "itemContent": {
                                                "itemType": "TimelineTweet",
                                                "tweet_results": {
                                                    "result": {
                                                        "__typename": "Tweet",
                                                        "rest_id": "100",
                                                        "core": {
                                                            "user_results": {
                                                                "result": {
                                                                    "rest_id": "u1",
                                                                    "is_blue_verified": true,
                                                                    "legacy": {
                                                                        "name": "Root Ancestor",
                                                                        "screen_name": "ancestor_alice",
                                                                        "description": "Bio https://t.co/bio1",
                                                                        "entities": {
                                                                            "description": {
                                                                                "urls": [{
                                                                                    "url": "https://t.co/bio1",
                                                                                    "expanded_url": "https://rust-lang.org",
                                                                                    "display_url": "rust-lang.org"
                                                                                }]
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        "legacy": {
                                                            "id_str": "100",
                                                            "full_text": "Upstream root post",
                                                            "created_at": "Sat Nov 28 05:00:00 +0000 2026",
                                                            "favorite_count": 10,
                                                            "retweet_count": 2,
                                                            "reply_count": 1,
                                                            "bookmark_count": 1
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    },
                                    {
                                        "entryId": "tweet-200",
                                        "content": {
                                            "entryType": "TimelineTimelineItem",
                                            "itemContent": {
                                                "itemType": "TimelineTweet",
                                                "tweet_results": {
                                                    "result": {
                                                        "__typename": "TweetWithVisibilityResults",
                                                        "tweet": {
                                                            "__typename": "Tweet",
                                                            "rest_id": "200",
                                                            "core": {
                                                                "user_results": {
                                                                    "result": {
                                                                        "rest_id": "u2",
                                                                        "legacy": {
                                                                            "name": "Focal Author",
                                                                            "screen_name": "focal_rust",
                                                                            "description": ""
                                                                        }
                                                                    }
                                                                }
                                                            },
                                                            "note_tweet": {
                                                                "note_tweet_results": {
                                                                    "result": {
                                                                        "text": "Full NoteTweet >280 chars with link https://t.co/doc99 and full detail!",
                                                                        "entity_set": {
                                                                            "urls": [{
                                                                                "url": "https://t.co/doc99",
                                                                                "expanded_url": "https://doc.rust-lang.org/std/",
                                                                                "display_url": "doc.rust-lang.org/std/"
                                                                            }]
                                                                        }
                                                                    }
                                                                }
                                                            },
                                                            "quoted_status_result": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "100",
                                                                    "core": {
                                                                        "user_results": {
                                                                            "result": {
                                                                                "rest_id": "u1",
                                                                                "legacy": {
                                                                                    "name": "Root Ancestor",
                                                                                    "screen_name": "ancestor_alice",
                                                                                    "description": ""
                                                                                }
                                                                            }
                                                                        }
                                                                    },
                                                                    "legacy": {
                                                                        "id_str": "100",
                                                                        "full_text": "Upstream root post",
                                                                        "created_at": "Sat Nov 28 05:00:00 +0000 2026"
                                                                    }
                                                                }
                                                            },
                                                            "card": {
                                                                "legacy": {
                                                                    "name": "poll2choice_text_only",
                                                                    "binding_values": [
                                                                        {"key": "choice1_label", "value": {"string_value": "Iced"}},
                                                                        {"key": "choice1_count", "value": {"string_value": "60"}},
                                                                        {"key": "choice2_label", "value": {"string_value": "egui"}},
                                                                        {"key": "choice2_count", "value": {"string_value": "40"}},
                                                                        {"key": "counts_are_final", "value": {"boolean_value": true}}
                                                                    ]
                                                                }
                                                            },
                                                            "views": {"count": "12345"},
                                                            "legacy": {
                                                                "id_str": "200",
                                                                "full_text": "Truncated legacy...",
                                                                "created_at": "Sat Nov 28 05:02:00 +0000 2026",
                                                                "in_reply_to_status_id_str": "100",
                                                                "in_reply_to_screen_name": "ancestor_alice",
                                                                "favorite_count": 99,
                                                                "retweet_count": 12,
                                                                "reply_count": 5,
                                                                "bookmark_count": 8,
                                                                "extended_entities": {
                                                                    "media": [
                                                                        {
                                                                            "id_str": "m1",
                                                                            "type": "photo",
                                                                            "media_url_https": "https://pbs.twimg.com/media/img1.jpg",
                                                                            "original_info": {"width": 1200, "height": 800}
                                                                        },
                                                                        {
                                                                            "id_str": "m2",
                                                                            "type": "photo",
                                                                            "media_url_https": "https://pbs.twimg.com/media/img2.png",
                                                                            "original_info": {"width": 800, "height": 800}
                                                                        },
                                                                        {
                                                                            "id_str": "m3",
                                                                            "type": "animated_gif",
                                                                            "media_url_https": "https://pbs.twimg.com/tweet_video_thumb/gif3.jpg",
                                                                            "original_info": {"width": 400, "height": 300},
                                                                            "video_info": {
                                                                                "variants": [{"bitrate": 0, "content_type": "video/mp4", "url": "https://video.twimg.com/tweet_video/gif3.mp4"}]
                                                                            }
                                                                        },
                                                                        {
                                                                            "id_str": "m4",
                                                                            "type": "video",
                                                                            "media_url_https": "https://pbs.twimg.com/ext_tw_video_thumb/vid4.jpg",
                                                                            "original_info": {"width": 1920, "height": 1080},
                                                                            "video_info": {
                                                                                "variants": [
                                                                                    {"content_type": "application/x-mpegURL", "url": "https://video.twimg.com/ext_tw_video/pl.m3u8"},
                                                                                    {"bitrate": 832000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext_tw_video/480p.mp4"},
                                                                                    {"bitrate": 2176000, "content_type": "video/mp4", "url": "https://video.twimg.com/ext_tw_video/1080p.mp4"}
                                                                                ]
                                                                            }
                                                                        }
                                                                    ]
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    },
                                    {
                                        "entryId": "conversationthread-300",
                                        "content": {
                                            "entryType": "TimelineTimelineModule",
                                            "items": [
                                                {
                                                    "entryId": "conversationthread-300-tweet-300",
                                                    "item": {
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "300",
                                                                    "core": {
                                                                        "user_results": {
                                                                            "result": {
                                                                                "rest_id": "u4",
                                                                                "legacy": {
                                                                                    "name": "Bob Reply",
                                                                                    "screen_name": "bob_reply",
                                                                                    "description": ""
                                                                                }
                                                                            }
                                                                        }
                                                                    },
                                                                    "legacy": {
                                                                        "id_str": "300",
                                                                        "full_text": "Late reply at 05:10",
                                                                        "created_at": "Sat Nov 28 05:10:00 +0000 2026",
                                                                        "in_reply_to_status_id_str": "200",
                                                                        "in_reply_to_screen_name": "focal_rust"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "entryId": "conversationthread-300-cursor-showmore-1",
                                                    "item": {
                                                        "itemContent": {
                                                            "itemType": "TimelineTimelineCursor",
                                                            "cursorType": "ShowMoreThreads",
                                                            "value": "cursor_more_replies_1",
                                                            "displayTreatment": {"actionText": "Show more replies"}
                                                        }
                                                    }
                                                }
                                            ]
                                        }
                                    },
                                    {
                                        "entryId": "conversationthread-301",
                                        "content": {
                                            "entryType": "TimelineTimelineModule",
                                            "items": [
                                                {
                                                    "entryId": "conversationthread-301-tweet-301",
                                                    "item": {
                                                        "itemContent": {
                                                            "itemType": "TimelineTweet",
                                                            "tweet_results": {
                                                                "result": {
                                                                    "__typename": "Tweet",
                                                                    "rest_id": "301",
                                                                    "core": {
                                                                        "user_results": {
                                                                            "result": {
                                                                                "rest_id": "u5",
                                                                                "legacy": {
                                                                                    "name": "Early Reply",
                                                                                    "screen_name": "early_carol",
                                                                                    "description": ""
                                                                                }
                                                                            }
                                                                        }
                                                                    },
                                                                    "legacy": {
                                                                        "id_str": "301",
                                                                        "full_text": "Early reply at 05:03",
                                                                        "created_at": "Sat Nov 28 05:03:00 +0000 2026",
                                                                        "in_reply_to_status_id_str": "200",
                                                                        "in_reply_to_screen_name": "focal_rust"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            ]
                                        }
                                    }
                                ]
                            }]
                        }
                    }
                });
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    payload.to_string().into_bytes(),
                )
            }
            _ => (404, vec![], b"not found".to_vec()),
        }
    })
    .await;

    let mut endpoints = XEndpoints::with_loopback_base(&api_base);
    endpoints.pbs_origin = cdn_base.clone();
    endpoints.video_origin = cdn_base.clone();

    let cookies = XCookieStore::in_memory();
    cookies.import_from_raw_str("Cookie: auth_token=valid_auth; ct0=valid_ct0", false);

    let client = XClient::new(
        endpoints,
        cookies,
        GraphQlOpsRegistry::default(),
        EndpointRateLimiter::default(),
    );

    let outcome = fetch_conversation_thread(&client, 200, false, true)
        .await
        .expect("authenticated TweetDetail fetch");
    assert!(outcome.auth_recovery.is_none());

    let mut thread = outcome.thread;
    assert_eq!(thread.ancestors.len(), 1);
    assert_eq!(thread.ancestors[0].status_id, 100);
    assert_eq!(thread.ancestors[0].author.bio, "Bio https://rust-lang.org");

    let focal = thread.focal_post.as_ref().expect("focal post 200");
    assert!(focal.is_note_tweet);
    assert_eq!(
        focal.text,
        "Full NoteTweet >280 chars with link https://doc.rust-lang.org/std/ and full detail!"
    );
    assert_eq!(focal.media.len(), 4);
    assert_eq!(focal.media[0].kind, XMediaKind::Image);
    assert!(focal.media[0].thumb_url.contains("name=small"));
    assert_eq!(focal.media[2].kind, XMediaKind::Gif);
    assert!(focal.media[2].video_mp4_url.as_deref().unwrap().ends_with("gif3.mp4"));
    assert_eq!(focal.media[3].kind, XMediaKind::Video);
    assert!(
        focal.media[3]
            .video_mp4_url
            .as_deref()
            .unwrap()
            .ends_with("1080p.mp4"),
        "must pick highest bitrate MP4 variant"
    );
    assert_eq!(focal.quoted_post.as_ref().unwrap().status_id, 100);
    let poll = focal.poll.as_ref().expect("poll");
    assert_eq!(poll.options.len(), 2);
    assert_eq!(poll.total_votes(), 100);
    assert_eq!(focal.view_count, Some(12_345));

    let first_thumb_url = focal.media[0].thumb_url.clone();

    // Threaded Tree projection: Ancestor(100) -> Focal(200) -> Reply(300) -> ShowMoreReplies -> Reply(301)
    let threaded = thread.project_stream_items(ConversationDisplayMode::ThreadedTree);
    assert_eq!(threaded.len(), 5);
    assert!(matches!(&threaded[1], XStreamItem::Post { post, is_focal: true, .. } if post.status_id == 200));
    assert!(matches!(&threaded[3], XStreamItem::ShowMoreReplies { cursor_item } if cursor_item.cursor == "cursor_more_replies_1"));

    // Expand inline "Show more replies" cursor
    fetch_expand_reply_cursor(&client, &mut thread, "cursor_more_replies_1", false, true)
        .await
        .expect("expand reply cursor");
    assert!(thread.reply_cursors.is_empty());
    assert!(thread.replies.iter().any(|(p, depth)| p.status_id == 302 && *depth == 2));

    // Flat Chronological projection orders 100 (05:00), 200 (05:02), 301 (05:03), 302 (05:05), 300 (05:10)!
    let flat = thread.project_stream_items(ConversationDisplayMode::FlatChronological);
    let flat_ids: Vec<u64> = flat
        .iter()
        .filter_map(|it| match it {
            XStreamItem::Post { post, .. } => Some(post.status_id),
            _ => None,
        })
        .collect();
    assert_eq!(flat_ids, vec![100, 200, 301, 302, 300]);

    // Verify zero cookies sent if media fetched from CDN
    let thumb_bytes = client
        .download_media_bytes(&first_thumb_url)
        .await
        .expect("download thumb");
    assert_eq!(thumb_bytes, vec![0x89, b'P', b'N', b'G']);
    let logged = cdn_headers_log.lock().expect("lock");
    assert!(!logged.is_empty());
    for req_hdrs in logged.iter() {
        assert!(
            !req_hdrs.iter().any(|(k, _)| k == "cookie" || k == "authorization"),
            "twimg CDN requests must never carry session cookies or Authorization"
        );
    }
}

#[tokio::test]
async fn guest_and_private_tab_reconstruct_syndication_ancestors_plus_ssr_replies_and_degrade_cleanly_on_challenge() {
    // Verify syndication token math matches independent base-36 PI calculation for id 1860000000000000000:
    // (1860000000000000000 / 1e15) * PI = 1860.0 * PI = 5843.362335677015
    // 5843 in base 36: 5843 = 4 * 1296 + 659; 659 = 18 * 36 + 11 -> "4ib"
    let tok = compute_syndication_token(1_860_000_000_000_000_000);
    assert!(
        tok.starts_with("4ib"),
        "expected base-36 prefix '4ib' for 5843, got {tok}"
    );
    assert!(!tok.contains('0') && !tok.contains('.'));

    let challenge_ssr = Arc::new(Mutex::new(false));
    let challenge_flag = Arc::clone(&challenge_ssr);
    let ssr_cookie_seen = Arc::new(Mutex::new(false));
    let ssr_cookie_flag = Arc::clone(&ssr_cookie_seen);

    let guest_base = spawn_mock_server(move |_m, path, headers| {
        if headers.iter().any(|(k, _)| k == "cookie") {
            *ssr_cookie_flag.lock().expect("lock") = true;
        }
        let p = path.split('?').next().unwrap_or(path);
        match p {
            "/tweet-result" => {
                if path.contains("id=500") {
                    // Returns focal 500 + parent 499 (which itself replies to 498!)
                    let j = serde_json::json!({
                        "id_str": "500",
                        "text": "Focal guest post",
                        "created_at": "2026-11-28T06:00:00.000Z",
                        "in_reply_to_status_id_str": "499",
                        "in_reply_to_screen_name": "parent_user",
                        "favorite_count": 42,
                        "conversation_count": 9,
                        "user": {"id_str": "u500", "name": "Focal Guest", "screen_name": "focal_guest"},
                        "parent": {
                            "id_str": "499",
                            "text": "Middle ancestor 499",
                            "created_at": "2026-11-28T05:50:00.000Z",
                            "in_reply_to_status_id_str": "498",
                            "in_reply_to_screen_name": "root_user",
                            "user": {"id_str": "u499", "name": "Parent User", "screen_name": "parent_user"}
                        }
                    });
                    (200, vec![("Content-Type".into(), "application/json".into())], j.to_string().into_bytes())
                } else if path.contains("id=498") {
                    let j = serde_json::json!({
                        "id_str": "498",
                        "text": "Root ancestor 498",
                        "created_at": "2026-11-28T05:40:00.000Z",
                        "user": {"id_str": "u498", "name": "Root User", "screen_name": "root_user"}
                    });
                    (200, vec![("Content-Type".into(), "application/json".into())], j.to_string().into_bytes())
                } else {
                    (404, vec![], b"{}".to_vec())
                }
            }
            "/i/status/500" => {
                if *challenge_flag.lock().expect("lock") {
                    return (
                        503,
                        vec![("Content-Type".into(), "text/html".into())],
                        br#"<html><head><title>Just a moment...</title></head><body><script src="/cdn-cgi/challenge-platform/h/b/orchestrate/chl_page/v1"></script></body></html>"#.to_vec(),
                    );
                }
                let ld_json = serde_json::json!({
                    "@context": "https://schema.org",
                    "@type": "SocialMediaPosting",
                    "identifier": "500",
                    "articleBody": "Focal guest post",
                    "datePublished": "2026-11-28T06:00:00.000Z",
                    "author": {"@type": "Person", "name": "Focal Guest", "additionalName": "focal_guest"},
                    "comment": [
                        {
                            "@type": "SocialMediaPosting",
                            "identifier": "501",
                            "articleBody": "Top SSR reply #1",
                            "datePublished": "2026-11-28T06:01:00.000Z",
                            "author": {"@type": "Person", "name": "Reply One", "additionalName": "reply_one"}
                        },
                        {
                            "@type": "SocialMediaPosting",
                            "identifier": "502",
                            "articleBody": "Top SSR reply #2",
                            "datePublished": "2026-11-28T06:02:00.000Z",
                            "author": {"@type": "Person", "name": "Reply Two", "additionalName": "reply_two"}
                        },
                        {
                            "@type": "SocialMediaPosting",
                            "identifier": "503",
                            "articleBody": "Top SSR reply #3",
                            "datePublished": "2026-11-28T06:03:00.000Z",
                            "author": {"@type": "Person", "name": "Reply Three", "additionalName": "reply_three"}
                        }
                    ]
                });
                let html = format!(
                    r#"<!doctype html><html><head><script type="application/ld+json">{ld_json}</script></head><body></body></html>"#
                );
                (200, vec![("Content-Type".into(), "text/html".into())], html.into_bytes())
            }
            _ => (404, vec![], b"not found".to_vec()),
        }
    })
    .await;

    // Seed authenticated cookies in normal store, then run with `is_private = true` to verify PrivateTab withholds cookies!
    let cookies = XCookieStore::in_memory();
    cookies.import_from_raw_str("Cookie: auth_token=secret_session_tok; ct0=secret_ct0", false);

    let client = XClient::new(
        XEndpoints::with_loopback_base(&guest_base),
        cookies,
        GraphQlOpsRegistry::default(),
        EndpointRateLimiter::default(),
    );

    // 1. PrivateTab (`is_private = true`) withholds AccountCookies, walks 498 -> 499 -> 500 via Syndication, merges 3 SSR replies, and surfaces GuestPartialReplies
    let priv_out = fetch_conversation_thread(&client, 500, true, true)
        .await
        .expect("private tab guest reconstruction");
    assert!(!*ssr_cookie_seen.lock().expect("lock"), "PrivateTab must withhold cookies on Syndication/SSR");
    let ancestor_ids: Vec<u64> = priv_out.thread.ancestors.iter().map(|p| p.status_id).collect();
    assert_eq!(ancestor_ids, vec![498, 499]);
    assert_eq!(priv_out.thread.focal_post.as_ref().unwrap().status_id, 500);
    let reply_ids: Vec<u64> = priv_out.thread.replies.iter().map(|(p, _)| p.status_id).collect();
    assert_eq!(reply_ids, vec![501, 502, 503]);
    assert_eq!(
        priv_out.auth_recovery.as_ref().map(|r| r.kind),
        Some(AuthRecoveryKind::GuestPartialReplies)
    );

    // 2. When `/i/status/500` serves a Cloudflare 503 challenge, XPlugin never retries/solves it, degrades cleanly to Syndication ancestors + focal post, and shows AuthRecoveryBanner!
    *challenge_ssr.lock().expect("lock") = true;
    let challenged_out = fetch_conversation_thread(&client, 500, true, true)
        .await
        .expect("challenged SSR must degrade cleanly to Syndication");
    assert_eq!(challenged_out.thread.ancestors.len(), 2);
    assert_eq!(challenged_out.thread.focal_post.as_ref().unwrap().status_id, 500);
    assert!(challenged_out.thread.replies.is_empty());
    assert!(challenged_out.auth_recovery.is_some());
}

#[tokio::test]
async fn logged_out_and_private_nsfw_or_protected_posts_surface_missing_session_banner_instead_of_not_found() {
    use bough_plugin_x::client::XClientError;

    let guest_base = spawn_mock_server(move |_m, path, _headers| {
        let p = path.split('?').next().unwrap_or(path);
        match p {
            "/tweet-result" => {
                if path.contains("id=901") {
                    // Age-restricted tombstone on Syndication without id_str
                    let j = serde_json::json!({
                        "__typename": "TweetTombstone",
                        "tombstone": {
                            "text": {
                                "text": "Age-restricted adult content. This content might not be appropriate for people under 18 years old. To view this media, you'll need to log in to X."
                            }
                        }
                    });
                    (200, vec![("Content-Type".into(), "application/json".into())], j.to_string().into_bytes())
                } else if path.contains("id=902") {
                    (403, vec![], b"{}".to_vec())
                } else {
                    (404, vec![], b"{}".to_vec())
                }
            }
            "/i/status/901" => {
                // SSR embeds TweetUnavailable with reason NsfwLoggedOut and NO rest_id!
                let embedded = serde_json::json!({
                    "data": {
                        "threaded_conversation_with_injections_v2": {
                            "instructions": [{
                                "type": "TimelineAddEntries",
                                "entries": [{
                                    "entryId": "tweet-901",
                                    "content": {
                                        "entryType": "TimelineTimelineItem",
                                        "itemContent": {
                                            "itemType": "TimelineTweet",
                                            "tweet_results": {
                                                "result": {
                                                    "__typename": "TweetUnavailable",
                                                    "reason": "NsfwLoggedOut"
                                                }
                                            }
                                        }
                                    }
                                }]
                            }]
                        }
                    }
                });
                let html = format!(r#"<!doctype html><html><body><script>{embedded}</script></body></html>"#);
                (200, vec![("Content-Type".into(), "text/html".into())], html.into_bytes())
            }
            "/i/status/902" => {
                // Protected post unavailable to guest
                let embedded = serde_json::json!({
                    "data": {
                        "threaded_conversation_with_injections_v2": {
                            "instructions": [{
                                "type": "TimelineAddEntries",
                                "entries": [{
                                    "entryId": "tweet-902",
                                    "content": {
                                        "entryType": "TimelineTimelineItem",
                                        "itemContent": {
                                            "itemType": "TimelineTweet",
                                            "tweet_results": {
                                                "result": {
                                                    "__typename": "TweetUnavailable",
                                                    "reason": "Protected"
                                                }
                                            }
                                        }
                                    }
                                }]
                            }]
                        }
                    }
                });
                let html = format!(r#"<!doctype html><html><body><script>{embedded}</script></body></html>"#);
                (200, vec![("Content-Type".into(), "text/html".into())], html.into_bytes())
            }
            "/i/status/999" => (404, vec![], b"not found".to_vec()),
            _ => (404, vec![], b"not found".to_vec()),
        }
    })
    .await;

    let cookies = XCookieStore::in_memory();
    cookies.import_from_raw_str("Cookie: auth_token=normal_tok; ct0=normal_ct0", false);
    let client = XClient::new(
        XEndpoints::with_loopback_base(&guest_base),
        cookies,
        GraphQlOpsRegistry::default(),
        EndpointRateLimiter::default(),
    );

    // 1. Logged-out / PrivateTab NSFW post 901 -> MissingSession (NOT NotFound!)
    let nsfw_err = fetch_conversation_thread(&client, 901, true, true)
        .await
        .expect_err("logged-out NSFW post must return MissingSession");
    assert!(
        matches!(nsfw_err, XClientError::MissingSession),
        "expected MissingSession for NsfwLoggedOut post, got {nsfw_err:?}"
    );
    assert_eq!(
        nsfw_err.to_auth_recovery("https://x.com/i/status/901").map(|r| r.kind),
        Some(AuthRecoveryKind::MissingSession)
    );

    // 2. Logged-out / PrivateTab Protected post 902 -> MissingSession (NOT NotFound!)
    let prot_err = fetch_conversation_thread(&client, 902, true, true)
        .await
        .expect_err("logged-out Protected post must return MissingSession");
    assert!(
        matches!(prot_err, XClientError::MissingSession),
        "expected MissingSession for Protected post, got {prot_err:?}"
    );

    // 3. Genuine deleted / non-existent post 999 -> NotFound
    let genuine_404 = fetch_conversation_thread(&client, 999, true, true)
        .await
        .expect_err("genuine missing post must return NotFound");
    assert!(
        matches!(genuine_404, XClientError::NotFound),
        "expected NotFound for genuine 404 post, got {genuine_404:?}"
    );
}
