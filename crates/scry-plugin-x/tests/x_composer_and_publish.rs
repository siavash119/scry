#![recursion_limit = "512"]
use std::path::PathBuf;

use scry_plugin_x::model::draft::{
    DraftValidationError, XDraft, XDraftAttachment, XDraftTarget, compute_weighted_post_length,
    validate_draft_attachments, validate_draft_for_submission,
};
use scry_plugin_x::XMediaKind;

#[test]
fn x_draft_target_chips_weighted_counter_and_local_media_validation_rules() {
    // 1. Target chip labels
    assert_eq!(XDraftTarget::NewPost.chip_label(), "New Post");
    let reply_target = XDraftTarget::Reply {
        status_id: 200,
        author_handle: "focal_rust".to_string(),
    };
    assert!(reply_target.chip_label().contains("Replying to @focal_rust"));
    let quote_target = XDraftTarget::QuotePost {
        status_id: 200,
        author_handle: "focal_rust".to_string(),
    };
    assert!(quote_target.chip_label().contains("Quoting @focal_rust"));

    // 2. Twitter-text weighted character counter against independent known-good vectors
    assert_eq!(
        compute_weighted_post_length("Hello, Rust world!").weighted_len,
        18
    );
    assert_eq!(
        compute_weighted_post_length(
            "Check https://rust-lang.org/learn/get-started-with-rust-in-2026/very/long/path?foo=bar&baz=qux now"
        )
        .weighted_len,
        33 // "Check " (6) + URL (23) + " now" (4)
    );
    assert_eq!(
        compute_weighted_post_length("Go http://x.co").weighted_len,
        26 // "Go " (3) + short URL wrapped to t.co (23)
    );
    assert_eq!(
        compute_weighted_post_length("Links: https://example.com/a, and (https://example.org/b)!")
            .weighted_len,
        62 // "Links: " (7) + 23 + ", and (" (7) + 23 + ")!" (2)
    );
    assert_eq!(
        compute_weighted_post_length("Rust 日本語 🚀").weighted_len,
        14 // "Rust " (5) + 3 CJK (6) + " " (1) + rocket emoji (2)
    );
    assert_eq!(
        compute_weighted_post_length("Hi 👨‍👩‍👧‍👦").weighted_len,
        5 // "Hi " (3) + ZWJ family emoji cluster (2)
    );

    // 3. 280 standard limit vs opt-in Long-Form (>280, Premium)
    let mut draft = XDraft {
        target: XDraftTarget::NewPost,
        text: "a".repeat(281),
        long_form: false,
        attachments: Vec::new(),
    };
    assert_eq!(
        validate_draft_for_submission(&draft),
        Err(DraftValidationError::TextTooLong {
            weighted_len: 281,
            limit: 280,
        })
    );
    draft.long_form = true;
    assert_eq!(validate_draft_for_submission(&draft), Ok(()));

    // 4. Local attachment rules: <=4 images (<=5 MiB) OR 1 GIF (<=15 MiB) OR 1 video (<=512 MiB)
    let img = |name: &str, bytes: u64| XDraftAttachment {
        path: PathBuf::from(name),
        mime_type: "image/png".to_string(),
        kind: XMediaKind::Image,
        size_bytes: bytes,
        alt_text: String::new(),
        ephemeral_bytes: None,
    };
    let four_imgs = vec![
        img("1.png", 1024),
        img("2.jpg", 2048),
        img("3.webp", 4096),
        img("4.png", 5 * 1024 * 1024),
    ];
    assert_eq!(validate_draft_attachments(&four_imgs), Ok(()));

    let mut five_imgs = four_imgs.clone();
    five_imgs.push(img("5.png", 512));
    assert_eq!(
        validate_draft_attachments(&five_imgs),
        Err(DraftValidationError::TooManyImages { count: 5 })
    );

    let oversized_img = vec![img("huge.png", 5 * 1024 * 1024 + 1)];
    assert!(matches!(
        validate_draft_attachments(&oversized_img),
        Err(DraftValidationError::AttachmentTooLarge { .. })
    ));

    let gif_att = XDraftAttachment {
        path: PathBuf::from("anim.gif"),
        mime_type: "image/gif".to_string(),
        kind: XMediaKind::Gif,
        size_bytes: 15 * 1024 * 1024,
        alt_text: "Looping cat".to_string(),
        ephemeral_bytes: None,
    };
    assert_eq!(validate_draft_attachments(std::slice::from_ref(&gif_att)), Ok(()));
    assert_eq!(
        validate_draft_attachments(&[gif_att.clone(), gif_att.clone()]),
        Err(DraftValidationError::MultipleExclusiveMedia)
    );
    assert_eq!(
        validate_draft_attachments(&[img("1.png", 1024), gif_att]),
        Err(DraftValidationError::MixedMediaCategories)
    );

    let video_att = XDraftAttachment {
        path: PathBuf::from("clip.mp4"),
        mime_type: "video/mp4".to_string(),
        kind: XMediaKind::Video,
        size_bytes: 50 * 1024 * 1024,
        alt_text: String::new(),
        ephemeral_bytes: None,
    };
    assert_eq!(validate_draft_attachments(std::slice::from_ref(&video_att)), Ok(()));
    assert_eq!(
        validate_draft_attachments(&[video_att.clone(), img("1.png", 1024)]),
        Err(DraftValidationError::MixedMediaCategories)
    );

    // 5. Video upload classification is strictly restricted to .mp4 (not .mov) per spec!
    assert_eq!(
        scry_plugin_x::model::draft::classify_media_path(std::path::Path::new("clip.mp4")),
        Ok((XMediaKind::Video, "video/mp4"))
    );
    assert_eq!(
        scry_plugin_x::model::draft::classify_media_path(std::path::Path::new("clip.mov")),
        Err(DraftValidationError::UnsupportedMediaFormat {
            extension: "mov".to_string(),
        })
    );
}

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use scry_core::TestSandbox;
use scry_plugin_x::client::graphql_ops::GraphQlOpsRegistry;
use scry_plugin_x::client::publish::{
    CHUNK_UPLOAD_SEGMENT_BYTES, bookmark_post, delete_post, like_post, publish_draft, repost_post,
    unbookmark_post, unlike_post, unrepost_post,
};
use scry_plugin_x::client::{XClient, XEndpoints};
use scry_plugin_x::XCookieStore;
use scry_runtime::EndpointRateLimiter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
struct RecordedHttpRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

async fn spawn_full_body_mock_server<F>(handler: F) -> String
where
    F: Fn(&RecordedHttpRequest) -> (u16, Vec<(String, String)>, Vec<u8>) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let handler = Arc::new(handler);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(16_384);
                let mut tmp = [0u8; 16_384];
                let mut header_end: Option<usize> = None;
                let mut content_len = 0usize;

                loop {
                    let Ok(n) = stream.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        let hend = pos + 4;
                        header_end = Some(hend);
                        let head_str = String::from_utf8_lossy(&buf[..pos]);
                        for line in head_str.split("\r\n").skip(1) {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(hend) = header_end
                        && buf.len() >= hend + content_len
                    {
                        break;
                    }
                }

                let hend = header_end.unwrap_or(buf.len());
                let head_str = String::from_utf8_lossy(&buf[..hend.saturating_sub(4)]);
                let mut lines = head_str.split("\r\n");
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("GET").to_string();
                let path = parts.next().unwrap_or("/").to_string();
                let mut headers = Vec::new();
                for line in lines {
                    if let Some((k, v)) = line.split_once(':') {
                        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                    }
                }
                let body_end = (hend + content_len).min(buf.len());
                let body = if hend <= body_end {
                    buf[hend..body_end].to_vec()
                } else {
                    Vec::new()
                };

                let rec = RecordedHttpRequest {
                    method,
                    path,
                    headers,
                    body,
                };
                let (status, extra_headers, resp_body) = h(&rec);
                let reason = match status {
                    200 => "OK",
                    204 => "No Content",
                    400 => "Bad Request",
                    401 => "Unauthorized",
                    403 => "Forbidden",
                    503 => "Service Unavailable",
                    _ => "OK",
                };
                let mut resp_head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    resp_body.len()
                );
                for (hk, hv) in extra_headers {
                    resp_head.push_str(&format!("{hk}: {hv}\r\n"));
                }
                resp_head.push_str("\r\n");
                let _ = stream.write_all(resp_head.as_bytes()).await;
                let _ = stream.write_all(&resp_body).await;
            });
        }
    });
    format!("http://{addr}")
}

fn mock_signing_html() -> String {
    let mut key_bytes = [0x22u8; 48];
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

fn extract_multipart_octet_stream(body: &[u8]) -> Vec<u8> {
    let marker = b"\r\n\r\n";
    let Some(start_idx) = body.windows(marker.len()).position(|w| w == marker) else {
        return Vec::new();
    };
    let payload_start = start_idx + marker.len();
    let tail = &body[payload_start..];
    // Find trailing "\r\n--" boundary
    let Some(end_rel) = tail.windows(4).rposition(|w| w == b"\r\n--") else {
        return tail.to_vec();
    };
    tail[..end_rel].to_vec()
}

#[tokio::test]
async fn chunked_upload_alt_text_create_tweet_note_tweet_and_post_mutations_round_trip() {
    let sandbox = TestSandbox::new("x_chunked_upload_and_mutations");

    // Create a 4.25 MiB GIF file so APPEND splits into 2 chunks (4 MiB + 0.25 MiB)
    let gif_len = CHUNK_UPLOAD_SEGMENT_BYTES + 262_144;
    let gif_bytes: Vec<u8> = (0..gif_len).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
    let gif_path = sandbox.join("demo_loop.gif");
    std::fs::write(&gif_path, &gif_bytes).expect("write gif");

    let upload_log: Arc<Mutex<Vec<RecordedHttpRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let status_polls = Arc::new(Mutex::new(0usize));
    let upload_log_c = Arc::clone(&upload_log);
    let status_polls_c = Arc::clone(&status_polls);

    let upload_base = spawn_full_body_mock_server(move |req| {
        upload_log_c.lock().expect("lock").push(req.clone());
        if req.path.contains("command=INIT") {
            let j = serde_json::json!({
                "media_id": 9876543210_u64,
                "media_id_string": "9876543210",
                "expires_after_secs": 86400
            });
            (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                j.to_string().into_bytes(),
            )
        } else if req.path.contains("command=APPEND") {
            (204, Vec::new(), Vec::new())
        } else if req.path.contains("command=FINALIZE") {
            let j = serde_json::json!({
                "media_id_string": "9876543210",
                "processing_info": {
                    "state": "pending",
                    "check_after_secs": 0
                }
            });
            (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                j.to_string().into_bytes(),
            )
        } else if req.path.contains("command=STATUS") {
            let mut count = status_polls_c.lock().expect("lock");
            *count += 1;
            let state = if *count == 1 { "in_progress" } else { "succeeded" };
            let j = serde_json::json!({
                "media_id_string": "9876543210",
                "processing_info": {
                    "state": state,
                    "check_after_secs": 0
                }
            });
            (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                j.to_string().into_bytes(),
            )
        } else {
            (404, Vec::new(), b"unknown upload command".to_vec())
        }
    })
    .await;

    let api_log: Arc<Mutex<Vec<RecordedHttpRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let api_log_c = Arc::clone(&api_log);

    let web_base = spawn_full_body_mock_server(move |req| {
        api_log_c.lock().expect("lock").push(req.clone());
        let path_only = req.path.split('?').next().unwrap_or(&req.path);
        match path_only {
            "/" | "/i/embed" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                mock_signing_html().into_bytes(),
            ),
            "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            "/i/api/1.1/media/metadata/create.json" => (200, Vec::new(), b"{}".to_vec()),
            _ if path_only.ends_with("/CreateTweet") => {
                let created = serde_json::json!({
                    "data": {
                        "create_tweet": {
                            "tweet_results": {
                                "result": {
                                    "__typename": "Tweet",
                                    "rest_id": "555001",
                                    "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "Me", "screen_name": "me_dev", "description": ""}}}},
                                    "legacy": {
                                        "id_str": "555001",
                                        "full_text": "Replying with chunked GIF!",
                                        "created_at": "Sat Nov 28 06:00:00 +0000 2026",
                                        "in_reply_to_status_id_str": "200",
                                        "in_reply_to_screen_name": "focal_rust"
                                    }
                                }
                            }
                        }
                    }
                });
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    created.to_string().into_bytes(),
                )
            }
            _ if path_only.ends_with("/CreateNoteTweet") => {
                let created = serde_json::json!({
                    "data": {
                        "notetweet_create": {
                            "tweet_results": {
                                "result": {
                                    "__typename": "Tweet",
                                    "rest_id": "555002",
                                    "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "Me", "screen_name": "me_dev", "description": ""}}}},
                                    "note_tweet": {"note_tweet_results": {"result": {"text": "Long form quote body"}}},
                                    "legacy": {
                                        "id_str": "555002",
                                        "full_text": "Long form...",
                                        "created_at": "Sat Nov 28 06:01:00 +0000 2026"
                                    }
                                }
                            }
                        }
                    }
                });
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    created.to_string().into_bytes(),
                )
            }
            _ if path_only.ends_with("/FavoriteTweet")
                || path_only.ends_with("/UnfavoriteTweet")
                || path_only.ends_with("/CreateBookmark")
                || path_only.ends_with("/DeleteBookmark")
                || path_only.ends_with("/CreateRetweet")
                || path_only.ends_with("/DeleteRetweet")
                || path_only.ends_with("/DeleteTweet") =>
            {
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    b"{\"data\":{\"ok\":true}}".to_vec(),
                )
            }
            _ => (404, Vec::new(), b"not found".to_vec()),
        }
    })
    .await;

    let mut endpoints = XEndpoints::with_loopback_base(&web_base);
    endpoints.upload_origin = upload_base.clone();

    let cookies = XCookieStore::in_memory();
    cookies.import_from_raw_str(
        "Cookie: auth_token=tok_write; ct0=csrf_write; twid=u%3D777; cf_clearance=stale_cf_bad",
        false,
    );
    let client = XClient::new(
        endpoints,
        cookies,
        GraphQlOpsRegistry::default(),
        EndpointRateLimiter::default(),
    );

    // 1. Reply draft with 4.25 MiB GIF + alt-text -> INIT, 2x APPEND, FINALIZE, 2x STATUS, metadata/create, CreateTweet
    let mut att = XDraftAttachment::from_file(&gif_path).expect("from_file");
    att.alt_text = "Animated demo".to_string();
    let reply_draft = XDraft {
        target: XDraftTarget::Reply {
            status_id: 200,
            author_handle: "focal_rust".to_string(),
        },
        text: "Replying with chunked GIF!".to_string(),
        long_form: false,
        attachments: vec![att],
    };

    let created_reply = publish_draft(&client, &reply_draft, false, true)
        .await
        .expect("publish reply");
    assert_eq!(created_reply.status_id, 555_001);

    // Verify upload sequence: INIT, APPEND(0), APPEND(1), FINALIZE, STATUS, STATUS
    let ureqs = upload_log.lock().expect("lock").clone();
    assert_eq!(ureqs.len(), 6);
    assert!(ureqs[0].path.contains("command=INIT"));
    assert!(ureqs[0].path.contains("media_category=tweet_gif"));
    assert!(ureqs[1].path.contains("command=APPEND") && ureqs[1].path.contains("segment_index=0"));
    assert!(ureqs[2].path.contains("command=APPEND") && ureqs[2].path.contains("segment_index=1"));
    assert!(ureqs[3].path.contains("command=FINALIZE"));
    assert!(ureqs[4].path.contains("command=STATUS"));
    assert!(ureqs[5].path.contains("command=STATUS"));

    // Verify cookie hygiene on upload_origin & multipart binary reassembly
    for ureq in &ureqs {
        let cookie_hdr = ureq
            .headers
            .iter()
            .find(|(k, _)| k == "cookie")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        assert!(cookie_hdr.contains("auth_token=tok_write"));
        assert!(!cookie_hdr.contains("cf_clearance"));
        let csrf_hdr = ureq
            .headers
            .iter()
            .find(|(k, _)| k == "x-csrf-token")
            .map(|(_, v)| v.as_str());
        assert_eq!(csrf_hdr, Some("csrf_write"));
    }
    let append_ct = ureqs[1]
        .headers
        .iter()
        .find(|(k, _)| k == "content-type")
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    assert!(
        append_ct.starts_with("multipart/form-data; boundary="),
        "APPEND must send multipart/form-data, got {append_ct}"
    );
    let mut reassembled = extract_multipart_octet_stream(&ureqs[1].body);
    reassembled.extend_from_slice(&extract_multipart_octet_stream(&ureqs[2].body));
    assert_eq!(reassembled.len(), gif_bytes.len());
    assert_eq!(reassembled, gif_bytes);

    // 2. Long-Form (>280) QuotePost routes to CreateNoteTweet with attachment_url
    let quote_draft = XDraft {
        target: XDraftTarget::QuotePost {
            status_id: 200,
            author_handle: "focal_rust".to_string(),
        },
        text: "L".repeat(340),
        long_form: true,
        attachments: Vec::new(),
    };
    let created_note = publish_draft(&client, &quote_draft, false, true)
        .await
        .expect("publish note tweet");
    assert_eq!(created_note.status_id, 555_002);

    // 3. Post Interaction mutations
    like_post(&client, 200, false, true).await.expect("like");
    unlike_post(&client, 200, false, true).await.expect("unlike");
    bookmark_post(&client, 200, false, true)
        .await
        .expect("bookmark");
    unbookmark_post(&client, 200, false, true)
        .await
        .expect("unbookmark");
    repost_post(&client, 200, false, true).await.expect("repost");
    unrepost_post(&client, 200, false, true)
        .await
        .expect("unrepost");
    delete_post(&client, 555_001, false, true)
        .await
        .expect("delete");

    let areqs = api_log.lock().expect("lock").clone();
    let meta_req = areqs
        .iter()
        .find(|r| r.path == "/i/api/1.1/media/metadata/create.json")
        .expect("alt-text metadata request");
    let meta_json: serde_json::Value = serde_json::from_slice(&meta_req.body).expect("meta json");
    assert_eq!(meta_json["media_id"], "9876543210");
    assert_eq!(meta_json["alt_text"]["text"], "Animated demo");

    let create_req = areqs
        .iter()
        .find(|r| r.path.ends_with("/CreateTweet"))
        .expect("CreateTweet request");
    let create_json: serde_json::Value =
        serde_json::from_slice(&create_req.body).expect("create json");
    assert_eq!(
        create_json["variables"]["reply"]["in_reply_to_tweet_id"],
        "200"
    );
    assert_eq!(
        create_json["variables"]["media"]["media_entities"][0]["media_id"],
        "9876543210"
    );

    let note_req = areqs
        .iter()
        .find(|r| r.path.ends_with("/CreateNoteTweet"))
        .expect("CreateNoteTweet request");
    let note_json: serde_json::Value = serde_json::from_slice(&note_req.body).expect("note json");
    assert_eq!(
        note_json["variables"]["attachment_url"],
        format!("{web_base}/i/status/200")
    );
}

#[test]
fn cli_scry_x_post_publishes_with_media_reply_quote_and_long_form_and_rejects_invalid_locally() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("rt");

    let sandbox = TestSandbox::new("x_cli_post_e2e");
    let png_path = sandbox.join("cli_shot.png");
    let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([10, 200, 90, 255]));
    let mut png_buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png_buf, image::ImageFormat::Png)
        .expect("png");
    std::fs::write(&png_path, png_buf.into_inner()).expect("write png");

    let recorded: Arc<Mutex<Vec<RecordedHttpRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_c = Arc::clone(&recorded);

    let server_base = rt.block_on(spawn_full_body_mock_server(move |req| {
        recorded_c.lock().expect("lock").push(req.clone());
        let p = req.path.split('?').next().unwrap_or(&req.path);
        match p {
            "/" | "/i/embed" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                mock_signing_html().into_bytes(),
            ),
            "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            "/i/media/upload.json" => {
                if req.path.contains("command=INIT") {
                    (
                        200,
                        vec![("Content-Type".into(), "application/json".into())],
                        br#"{"media_id_string":"7001"}"#.to_vec(),
                    )
                } else if req.path.contains("command=APPEND") {
                    (204, Vec::new(), Vec::new())
                } else {
                    (
                        200,
                        vec![("Content-Type".into(), "application/json".into())],
                        br#"{"media_id_string":"7001"}"#.to_vec(),
                    )
                }
            }
            "/i/api/1.1/media/metadata/create.json" => (200, Vec::new(), b"{}".to_vec()),
            _ if p.ends_with("/CreateTweet") || p.ends_with("/CreateNoteTweet") => {
                let key = if p.ends_with("/CreateNoteTweet") {
                    "notetweet_create"
                } else {
                    "create_tweet"
                };
                let resp = serde_json::json!({
                    "data": {
                        key: {
                            "tweet_results": {
                                "result": {
                                    "__typename": "Tweet",
                                    "rest_id": "888001",
                                    "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "CLI User", "screen_name": "cli_user", "description": ""}}}},
                                    "legacy": {"id_str": "888001", "full_text": "CLI hello!", "created_at": "Sat Nov 28 06:10:00 +0000 2026"}
                                }
                            }
                        }
                    }
                });
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    resp.to_string().into_bytes(),
                )
            }
            _ => (404, Vec::new(), b"not found".to_vec()),
        }
    }));

    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let x_ctx = profile.plugin_context("x");
    std::fs::create_dir_all(&x_ctx.plugin_data_dir).expect("mkdir");
    let cstore = XCookieStore::load_from_path(x_ctx.plugin_data_dir.join("cookies.json"));
    cstore.import_from_raw_str("Cookie: auth_token=cli_tok; ct0=cli_csrf; twid=u%3D777", false);
    cstore.save().expect("save cookies");

    let plugin =
        scry_plugin_x::XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&server_base));
    let mut router = scry_runtime::RuntimeRouter::new();
    router.register_plugin(plugin);

    // 1. Over-limit without --long-form fails locally with ZERO HTTP traffic
    let over_limit = "x".repeat(290);
    let bad_res = scry_runtime::router::resolve_and_dispatch_cli(
        &router,
        profile.clone(),
        &["x".into(), "post".into(), over_limit.clone()],
    );
    assert!(bad_res.is_err(), "over-280 without --long-form must fail");
    assert!(
        recorded.lock().expect("lock").is_empty(),
        "local validation failure must send zero HTTP requests"
    );

    // 2. Valid reply + media + alt-text succeeds via CreateTweet
    let ok_res = scry_runtime::router::resolve_and_dispatch_cli(
        &router,
        profile.clone(),
        &[
            "x".into(),
            "post".into(),
            "CLI hello from scry!".into(),
            "--reply-to".into(),
            "https://fxtwitter.com/focal_rust/status/200".into(),
            "--media".into(),
            png_path.to_string_lossy().to_string(),
            "--alt".into(),
            "CLI screenshot".into(),
        ],
    );
    assert!(ok_res.is_ok(), "scry x post reply failed: {ok_res:?}");

    // 3. Valid --long-form + --quote routes to CreateNoteTweet
    let ok_note = scry_runtime::router::resolve_and_dispatch_cli(
        &router,
        profile,
        &[
            "x".into(),
            "post".into(),
            over_limit,
            "--long-form".into(),
            "--quote".into(),
            "200".into(),
        ],
    );
    assert!(ok_note.is_ok(), "scry x post --long-form failed: {ok_note:?}");

    let reqs = recorded.lock().expect("lock").clone();
    assert!(
        reqs.iter()
            .any(|r| r.method == "POST" && r.path.ends_with("/CreateTweet"))
    );
    assert!(
        reqs.iter()
            .any(|r| r.method == "POST" && r.path.ends_with("/CreateNoteTweet"))
    );
}

#[tokio::test]
async fn error_226_326_32_401_and_cloudflare_immediately_halt_retries_and_trip_circuit_breaker() {
    use scry_core::AuthRecoveryKind;
    use scry_plugin_x::client::XClientError;

    for (case_name, status, ctype, payload, expected_kind) in [
        (
            "code_226_automated",
            200u16,
            "application/json",
            r#"{"errors":[{"code":226,"message":"This request looks like it might be automated."}]}"#,
            AuthRecoveryKind::AccountLocked,
        ),
        (
            "code_326_arkose_lock",
            200u16,
            "application/json",
            r#"{"errors":[{"code":326,"message":"Your account is temporarily locked."}]}"#,
            AuthRecoveryKind::AccountLocked,
        ),
        (
            "code_32_expired",
            200u16,
            "application/json",
            r#"{"errors":[{"code":32,"message":"Could not authenticate you."}]}"#,
            AuthRecoveryKind::MissingSession,
        ),
        (
            "http_401_unauthorized",
            401u16,
            "application/json",
            r#"{"errors":[{"code":32,"message":"Unauthorized"}]}"#,
            AuthRecoveryKind::MissingSession,
        ),
        (
            "cloudflare_503_challenge",
            503u16,
            "text/html",
            r#"<html><head><title>Just a moment...</title></head><body>/cdn-cgi/challenge-platform/</body></html>"#,
            AuthRecoveryKind::CloudflareChallenge,
        ),
    ] {
        let mutation_hits = Arc::new(Mutex::new(0usize));
        let hits_c = Arc::clone(&mutation_hits);
        let payload_owned = payload.to_string();
        let ctype_owned = ctype.to_string();

        let base = spawn_full_body_mock_server(move |req| {
            let p = req.path.split('?').next().unwrap_or(&req.path);
            match p {
                "/" | "/i/embed" => (
                    200,
                    vec![("Content-Type".into(), "text/html".into())],
                    mock_signing_html().into_bytes(),
                ),
                "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                    200,
                    vec![("Content-Type".into(), "application/javascript".into())],
                    br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                ),
                _ if p.ends_with("/CreateTweet") => {
                    *hits_c.lock().expect("lock") += 1;
                    (
                        status,
                        vec![("Content-Type".into(), ctype_owned.clone())],
                        payload_owned.clone().into_bytes(),
                    )
                }
                _ => (404, Vec::new(), b"not found".to_vec()),
            }
        })
        .await;

        let cookies = XCookieStore::in_memory();
        cookies.import_from_raw_str("Cookie: auth_token=tok1; ct0=csrf1", false);
        let client = XClient::new(
            XEndpoints::with_loopback_base(&base),
            cookies,
            GraphQlOpsRegistry::default(),
            EndpointRateLimiter::default(),
        );

        let draft = XDraft {
            target: XDraftTarget::NewPost,
            text: format!("Testing {case_name}"),
            long_form: false,
            attachments: Vec::new(),
        };

        let first_err = publish_draft(&client, &draft, false, true)
            .await
            .expect_err("must reject on challenge/auth error");
        assert_eq!(
            *mutation_hits.lock().expect("lock"),
            1,
            "case {case_name}: must NOT retry CreateTweet automatically"
        );
        let rec = first_err
            .to_auth_recovery("https://x.com/")
            .expect("must map to AuthRecoveryState");
        assert_eq!(rec.kind, expected_kind, "case {case_name}");
        assert_eq!(client.tripped_recovery_kind(), Some(expected_kind));

        // Second automated call must halt at the circuit breaker with ZERO new HTTP requests!
        let second_err = publish_draft(&client, &draft, false, true)
            .await
            .expect_err("breaker must stay tripped");
        assert_eq!(
            second_err,
            XClientError::CircuitBreakerHalted {
                kind: expected_kind
            }
        );
        assert_eq!(
            *mutation_hits.lock().expect("lock"),
            1,
            "case {case_name}: tripped circuit breaker must send zero additional requests"
        );
    }
}

#[tokio::test]
async fn x_core_persists_normal_draft_keeps_private_ram_only_preserves_draft_on_226_and_rolls_back_optimistic_interactions() {
    use scry_core::{AuthRecoveryKind, PluginTabStore, TabId};
    use scry_plugin_x::{
        XCore, XDraftTarget, XMessage, XRoute, X_COMPOSER_PANEL_KEY, X_PLUGIN_ID,
    };
    use scry_runtime::{
        MediaStore, OpenPanelInfo, PluginCore, PluginEvent, PluginPanelAction, PluginStateRef,
        PluginTopology, PluginUpdateContext, ShellWorkspace,
    };

    let sandbox = TestSandbox::new("x_core_draft_and_interactions");
    let img_path = sandbox.join("attached.png");
    let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 128, 255]));
    let mut png_bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png_bytes, image::ImageFormat::Png)
        .expect("png");
    std::fs::write(&img_path, png_bytes.into_inner()).expect("write");

    let fail_writes = Arc::new(Mutex::new(false));
    let fail_writes_c = Arc::clone(&fail_writes);
    let hit_ops: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let hit_ops_c = Arc::clone(&hit_ops);

    let base = spawn_full_body_mock_server(move |req| {
        let p = req.path.split('?').next().unwrap_or(&req.path).to_string();
        hit_ops_c.lock().expect("lock").push(p.clone());
        match p.as_str() {
            "/" | "/i/embed" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                mock_signing_html().into_bytes(),
            ),
            "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            _ if p.ends_with("/TweetDetail") => {
                let detail = serde_json::json!({
                    "data": {
                        "threaded_conversation_with_injections_v2": {
                            "instructions": [{
                                "type": "TimelineAddEntries",
                                "entries": [
                                    {
                                        "entryId": "tweet-200",
                                        "content": {
                                            "entryType": "TimelineTimelineItem",
                                            "itemContent": {
                                                "itemType": "TimelineTweet",
                                                "tweet_results": {
                                                    "result": {
                                                        "__typename": "Tweet",
                                                        "rest_id": "200",
                                                        "core": {"user_results": {"result": {"rest_id": "999", "legacy": {"name": "Alice", "screen_name": "alice_dev", "description": ""}}}},
                                                        "legacy": {
                                                            "id_str": "200",
                                                            "full_text": "Focal post by Alice",
                                                            "created_at": "Sat Nov 28 05:00:00 +0000 2026",
                                                            "favorite_count": 10,
                                                            "bookmark_count": 3,
                                                            "retweet_count": 2
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    },
                                    {
                                        "entryId": "conversationthread-201",
                                        "content": {
                                            "entryType": "TimelineTimelineModule",
                                            "items": [{
                                                "entryId": "conversationthread-201-tweet-201",
                                                "item": {
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "201",
                                                                "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "My Account", "screen_name": "my_acc", "description": ""}}}},
                                                                "legacy": {
                                                                    "id_str": "201",
                                                                    "full_text": "My own reply 201",
                                                                    "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                                    "in_reply_to_status_id_str": "200",
                                                                    "in_reply_to_screen_name": "alice_dev"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }]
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
                    detail.to_string().into_bytes(),
                )
            }
            "/i/media/upload.json" => {
                if *fail_writes_c.lock().expect("lock") {
                    let err = r#"{"errors":[{"code":226,"message":"This request looks like it might be automated."}]}"#;
                    return (
                        200,
                        vec![("Content-Type".into(), "application/json".into())],
                        err.as_bytes().to_vec(),
                    );
                }
                (
                    200,
                    vec![("Content-Type".into(), "application/json".into())],
                    br#"{"media_id_string":"8001"}"#.to_vec(),
                )
            }
            _ if p.ends_with("/FavoriteTweet") || p.ends_with("/CreateBookmark") => {
                if *fail_writes_c.lock().expect("lock") {
                    (500, Vec::new(), b"server failure".to_vec())
                } else {
                    (
                        200,
                        vec![("Content-Type".into(), "application/json".into())],
                        b"{\"data\":{\"ok\":true}}".to_vec(),
                    )
                }
            }
            _ if p.ends_with("/CreateRetweet") || p.ends_with("/DeleteTweet") => (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                b"{\"data\":{\"ok\":true}}".to_vec(),
            ),
            _ => (404, Vec::new(), b"not found".to_vec()),
        }
    })
    .await;

    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let pctx = profile.plugin_context(X_PLUGIN_ID);
    let draft_json_path = pctx.plugin_data_dir.join("draft.json");

    // 1. Normal window draft edits persist to `<plugin_data_dir>/draft.json` and reload across restart!
    let mut core = XCore::new().with_endpoints(XEndpoints::with_loopback_base(&base));
    let mut tabs = PluginTabStore::default();
    let mut media = MediaStore::new();
    let mut ws = ShellWorkspace::new();
    let open_panels: Vec<OpenPanelInfo> = Vec::new();
    let _ = core.init(&pctx, Default::default(), &mut tabs);
    core.cookie_store
        .import_from_raw_str("Cookie: auth_token=t1; ct0=c1; twid=u%3D777", false);
    core.cookie_store.save().expect("save");

    let route = XRoute::ConversationThread {
        status_id: 200,
        author_hint: Some("alice_dev".into()),
    };
    let pr = scry_runtime::PluginRoute::from_typed(X_PLUGIN_ID, core.route_meta(&route), &route)
        .expect("plugin route");
    let mut tree = scry_core::TabTree::new();
    let tab_id: TabId = 1;
    tree.nodes.insert(
        tab_id,
        scry_core::TabNode::new(
            tab_id,
            None,
            "Alice Thread".to_string(),
            scry_core::ShellTabKind::View(pr),
        ),
    );
    tree.root_tabs.push(tab_id);
    tree.active_tab_id = Some(tab_id);
    let _ = ws.open_window(
        scry_runtime::RuntimeWindowId::unique(),
        tree,
        scry_core::WindowGeometry::default(),
        true,
    );

    macro_rules! state_ref {
        () => {
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &open_panels),
                media: &mut media,
            }
        };
    }

    let out_open = core.update(
        PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private: false,
            ..Default::default()
        },
        state_ref!(),
        XMessage::OpenComposerReply {
            tab_id: Some(tab_id),
            status_id: 200,
            author_handle: "alice_dev".to_string(),
        },
    );
    assert!(out_open.panel_actions.contains(&PluginPanelAction::Open {
        panel_key: X_COMPOSER_PANEL_KEY.to_string(),
        pin_to_tab: None,
    }));

    let _ = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::ComposerTextChanged {
            is_private: false,
            text: "Draft persisted across restarts!".to_string(),
        },
    );
    let _ = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::DraftFilePicked {
            is_private: false,
            path: Some(img_path.clone()),
        },
    );
    let _ = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::SetDraftAttachmentAltText {
            is_private: false,
            index: 0,
            alt_text: "Persisted alt".to_string(),
        },
    );
    assert!(draft_json_path.is_file(), "normal draft must write draft.json");

    // Simulate restart into fresh XCore
    let mut reloaded_core = XCore::new().with_endpoints(XEndpoints::with_loopback_base(&base));
    let mut reloaded_tabs = PluginTabStore::default();
    let _ = reloaded_core.init(&pctx, Default::default(), &mut reloaded_tabs);
    let restored = &reloaded_core.composer_lane(false).draft;
    assert_eq!(restored.text, "Draft persisted across restarts!");
    assert_eq!(
        restored.target,
        XDraftTarget::Reply {
            status_id: 200,
            author_handle: "alice_dev".to_string(),
        }
    );
    assert_eq!(restored.attachments.len(), 1);
    assert_eq!(restored.attachments[0].alt_text, "Persisted alt");

    // 2. Private draft stays strictly in RAM (does NOT overwrite normal draft.json) & wipes on AllPrivateClosed!
    let before_disk_json = std::fs::read_to_string(&draft_json_path).expect("read draft.json");
    let _ = core.update(
        PluginUpdateContext {
            is_private: true,
            ..Default::default()
        },
        state_ref!(),
        XMessage::ComposerTextChanged {
            is_private: true,
            text: "Top secret private draft".to_string(),
        },
    );
    let after_disk_json = std::fs::read_to_string(&draft_json_path).expect("read draft.json");
    assert_eq!(
        before_disk_json, after_disk_json,
        "private draft edits must never touch draft.json"
    );
    assert_eq!(
        core.composer_lane(true).draft.text,
        "Top secret private draft"
    );
    let _ = core.on_event(
        PluginUpdateContext::default(),
        state_ref!(),
        PluginEvent::AllPrivateClosed,
    );
    assert!(
        core.composer_lane(true).draft.is_empty(),
        "AllPrivateClosed must wipe private RAM draft"
    );

    // 3. Challenge/226 on SubmitComposerDraft halts retries, preserves draft text & media, and surfaces AuthRecoveryBanner!
    *fail_writes.lock().expect("lock") = true;
    let submit_out = core.update(
        PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private: false,
            ..Default::default()
        },
        state_ref!(),
        XMessage::SubmitComposerDraft {
            is_private: false,
            active_tab: Some(tab_id),
        },
    );
    for m in submit_out.tasks.collect_all().await {
        let _ = core.update(PluginUpdateContext::default(), state_ref!(), m);
    }
    assert_eq!(
        core.composer_lane(false).draft.text,
        "Draft persisted across restarts!"
    );
    assert_eq!(core.composer_lane(false).draft.attachments.len(), 1);
    assert_eq!(
        core.composer_lane(false).auth_recovery.as_ref().map(|r| r.kind),
        Some(AuthRecoveryKind::AccountLocked)
    );

    // Reset breaker, load ConversationThread, and test optimistic Like/Bookmark rollback + inline Repost/Delete confirmations!
    core.client.reset_circuit_breaker();
    let load_out = core.on_event(
        PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private: false,
            ..Default::default()
        },
        state_ref!(),
        PluginEvent::TabActivated {
            tab_id,
            route,
            is_private: false,
        },
    );
    let mut pending = load_out.tasks;
    while !pending.is_empty() {
        let mut next = Vec::new();
        for m in pending.collect_all().await {
            let out = core.update(PluginUpdateContext::default(), state_ref!(), m);
            if !out.tasks.is_empty() {
                next.push(out.tasks);
            }
        }
        pending = scry_plugin_sdk::PluginTask::batch(next);
    }

    // Optimistic Like + Bookmark when server fails -> immediate toggle then rollback!
    let like_out = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::ToggleLikePost {
            tab_id,
            status_id: 200,
        },
    );
    {
        let p200 = tabs
            .get(tab_id)
            .unwrap()
            .thread()
            .unwrap()
            .find_post(200)
            .unwrap();
        assert!(p200.liked, "Like must apply optimistically before network settles");
        assert_eq!(p200.like_count, 11);
    }
    for m in like_out.tasks.collect_all().await {
        let _ = core.update(PluginUpdateContext::default(), state_ref!(), m);
    }
    {
        let p200 = tabs
            .get(tab_id)
            .unwrap()
            .thread()
            .unwrap()
            .find_post(200)
            .unwrap();
        assert!(!p200.liked, "Failed FavoriteTweet must roll back liked state");
        assert_eq!(p200.like_count, 10, "Failed FavoriteTweet must roll back like_count");
    }

    let bm_out = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::ToggleBookmarkPost {
            tab_id,
            status_id: 200,
        },
    );
    assert!(
        tabs.get(tab_id)
            .unwrap()
            .thread()
            .unwrap()
            .find_post(200)
            .unwrap()
            .bookmarked
    );
    for m in bm_out.tasks.collect_all().await {
        let _ = core.update(PluginUpdateContext::default(), state_ref!(), m);
    }
    assert!(
        !tabs
            .get(tab_id)
            .unwrap()
            .thread()
            .unwrap()
            .find_post(200)
            .unwrap()
            .bookmarked,
        "Failed CreateBookmark must roll back bookmarked state"
    );

    // Inline confirmation gate for Repost and own-post Delete!
    *fail_writes.lock().expect("lock") = false;
    hit_ops.lock().expect("lock").clear();

    let _ = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::PromptRepostChoice {
            tab_id,
            status_id: 200,
        },
    );
    assert_eq!(tabs.get(tab_id).unwrap().pending_repost_confirm, Some(200));
    assert!(
        !hit_ops
            .lock()
            .expect("lock")
            .iter()
            .any(|p| p.ends_with("/CreateRetweet")),
        "PromptRepostChoice must NOT fire CreateRetweet before confirmation"
    );

    let rt_out = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::ConfirmRepost {
            tab_id,
            status_id: 200,
        },
    );
    for m in rt_out.tasks.collect_all().await {
        let _ = core.update(PluginUpdateContext::default(), state_ref!(), m);
    }
    assert!(
        hit_ops
            .lock()
            .expect("lock")
            .iter()
            .any(|p| p.ends_with("/CreateRetweet"))
    );

    // Attempting to prompt Delete on Alice's post 200 (`rest_id = "999"` != `twid = "777"`) is rejected!
    let _ = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::PromptDeletePost {
            tab_id,
            status_id: 200,
        },
    );
    assert_eq!(tabs.get(tab_id).unwrap().pending_delete_confirm, None);

    // Prompting Delete on our own post 201 (`rest_id = "777"` == `twid = "777"`) stages inline confirmation first!
    let _ = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::PromptDeletePost {
            tab_id,
            status_id: 201,
        },
    );
    assert_eq!(tabs.get(tab_id).unwrap().pending_delete_confirm, Some(201));
    assert!(
        !hit_ops
            .lock()
            .expect("lock")
            .iter()
            .any(|p| p.ends_with("/DeleteTweet"))
    );

    let del_out = core.update(
        PluginUpdateContext::default(),
        state_ref!(),
        XMessage::ConfirmDeletePost {
            tab_id,
            status_id: 201,
        },
    );
    for m in del_out.tasks.collect_all().await {
        let _ = core.update(PluginUpdateContext::default(), state_ref!(), m);
    }
    assert!(
        hit_ops
            .lock()
            .expect("lock")
            .iter()
            .any(|p| p.ends_with("/DeleteTweet"))
    );
    assert!(
        !tabs
            .get(tab_id)
            .unwrap()
            .thread()
            .unwrap()
            .contains_status(201),
        "Confirmed DeleteTweet must remove own post 201 from local thread"
    );
}

#[tokio::test]
async fn publish_draft_never_fabricates_status_id_1_when_rest_id_missing_and_preserves_draft_in_core() {
    use scry_core::{PluginTabStore, TabId};
    use scry_plugin_x::client::publish::publish_draft;
    use scry_plugin_x::{X_PLUGIN_ID, XCore, XMessage};
    use scry_runtime::{
        MediaStore, OpenPanelInfo, PluginCore, PluginStateRef, PluginTopology, PluginUpdateContext,
        ShellWorkspace,
    };

    let sandbox = TestSandbox::new("x_publish_no_fake_status_id_1");
    let base = spawn_full_body_mock_server(move |req| {
        let p = req.path.split('?').next().unwrap_or(&req.path);
        match p {
            "/" | "/i/embed" => (
                200,
                vec![("Content-Type".into(), "text/html".into())],
                mock_signing_html().into_bytes(),
            ),
            "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                200,
                vec![("Content-Type".into(), "application/javascript".into())],
                br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
            ),
            _ if p.ends_with("/CreateTweet") => (
                200,
                vec![("Content-Type".into(), "application/json".into())],
                br#"{"data":{"create_tweet":{"tweet_results":{}}}}"#.to_vec(),
            ),
            _ => (404, Vec::new(), b"not found".to_vec()),
        }
    })
    .await;

    let cookies = XCookieStore::in_memory();
    cookies.import_from_raw_str("Cookie: auth_token=tok_no_fake; ct0=csrf_no_fake", false);
    let client = XClient::new(
        XEndpoints::with_loopback_base(&base),
        cookies,
        GraphQlOpsRegistry::default(),
        EndpointRateLimiter::default(),
    );

    let draft = XDraft {
        target: XDraftTarget::NewPost,
        text: "Important unsubmitted thought that must never be wiped!".to_string(),
        long_form: false,
        attachments: Vec::new(),
    };
    let res = publish_draft(&client, &draft, false, true).await;
    assert!(
        res.is_err(),
        "publish_draft must return Err (never fabricate status_id = 1) when rest_id is missing, got {res:?}"
    );

    // Also verify XCore::SubmitComposerDraft preserves the user's draft text intact on missing rest_id!
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let pctx = profile.plugin_context(X_PLUGIN_ID);
    let mut core = XCore::new().with_endpoints(XEndpoints::with_loopback_base(&base));
    let mut tabs = PluginTabStore::default();
    let mut media = MediaStore::new();
    let ws = ShellWorkspace::new();
    let open_panels: Vec<OpenPanelInfo> = Vec::new();
    let _ = core.init(&pctx, Default::default(), &mut tabs);
    core.cookie_store
        .import_from_raw_str("Cookie: auth_token=tok_no_fake; ct0=csrf_no_fake", false);

    let _ = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, X_PLUGIN_ID, None, &open_panels),
            media: &mut media,
        },
        XMessage::ComposerTextChanged {
            is_private: false,
            text: "Preserved draft when CreateTweet lacks rest_id".to_string(),
        },
    );
    let submit_out = core.update(
        PluginUpdateContext::default(),
        PluginStateRef {
            tabs: &mut tabs,
            topology: PluginTopology::new(&ws, X_PLUGIN_ID, None, &open_panels),
            media: &mut media,
        },
        XMessage::SubmitComposerDraft {
            is_private: false,
            active_tab: None::<TabId>,
        },
    );
    for m in submit_out.tasks.collect_all().await {
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, None, &open_panels),
                media: &mut media,
            },
            m,
        );
    }
    assert_eq!(
        core.composer_lane(false).draft.text,
        "Preserved draft when CreateTweet lacks rest_id",
        "XDraft must be preserved intact when CreateTweet returns 200 without rest_id"
    );
    assert!(core.composer_lane(false).status_error.is_some());
}

#[cfg(all(feature = "iced", feature = "egui"))]
mod x_composer_dual_views {
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use scry_core::{AuthRecoveryKind, DomainKeyCode, KeyPressInput, ShellCommand, TestSandbox};
use scry_plugin_x::client::XEndpoints;
use scry_plugin_x::{
    XMessage, XPlugin, X_COMPOSER_PANEL_KEY, X_PLUGIN_ID,
};
use scry_runtime::ClipboardReadData;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_sample_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(24, 24, image::Rgba([60, 140, 240, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

async fn spawn_composer_shell_mock_server(
    reject_226: Arc<Mutex<bool>>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let paths_hit = Arc::new(Mutex::new(Vec::<String>::new()));
    let paths_c = Arc::clone(&paths_hit);

    let mut key_bytes = [0x33u8; 48];
    key_bytes[2] = 0;
    key_bytes[3] = 8;
    key_bytes[4] = 8;
    key_bytes[5] = 1;
    key_bytes[6] = 10;
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let signing_html = format!(
        r#"<html><head><meta name="twitter-site-verification" content="{key_b64}">
           <script>"ondemand.s":"abcdef0123456789"</script></head><body>
           <svg id="loading-x-anim-0"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-1"><path d="M0 0"/><path d="M 10 20 C 0 100 200 100 200 100 141 85 255 170 255"/></svg>
           <svg id="loading-x-anim-2"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           <svg id="loading-x-anim-3"><path d="M0 0"/><path d="M 10 20 C 0 0 0 0 0 0 0 85 255 170 255"/></svg>
           </body></html>"#
    );

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let paths_log = Arc::clone(&paths_c);
            let reject_flag = Arc::clone(&reject_226);
            let html = signing_html.clone();
            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(16_384);
                let mut tmp = [0u8; 16_384];
                let mut header_end: Option<usize> = None;
                let mut content_len = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.split("\r\n").skip(1) {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(hend) = header_end
                        && buf.len() >= hend + content_len
                    {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..header_end.unwrap_or(buf.len())]);
                let req_line = raw.split("\r\n").next().unwrap_or("");
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                let path_only = path.split('?').next().unwrap_or(path);
                paths_log.lock().expect("lock").push(path.to_string());

                let (status, ct, body): (u16, &str, Vec<u8>) = match path_only {
                    "/" | "/i/embed" => (200, "text/html", html.into_bytes()),
                    "/responsive-web/client-web/ondemand.s.abcdef0123456789a.js" => (
                        200,
                        "application/javascript",
                        br#"function f(x){return [parseInt(x[2], 16), parseInt(x[3], 16), parseInt(x[4], 16), parseInt(x[6], 16)];}"#.to_vec(),
                    ),
                    _ if path_only.ends_with("/TweetDetail") => {
                        let detail = serde_json::json!({
                            "data": {
                                "threaded_conversation_with_injections_v2": {
                                    "instructions": [{
                                        "type": "TimelineAddEntries",
                                        "entries": [
                                            {
                                                "entryId": "tweet-200",
                                                "content": {
                                                    "entryType": "TimelineTimelineItem",
                                                    "itemContent": {
                                                        "itemType": "TimelineTweet",
                                                        "tweet_results": {
                                                            "result": {
                                                                "__typename": "Tweet",
                                                                "rest_id": "200",
                                                                "core": {"user_results": {"result": {"rest_id": "999", "legacy": {"name": "Focal Rust", "screen_name": "focal_rust", "description": ""}}}},
                                                                "legacy": {
                                                                    "id_str": "200",
                                                                    "full_text": "Focal post 200",
                                                                    "created_at": "Sat Nov 28 05:02:00 +0000 2026",
                                                                    "favorite_count": 5,
                                                                    "bookmark_count": 1,
                                                                    "retweet_count": 2
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            },
                                            {
                                                "entryId": "conversationthread-201",
                                                "content": {
                                                    "entryType": "TimelineTimelineModule",
                                                    "items": [{
                                                        "entryId": "conversationthread-201-tweet-201",
                                                        "item": {
                                                            "itemContent": {
                                                                "itemType": "TimelineTweet",
                                                                "tweet_results": {
                                                                    "result": {
                                                                        "__typename": "Tweet",
                                                                        "rest_id": "201",
                                                                        "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "My Dev", "screen_name": "my_dev", "description": ""}}}},
                                                                        "legacy": {
                                                                            "id_str": "201",
                                                                            "full_text": "My own reply 201",
                                                                            "created_at": "Sat Nov 28 05:05:00 +0000 2026",
                                                                            "in_reply_to_status_id_str": "200",
                                                                            "in_reply_to_screen_name": "focal_rust"
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }]
                                                }
                                            }
                                        ]
                                    }]
                                }
                            }
                        });
                        (200, "application/json", detail.to_string().into_bytes())
                    }
                    "/i/media/upload.json" => {
                        if path.contains("command=APPEND") {
                            (204, "text/plain", Vec::new())
                        } else {
                            (
                                200,
                                "application/json",
                                br#"{"media_id_string":"9001"}"#.to_vec(),
                            )
                        }
                    }
                    "/i/api/1.1/media/metadata/create.json" => (200, "application/json", b"{}".to_vec()),
                    _ if path_only.ends_with("/CreateTweet") => {
                        if *reject_flag.lock().expect("lock") {
                            let err = r#"{"errors":[{"code":226,"message":"Automated request rejected"}]}"#;
                            (200, "application/json", err.as_bytes().to_vec())
                        } else {
                            let created = serde_json::json!({
                                "data": {
                                    "create_tweet": {
                                        "tweet_results": {
                                            "result": {
                                                "__typename": "Tweet",
                                                "rest_id": "999202",
                                                "core": {"user_results": {"result": {"rest_id": "777", "legacy": {"name": "My Dev", "screen_name": "my_dev", "description": ""}}}},
                                                "legacy": {
                                                    "id_str": "999202",
                                                    "full_text": "Posted from DockablePanel!",
                                                    "created_at": "Sat Nov 28 06:00:00 +0000 2026",
                                                    "in_reply_to_status_id_str": "200",
                                                    "in_reply_to_screen_name": "focal_rust"
                                                }
                                            }
                                        }
                                    }
                                }
                            });
                            (200, "application/json", created.to_string().into_bytes())
                        }
                    }
                    _ if path_only.ends_with("/FavoriteTweet")
                        || path_only.ends_with("/CreateBookmark")
                        || path_only.ends_with("/CreateRetweet")
                        || path_only.ends_with("/DeleteTweet") =>
                    {
                        (200, "application/json", b"{\"data\":{\"ok\":true}}".to_vec())
                    }
                    _ => (404, "text/plain", b"not found".to_vec()),
                };

                let head = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });
    (format!("http://{addr}"), paths_hit)
}

#[tokio::test]
async fn iced_and_egui_composer_dockable_panel_target_chips_media_publish_and_card_confirmations() {
    use scry_iced::PluginView as _;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;

    let reject_226 = Arc::new(Mutex::new(false));
    let (base, paths_hit) = spawn_composer_shell_mock_server(Arc::clone(&reject_226)).await;

    // =========================================================================
    // Part A: scry-iced BrowserShell workspace-scoped DockablePanel & XCards
    // =========================================================================
    let iced_sandbox = TestSandbox::new("iced_x_composer_e2e");
    let drop_png_path = iced_sandbox.join("dropped_photo.png");
    std::fs::write(&drop_png_path, make_sample_png()).expect("write png");

    let iced_profile =
        scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &iced_sandbox);
    let router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let (mut iced_shell, _) = scry_iced::BrowserShell::new(iced_profile, router);
    iced_shell.enable_headless_task_capture();

    if let Some(core) = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=iced_tok; ct0=iced_csrf; twid=u%3D777", false);
        core.cookie_store.save().expect("save");
    }

    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged(
            "https://x.com/focal_rust/status/200".to_string(),
        ),
    ));
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    iced_shell.settle_plugin_tasks_async().await;

    let tab_id = iced_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab");

    let press_iced_key = |shell: &mut scry_iced::BrowserShell, ch: char, shift: bool| {
        let code = match ch.to_ascii_lowercase() {
            'a' => DomainKeyCode::KeyA,
            'q' => DomainKeyCode::KeyQ,
            'f' => DomainKeyCode::KeyF,
            'b' => DomainKeyCode::KeyB,
            'r' => DomainKeyCode::KeyR,
            'd' => DomainKeyCode::KeyD,
            'j' => DomainKeyCode::KeyJ,
            _ => DomainKeyCode::Other,
        };
        let mut input = KeyPressInput::char(ch.to_string(), code);
        if shift {
            input = input.with_shift();
        }
        let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
            window_id: None,
            input,
            is_input_focused: false,
        });
    };

    // 1. Press 'a' -> mounts workspace-scoped "x_composer" DockablePanel with New Post target!
    assert!(!iced_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY));
    press_iced_key(&mut iced_shell, 'a', false);
    assert!(iced_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY));
    assert_eq!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .target
            .chip_label(),
        "New Post"
    );

    // Verify XIcedView exposes ComposerBody widget ID for keyboard focus!
    let iced_view = scry_plugin_x::XIcedView::new();
    assert!(
        iced_view
            .resolve_input_widget_id(&scry_runtime::PluginInputRole::ComposerBody)
            .is_some(),
        "XIcedView must resolve PluginInputRole::ComposerBody widget ID"
    );

    // 2. Press 'q' on focused post 200 -> updates target chip to "Replying to @focal_rust #200"!
    press_iced_key(&mut iced_shell, 'q', false);
    assert!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .target
            .chip_label()
            .contains("Replying to @focal_rust")
    );

    // 3. Switch to a NewBlankTab -> workspace-scoped composer remains open across tab switches!
    let _ = iced_shell.update(scry_iced::ShellMessage::ShellCmd(ShellCommand::NewTab));
    assert!(
        iced_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY),
        "workspace-scoped x_composer panel must remain mounted across tab switches"
    );
    let _ = iced_shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::TabSelected(tab_id),
    ));

    // 4. Attach clipboard PNG + alt-text, trigger 226 challenge -> halts & renders AuthRecoveryBanner, then succeed!
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ComposerTextChanged {
            is_private: false,
            text: "Posted from DockablePanel!".to_string(),
        },
    );
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::DraftClipboardRead {
            is_private: false,
            data: ClipboardReadData {
                image_png: Some(make_sample_png()),
                ..Default::default()
            },
        },
    );
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SetDraftAttachmentAltText {
            is_private: false,
            index: 0,
            alt_text: "Pasted PNG alt".to_string(),
        },
    );

    *reject_226.lock().expect("lock") = true;
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SubmitComposerDraft {
            is_private: false,
            active_tab: Some(tab_id),
        },
    );
    iced_shell.settle_plugin_tasks_async().await;
    assert_eq!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .auth_recovery
            .as_ref()
            .map(|r| r.kind),
        Some(AuthRecoveryKind::AccountLocked)
    );

    // Render full Iced shell + open composer panel + AuthRecoveryBanner + inline Repost confirmation via tiny-skia!
    press_iced_key(&mut iced_shell, 'R', true);
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    {
        let mut elem = iced_shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 840.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }

    // Clear 226 lock, reset circuit breaker, and submit successfully -> reply 999202 appended!
    *reject_226.lock().expect("lock") = false;
    if let Some(core) = iced_shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.client.reset_circuit_breaker();
    }
    let _ = iced_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::SubmitComposerDraft {
            is_private: false,
            active_tab: Some(tab_id),
        },
    );
    iced_shell.settle_plugin_tasks_async().await;
    assert!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .is_empty(),
        "draft must clear after successful CreateTweet"
    );
    assert!(
        iced_shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .get(tab_id)
            .unwrap()
            .thread()
            .unwrap()
            .contains_status(999_202)
    );

    // =========================================================================
    // Part B: scry-egui BrowserShell workspace-scoped DockablePanel & XCards
    // =========================================================================
    let egui_sandbox = TestSandbox::new("egui_x_composer_e2e");
    let egui_profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, &egui_sandbox)
        .with_toolkit_id("egui");
    let egui_router = scry_egui::ViewRouter::new()
        .with_plugin(XPlugin::new().with_endpoints(XEndpoints::with_loopback_base(&base)));
    let mut egui_shell = scry_egui::BrowserShell::new(egui_profile, egui_router);

    if let Some(core) = egui_shell.plugin::<XPlugin>(X_PLUGIN_ID) {
        core.cookie_store
            .import_from_raw_str("Cookie: auth_token=egui_tok; ct0=egui_csrf; twid=u%3D777", false);
        core.cookie_store.save().expect("save");
    }

    let ctx = egui::Context::default();
    egui_shell.install_loaders(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));

    async fn pump_egui(
        shell: &mut scry_egui::BrowserShell,
        ctx: &egui::Context,
        screen: egui::Rect,
    ) {
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(8)).await;
            shell.run_headless_frame(
                ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
        }
    }

    egui_shell.submit_url("https://x.com/focal_rust/status/200");
    pump_egui(&mut egui_shell, &ctx, screen).await;

    let egui_tid = egui_shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("egui tab");

    // Drag-and-drop a file into Iced BrowserShell + open composer via 'a' in egui BrowserShell!
    let iced_wid = iced_shell.focused_window_id().expect("iced window id");
    let _ = iced_shell.update(scry_iced::ShellMessage::FileDropped(
        iced_wid,
        drop_png_path.clone(),
    ));
    assert_eq!(
        iced_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .attachments
            .len(),
        1,
        "FileDropped must attach media to XDraft"
    );

    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Text("a".to_string()),
            ],
            ..Default::default()
        },
    );
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::DraftFilePicked {
            is_private: false,
            path: Some(drop_png_path),
        },
    );
    assert!(
        egui_shell.is_panel_open(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY),
        "pressing 'a' must mount x_composer in egui"
    );
    assert_eq!(
        egui_shell
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .unwrap()
            .composer_lane(false)
            .draft
            .attachments
            .len(),
        1
    );

    // Check panel_meta badge reflects New Post -> QuotePost -> Reply!
    let meta_new = egui_shell
        .panel_meta(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY, Some(egui_tid))
        .expect("egui composer panel_meta");
    assert_eq!(meta_new.badge_text.as_deref(), Some("New Post"));

    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::OpenComposerQuote {
            tab_id: Some(egui_tid),
            status_id: 200,
            author_handle: "focal_rust".to_string(),
        },
    );
    let meta_quote = egui_shell
        .panel_meta(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY, Some(egui_tid))
        .expect("quote meta");
    assert!(
        meta_quote
            .badge_text
            .as_deref()
            .unwrap_or("")
            .contains("Quoting @focal_rust")
    );

    // Stage inline Repost & Delete prompts and run headless egui frames to exercise full panel + card rendering!
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::PromptRepostChoice {
            tab_id: egui_tid,
            status_id: 200,
        },
    );
    egui_shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::PromptDeletePost {
            tab_id: egui_tid,
            status_id: 201,
        },
    );
    pump_egui(&mut egui_shell, &ctx, screen).await;

    // Unfocus the composer body TextEdit (`OpenComposerQuote` focused `ComposerBody`!) so single-key
    // stream shortcuts ('f' Like, 'b' Bookmark) dispatch to the focused XCard!
    scry_egui::unfocus_all(&ctx);
    egui_shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
    );

    // Toggle Like ('f') + Bookmark ('s') via keyboard in egui!
    paths_hit.lock().expect("lock").clear();
    for (key, txt) in [(egui::Key::F, "f"), (egui::Key::S, "s")] {
        egui_shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::Text(txt.to_string()),
                ],
                ..Default::default()
            },
        );
    }
    pump_egui(&mut egui_shell, &ctx, screen).await;

    let hit = paths_hit.lock().expect("lock").clone();
    assert!(hit.iter().any(|p| p.ends_with("/FavoriteTweet")));
    assert!(hit.iter().any(|p| p.ends_with("/CreateBookmark")));
}

}
