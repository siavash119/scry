use rschan::model::api::*;

const BOARDS_JSON: &str = include_str!("fixtures/boards.json");
const CATALOG_JSON: &str = include_str!("fixtures/catalog.json");
const THREAD_JSON: &str = include_str!("fixtures/thread.json");
const ARCHIVE_JSON: &str = include_str!("fixtures/archive.json");
const THREADS_JSON: &str = include_str!("fixtures/threads.json");
const INDEX_PAGE_JSON: &str = include_str!("fixtures/index_page.json");

#[test]
fn test_parse_boards_endpoint() {
    let response = parse_boards(BOARDS_JSON).expect("boards.json should parse cleanly");
    assert_eq!(response.boards.len(), 2);

    let g = response.find_board("g").expect("Should find /g/ board");
    assert_eq!(g.board, "g");
    assert_eq!(g.title, "Technology");
    assert!(g.is_work_safe());
    assert!(g.has_spoilers());
    assert!(g.has_archive());
    assert_eq!(g.display_name(), "/g/ - Technology");
    assert_eq!(g.per_page, 15);
    assert_eq!(g.pages, 10);
    assert_eq!(g.max_filesize, 4194304);

    let cooldowns = g.cooldowns.as_ref().expect("Cooldowns should be present");
    assert_eq!(cooldowns.threads, 30);
    assert_eq!(cooldowns.replies, 7);
    assert_eq!(cooldowns.images, 15);

    let v = response.find_board("v").expect("Should find /v/ board");
    assert_eq!(v.board, "v");
    assert_eq!(v.title, "Video Games");
    assert_eq!(v.custom_spoilers, Some(3));

    // Troll flags
    let flags = response.troll_flags.as_ref().expect("Troll flags should be present");
    assert_eq!(flags.get("AC").map(String::as_str), Some("Anarcho-Capitalist"));
}

#[test]
fn test_parse_thread_endpoint() {
    let thread = parse_thread(THREAD_JSON).expect("thread.json should parse cleanly");
    assert_eq!(thread.posts.len(), 4);
    assert_eq!(thread.total_replies(), 3);
    assert_eq!(thread.total_images(), 2);

    // Verify OP post
    let op = thread.op().expect("OP should exist");
    assert_eq!(op.no, 100000000);
    assert!(op.is_op());
    assert!(op.is_sticky());
    assert!(!op.is_closed());
    assert!(op.has_file());
    assert!(!op.is_spoiler());
    assert_eq!(op.sub.as_deref(), Some("Official Rust Desktop Client Development"));
    assert_eq!(op.filename.as_deref(), Some("ferris_desktop"));
    assert_eq!(op.ext.as_deref(), Some(".png"));
    assert_eq!(op.w, Some(1920));
    assert_eq!(op.h, Some(1080));
    assert_eq!(op.fsize, Some(524288));

    let site = ChanSite::four_chan();
    assert_eq!(
        op.image_url(&site, "g").unwrap(),
        "https://i.4cdn.org/g/1729324800000.png"
    );
    assert_eq!(
        op.thumbnail_url(&site, "g").unwrap(),
        "https://i.4cdn.org/g/1729324800000s.jpg"
    );

    // Verify reply post 1
    let reply1 = thread.find_post(100000001).expect("Post 100000001 should exist");
    assert!(!reply1.is_op());
    assert_eq!(reply1.resto, 100000000);
    assert_eq!(reply1.country.as_deref(), Some("US"));
    assert_eq!(reply1.country_name.as_deref(), Some("United States"));
    assert_eq!(reply1.flag_url(&site).unwrap(), "https://s.4cdn.org/image/country/us.gif");

    // Clean comment & quote extraction
    let clean = reply1.clean_comment();
    assert!(clean.contains(">100000000"));
    assert!(clean.contains("Is this written with Dioxus? Very nice."));
    assert_eq!(reply1.extract_reply_quotes(), vec![100000000]);

    // Verify reply post 2 (Mod tripcode and capcode)
    let mod_post = thread.find_post(100000002).expect("Post 100000002 should exist");
    assert_eq!(mod_post.trip.as_deref(), Some("!W654321Mod"));
    assert_eq!(mod_post.capcode.as_deref(), Some("mod"));

    // Verify reply post 3 (Spoiler image)
    let spoiler_post = thread.find_post(100000003).expect("Post 100000003 should exist");
    assert!(spoiler_post.is_spoiler());
    assert_eq!(
        spoiler_post.thumbnail_url(&site, "g").unwrap(),
        "https://s.4cdn.org/image/spoiler-1.png"
    );
}

#[test]
fn test_parse_catalog_endpoint() {
    let catalog = parse_catalog(CATALOG_JSON).expect("catalog.json should parse cleanly");
    assert_eq!(catalog.len(), 1);

    let all = catalog.all_threads();
    assert_eq!(all.len(), 2);

    let t1 = catalog.find_thread(100000000).expect("Should find thread 100000000");
    assert_eq!(t1.no, 100000000);
    assert!(t1.is_sticky());
    assert_eq!(t1.replies, Some(3));
    assert_eq!(t1.images, Some(1));
    assert_eq!(t1.last_replies.len(), 2);
    assert_eq!(t1.display_title(), "Official Rust Desktop Client Development");

    let t2 = catalog.find_thread(99999990).expect("Should find thread 99999990");
    assert_eq!(t2.display_title(), "Linux & BSD Desktop Discussion");
}

#[test]
fn test_parse_threads_index_endpoint() {
    let threads_index = parse_threads_index(THREADS_JSON).expect("threads.json should parse cleanly");
    assert_eq!(threads_index.len(), 2);

    assert_eq!(threads_index[0].page, 1);
    assert_eq!(threads_index[0].threads.len(), 2);
    assert_eq!(threads_index[0].threads[0].no, 100000000);
    assert_eq!(threads_index[0].threads[0].last_modified, 1729325400);

    assert_eq!(threads_index[1].page, 2);
    assert_eq!(threads_index[1].threads.len(), 1);
    assert_eq!(threads_index[1].threads[0].no, 99999900);
}

#[test]
fn test_parse_index_page_endpoint() {
    let index_page = parse_index_page(INDEX_PAGE_JSON).expect("index_page.json should parse cleanly");
    assert_eq!(index_page.threads.len(), 1);

    let thread = &index_page.threads[0];
    let op = thread.op().expect("Index thread should have OP");
    assert_eq!(op.no, 100000000);
    assert_eq!(thread.replies().len(), 1);
    assert_eq!(thread.replies()[0].no, 100000001);
}

#[test]
fn test_parse_archive_endpoint() {
    let archive = parse_archive(ARCHIVE_JSON).expect("archive.json should parse cleanly");
    assert_eq!(archive.len(), 7);
    assert!(!archive.is_empty());
    assert!(archive.contains(99999800));
    assert!(archive.contains(99999500));
    assert!(!archive.contains(12345));
}

#[test]
fn test_endpoint_url_resolvers() {
    let four_chan = ChanSite::four_chan();
    assert_eq!(four_chan.boards_url(), "https://a.4cdn.org/boards.json");
    assert_eq!(four_chan.catalog_url("g"), "https://a.4cdn.org/g/catalog.json");
    assert_eq!(four_chan.threads_url("v"), "https://a.4cdn.org/v/threads.json");
    assert_eq!(four_chan.index_page_url("g", 1), "https://a.4cdn.org/g/1.json");
    assert_eq!(four_chan.thread_url("g", 12345), "https://a.4cdn.org/g/thread/12345.json");
    assert_eq!(four_chan.archive_url("g"), "https://a.4cdn.org/g/archive.json");
    assert_eq!(four_chan.image_url("g", 1729000000, ".png"), "https://i.4cdn.org/g/1729000000.png");
    assert_eq!(four_chan.thumbnail_url("g", 1729000000), "https://i.4cdn.org/g/1729000000s.jpg");
    assert_eq!(four_chan.spoiler_url(None), "https://s.4cdn.org/image/spoiler.png");
    assert_eq!(four_chan.spoiler_url(Some(2)), "https://s.4cdn.org/image/spoiler-2.png");

    // Custom site (Rule 2)
    let custom = ChanSite::custom(
        "8chan",
        "https://sys.8ch.net",
        "https://media.8ch.net",
        "https://static.8ch.net",
    );
    assert_eq!(custom.boards_url(), "https://sys.8ch.net/boards.json");
    assert_eq!(custom.catalog_url("tech"), "https://sys.8ch.net/tech/catalog.json");
    assert_eq!(custom.thread_url("tech", 456), "https://sys.8ch.net/tech/thread/456.json");
    assert_eq!(custom.image_url("tech", 999, "jpg"), "https://media.8ch.net/tech/999.jpg");
}

#[test]
fn test_resilience_to_malformed_and_incomplete_json() {
    // Malformed JSON should return an Err, never panic (Rule 1)
    let bad_json = "{ this is not json }";
    assert!(parse_boards(bad_json).is_err());
    assert!(parse_thread(bad_json).is_err());
    assert!(parse_catalog(bad_json).is_err());
    assert!(parse_archive(bad_json).is_err());
    assert!(parse_index_page(bad_json).is_err());
    assert!(parse_threads_index(bad_json).is_err());

    // Incomplete post with only mandatory fields should default gracefully
    let minimal_thread_json = r#"{
        "posts": [
            { "no": 1234, "time": 1729000000 }
        ]
    }"#;
    let minimal = parse_thread(minimal_thread_json).expect("Minimal thread should parse with defaults");
    let op = minimal.op().expect("Minimal post should be OP by default");
    assert_eq!(op.name, "Anonymous");
    assert_eq!(op.resto, 0);
    assert!(!op.has_file());
    assert!(!op.is_sticky());
    assert!(!op.is_closed());
}

#[test]
fn test_post_video_and_webm_detection() {
    let mut post: Post = serde_json::from_str(
        r#"{"no": 12345, "resto": 0, "time": 1729324800, "name": "Anonymous", "tim": 1729324800123, "ext": ".webm"}"#
    ).expect("Post JSON should parse");

    assert!(post.has_file());
    assert!(post.is_video());
    assert!(post.is_webm());

    post.ext = Some(".mp4".to_string());
    assert!(post.is_video());
    assert!(!post.is_webm());

    post.ext = Some(".png".to_string());
    assert!(!post.is_video());
    assert!(!post.is_webm());
}

#[test]
fn test_thread_archive_folder_and_media_storage() {
    use rschan::model::api::client::{
        load_thread_archive, save_thread_archive, thread_archive_dir, thread_thumbnails_dir,
    };

    let temp_dir = std::env::temp_dir().join(format!("rschan_thread_arch_test_{}", std::process::id()));

    let thread_no = 110116199;
    let board = "g";
    let mock_json = r#"{"posts":[{"no":110116199,"resto":0,"time":1729324800,"name":"Anonymous"}]}"#;

    // Save thread archive
    save_thread_archive(&temp_dir, board, thread_no, mock_json);

    // Verify folder exists: temp_dir/g/110116199/
    let t_dir = thread_archive_dir(&temp_dir, board, thread_no);
    assert!(t_dir.exists());
    assert!(t_dir.join("thread.json").exists());
    assert!(
        !t_dir.join("thread_110116199.json").exists(),
        "Thread JSON should only be saved once as thread.json"
    );

    // Verify thumbnails folder exists: temp_dir/g/110116199/thumbnails/
    let thumb_dir = thread_thumbnails_dir(&temp_dir, board, thread_no);
    std::fs::create_dir_all(&thumb_dir).unwrap();
    std::fs::write(thumb_dir.join("110116199s.jpg"), b"thumb_bytes").unwrap();
    std::fs::write(t_dir.join("110116199.png"), b"image_bytes").unwrap();
    std::fs::write(t_dir.join("110116199.webm"), b"\x1A\x45\xDF\xA3MockWebmVideoBytes").unwrap();
    std::fs::write(t_dir.join("110116199.gif"), b"GIF89aMockGifBytes").unwrap();

    assert!(thumb_dir.exists());
    assert!(thumb_dir.join("110116199s.jpg").exists());
    assert!(t_dir.join("110116199.png").exists());
    assert!(t_dir.join("110116199.webm").exists());
    assert!(t_dir.join("110116199.gif").exists());

    // Verify loaded content
    let loaded = load_thread_archive(&temp_dir, board, thread_no).expect("Should load thread archive");
    assert!(loaded.contains("110116199"));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_if_modified_since_header_formatting_and_304_cache_handling() {
    use rschan::model::api::client::{
        cached_file_if_modified_since, save_thread_archive, thread_archive_dir,
    };

    let temp_dir = std::env::temp_dir().join(format!("rschan_ims_test_{}", std::process::id()));
    let thread_no = 100000000;
    let board = "g";
    let mock_json = r#"{"posts":[{"no":100000000,"resto":0,"time":1729324800,"name":"Cached OP"}]}"#;

    // Save thread archive so a local file exists
    save_thread_archive(&temp_dir, board, thread_no, mock_json);

    let t_dir = thread_archive_dir(&temp_dir, board, thread_no);
    let cached_file = t_dir.join("thread.json");
    assert!(cached_file.exists());

    // 1. Verify cached_file_if_modified_since produces a valid RFC 7231 / HTTP-date
    let ims = cached_file_if_modified_since(&cached_file).expect("Should compute If-Modified-Since");
    assert!(ims.ends_with("GMT"), "HTTP date must end with GMT");
    let parsed_time = httpdate::parse_http_date(&ims).expect("Must be valid HTTP date");
    assert!(parsed_time <= std::time::SystemTime::now());

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_media_loads_from_archive_if_available() {
    use rschan::model::api::client::{thread_archive_dir, thread_thumbnails_dir};
    use rschan::model::api::endpoint::ChanSite;
    use rschan::model::api::parse_thread;

    let temp_dir = std::env::temp_dir().join(format!("rschan_media_load_test_{}", std::process::id()));
    let thread_no = 110116199;
    let board = "g";
    let site = ChanSite::four_chan();

    let mut post = parse_thread(THREAD_JSON).unwrap().posts.remove(0);
    post.tim = Some(1792444887017236);
    post.ext = Some(".gif".to_string());
    post.spoiler = None;

    // 1. All media loads strictly from local archive:// protocol without mixed remote CDN content
    let arch_thumb = post.local_or_remote_thumbnail_url(&site, board, thread_no, &temp_dir).unwrap();
    assert!(arch_thumb.starts_with("archive://"), "Thumbnails must load from local archive://");
    assert!(!arch_thumb.contains("4cdn.org"), "Must not have mixed remote content");

    let arch_img = post.local_or_remote_image_url(&site, board, thread_no, &temp_dir).unwrap();
    assert!(arch_img.starts_with("archive://"), "Images must load from local archive://");
    assert!(!arch_img.contains("4cdn.org"), "Must not have mixed remote content");

    // 2. When media IS in the archive folder, it returns local archive:// URLs
    let t_dir = thread_archive_dir(&temp_dir, board, thread_no);
    let thumb_dir = thread_thumbnails_dir(&temp_dir, board, thread_no);
    std::fs::create_dir_all(&thumb_dir).unwrap();
    std::fs::write(thumb_dir.join("1792444887017236s.jpg"), b"thumb_data").unwrap();
    std::fs::write(t_dir.join("1792444887017236.gif"), b"gif_data").unwrap();

    let local_thumb = post.local_or_remote_thumbnail_url(&site, board, thread_no, &temp_dir).unwrap();
    assert!(local_thumb.starts_with("archive://"));
    assert!(local_thumb.ends_with("1792444887017236s.jpg"));

    let local_img = post.local_or_remote_image_url(&site, board, thread_no, &temp_dir).unwrap();
    assert!(local_img.starts_with("archive://"));
    assert!(local_img.ends_with("1792444887017236.gif"));

    // 3. Test video media (WebM) and PNG thumbnail loading
    std::fs::write(thumb_dir.join("1792444887017236s.png"), b"png_thumb").unwrap();
    std::fs::remove_file(thumb_dir.join("1792444887017236s.jpg")).unwrap();
    let local_png_thumb = post.local_or_remote_thumbnail_url(&site, board, thread_no, &temp_dir).unwrap();
    assert!(local_png_thumb.starts_with("archive://"));
    assert!(local_png_thumb.ends_with("1792444887017236s.png"));

    post.ext = Some(".webm".to_string());
    std::fs::write(t_dir.join("1792444887017236.webm"), b"webm_video_data").unwrap();
    let local_webm = post.local_or_remote_image_url(&site, board, thread_no, &temp_dir).unwrap();
    assert!(local_webm.starts_with("archive://"));
    assert!(local_webm.ends_with("1792444887017236.webm"));

    // 4. Test board code with slashes "/g/" resolves to identical directory
    let t_dir_slash = thread_archive_dir(&temp_dir, "/g/", thread_no);
    assert_eq!(t_dir, t_dir_slash);

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_archive_first_content_loading_never_mixes_remote_content() {
    use rschan::model::api::client::{load_thread_archive, save_thread_archive, ChanClient};
    use rschan::model::api::endpoint::ChanSite;

    let temp_dir = std::env::temp_dir().join(format!("rschan_archive_first_test_{}", std::process::id()));
    let client = ChanClient::new(ChanSite::four_chan());
    let board = "g";
    let thread_no = 100000000;

    // 1. Fetching a thread saves it into local archive and ensures all media exists locally
    let thread = client.fetch_thread(board, thread_no, Some(&temp_dir)).await.unwrap();
    assert!(!thread.posts.is_empty());
    assert!(load_thread_archive(&temp_dir, board, thread_no).is_some(), "Thread must be archived");

    // 2. Every single post with a file must resolve strictly to archive:// URLs without 4cdn.org remote content
    for post in &thread.posts {
        if post.has_file() {
            let thumb = post.local_or_remote_thumbnail_url(&client.site, board, thread_no, &temp_dir).unwrap();
            assert!(thumb.starts_with("archive://"), "Thumbnail must resolve to archive://");
            assert!(!thumb.contains("4cdn.org"), "Must not contain remote CDN URL");

            let full = post.local_or_remote_image_url(&client.site, board, thread_no, &temp_dir).unwrap();
            assert!(full.starts_with("archive://"), "Original image must resolve to archive://");
            assert!(!full.contains("4cdn.org"), "Must not contain remote CDN URL");
        }
    }

    // 3. Modifying the local archive content ensures subsequent fetch_thread returns the local archive first!
    let custom_json = r#"{"posts":[{"no":100000000,"resto":0,"time":1729324800,"name":"LocalArchiveUser","sub":"Custom Archived Subject","com":"Loaded directly from local archive"}]}"#;
    save_thread_archive(&temp_dir, board, thread_no, custom_json);

    let reloaded = client.fetch_thread(board, thread_no, Some(&temp_dir)).await.unwrap();
    assert_eq!(reloaded.op().unwrap().name, "LocalArchiveUser");
    assert_eq!(reloaded.op().unwrap().sub.as_deref(), Some("Custom Archived Subject"));
    assert_eq!(reloaded.op().unwrap().com.as_deref(), Some("Loaded directly from local archive"));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_path_to_archive_url_and_protocol_handler_with_range_requests() {
    use dioxus::desktop::wry::http::{header, Request, StatusCode};
    use rschan::model::api::client::{handle_archive_request, path_to_archive_url};
    use std::path::Path;

    let temp_dir = std::env::temp_dir().join(format!("rschan_proto_test_{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let test_img = temp_dir.join("photo.jpg");
    std::fs::write(&test_img, b"\xFF\xD8\xFF\xE0JpegBytesData").unwrap();
    let test_video = temp_dir.join("clip.webm");
    std::fs::write(&test_video, b"0123456789ABCDEF").unwrap();

    let unix_path = Path::new("/home/user/.rschan/archives/g/110116199/thumbnails/123s.jpg");
    let url = path_to_archive_url(unix_path);
    assert!(url.starts_with("archive://file/"));
    assert_eq!(url, "archive://file/home/user/.rschan/archives/g/110116199/thumbnails/123s.jpg");

    // Test 1: Full image request via archive:// protocol
    let img_url = path_to_archive_url(&test_img);
    let req = Request::builder().uri(&img_url).body(Vec::new()).unwrap();
    let res = handle_archive_request(&req);
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get(header::CONTENT_TYPE).unwrap(), "image/jpeg");
    assert_eq!(res.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(), "*");
    assert_eq!(res.body().as_ref(), b"\xFF\xD8\xFF\xE0JpegBytesData");

    // Test 2: Video request with Range header (essential for WebKit HTML5 video)
    let video_url = path_to_archive_url(&test_video);
    let req = Request::builder()
        .uri(&video_url)
        .header(header::RANGE, "bytes=0-4")
        .body(Vec::new())
        .unwrap();
    let res = handle_archive_request(&req);
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.headers().get(header::CONTENT_TYPE).unwrap(), "video/webm");
    assert_eq!(res.headers().get(header::CONTENT_RANGE).unwrap(), "bytes 0-4/16");
    assert_eq!(res.body().as_ref(), b"01234");

    // Test 3: Not found
    let missing_url = "archive://file/tmp/nonexistent_file_12345.jpg";
    let req = Request::builder().uri(missing_url).body(Vec::new()).unwrap();
    let res = handle_archive_request(&req);
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_remote_api_to_local_storage_to_local_viewing_data_flow() {
    use dioxus::desktop::wry::http::Request;
    use rschan::model::api::client::{handle_archive_request, ChanClient};
    use rschan::model::api::endpoint::ChanSite;

    let temp_dir = std::env::temp_dir().join(format!("rschan_data_flow_test_{}", std::process::id()));
    let client = ChanClient::new(ChanSite::four_chan());
    let board = "g";
    let thread_no = 100000000;

    // 1. Remote API endpoint downloads content and stores it into local storage
    let thread = client.fetch_thread(board, thread_no, Some(&temp_dir)).await.unwrap();
    let thread_file = temp_dir.join("g").join("100000000").join("thread.json");
    assert!(thread_file.exists(), "Remote API endpoint response must be stored in local storage");

    // 2. Post thumbnail and media must be prepared in local storage
    let op = thread.op().unwrap();
    assert!(op.has_file());

    // 3. Local viewing layer resolves strictly to archive:// pointing to the locally stored file
    let local_thumb_url = op.local_or_remote_thumbnail_url(&client.site, board, thread_no, &temp_dir).unwrap();
    assert!(local_thumb_url.starts_with("archive://file/"), "Viewing URL must be local archive://");
    assert!(!local_thumb_url.contains("4cdn.org"), "Viewing layer must never contain remote CDN URLs");

    let local_image_url = op.local_or_remote_image_url(&client.site, board, thread_no, &temp_dir).unwrap();
    assert!(local_image_url.starts_with("archive://file/"), "Viewing URL must be local archive://");
    assert!(!local_image_url.contains("4cdn.org"), "Viewing layer must never contain remote CDN URLs");

    // 4. In-process archive:// protocol handler serves the local storage file
    let req = Request::builder().uri(&local_thumb_url).body(Vec::new()).unwrap();
    let res = handle_archive_request(&req);
    assert!(res.status().is_success(), "Local viewing protocol must successfully serve local storage file");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_download_and_save_original_media_pipeline() {
    use rschan::model::api::client::{is_real_media_file, thread_archive_dir, ChanClient};
    use rschan::model::api::endpoint::ChanSite;

    let temp_dir = std::env::temp_dir().join(format!("rschan_orig_download_{}", std::process::id()));
    let client = ChanClient::new(ChanSite::four_chan());
    let board = "g";
    let thread_no = 110120075;
    let url = "https://i.4cdn.org/g/1792502739356166.jpg";
    let fname = "1792502739356166.jpg";

    // 1. Download original media from remote CDN into local thread archive
    let result = client.download_and_save_original(board, thread_no, url, fname, &temp_dir).await;
    if let Ok(dest) = result {
        assert!(dest.exists(), "Original media must be saved to disk");
        assert!(is_real_media_file(&dest), "Downloaded original must be recognized as real media");
        let meta = std::fs::metadata(&dest).unwrap();
        assert!(meta.len() > 1000, "Downloaded original must be real full-size file, got len: {}", meta.len());

        // 2. Secondary call must recognize the existing real media and return immediately without re-downloading
        let cached_dest = client.download_and_save_original(board, thread_no, url, fname, &temp_dir).await.unwrap();
        assert_eq!(cached_dest, dest);
    } else {
        // In offline environments, verify path resolution and directory structure
        let t_dir = thread_archive_dir(&temp_dir, board, thread_no);
        assert!(t_dir.exists());
    }

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_first_run_thumbnail_on_demand_download_and_serving() {
    use dioxus::desktop::wry::http::Request;
    use rschan::model::api::client::{handle_archive_request, thread_thumbnails_dir};

    let temp_dir = std::env::temp_dir().join(format!("rschan_first_run_thumb_{}", std::process::id()));
    let board = "g";
    let thread_no = 110120075;
    let filename = "1792502739356166s.jpg";

    let thumb_file = thread_thumbnails_dir(&temp_dir, board, thread_no).join(filename);
    assert!(!thumb_file.exists(), "Thumbnail must not exist on first run before request");

    // Make an archive:// request on first run for unarchived thumbnail
    let uri = format!("archive://file{}", thumb_file.to_string_lossy());
    let req = Request::builder().uri(&uri).body(Vec::new()).unwrap();
    let res = handle_archive_request(&req);

    // Protocol handler must succeed with 200 OK without 404
    assert!(res.status().is_success(), "First-run thumbnail request must succeed with 200 OK without 404");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_html_entity_decoding_single_quotes_and_special_chars() {
    use rschan::model::api::post::{clean_html_comment, decode_html_entities, Post};

    // 1. Test single quotes entities
    assert_eq!(decode_html_entities("What&#039;s your OS?"), "What's your OS?");
    assert_eq!(decode_html_entities("Don&#39;t do that"), "Don't do that");
    assert_eq!(decode_html_entities("It&apos;s working"), "It's working");
    assert_eq!(decode_html_entities("Hex single &#x27; quote"), "Hex single ' quote");
    assert_eq!(decode_html_entities("Hex uppercase &#X27; quote"), "Hex uppercase ' quote");

    // 2. Test double quotes, ampersands, angle brackets
    assert_eq!(decode_html_entities("&quot;Hello World&quot;"), "\"Hello World\"");
    assert_eq!(decode_html_entities("AT&amp;T &amp; C&amp;A"), "AT&T & C&A");
    assert_eq!(decode_html_entities("&lt;script&gt;"), "<script>");
    assert_eq!(decode_html_entities("Plain text without entities"), "Plain text without entities");
    assert_eq!(decode_html_entities("Unescaped & in text AT&T"), "Unescaped & in text AT&T");

    // 3. Test dashes, quotes, and symbols
    assert_eq!(decode_html_entities("En&ndash;dash and Em&mdash;dash"), "En–dash and Em—dash");
    assert_eq!(decode_html_entities("&lsquo;Single&rsquo; &ldquo;Double&rdquo;"), "‘Single’ “Double”");
    assert_eq!(decode_html_entities("Euro &euro;, Copy &copy;, Ellipsis &hellip;"), "Euro €, Copy ©, Ellipsis …");

    // 4. Test clean_html_comment with line breaks and entities
    let comment = "Hello<br>What&#039;s up?<br/><span class=\"quote\">&gt;quoted text</span><br />Don&#39;t miss this!";
    let cleaned = clean_html_comment(comment);
    assert_eq!(cleaned, "Hello\nWhat's up?\n>quoted text\nDon't miss this!");

    // 5. Test Post clean helper methods (including OP post #544701222 example)
    let raw_json = r#"{
        "no": 544701222,
        "resto": 0,
        "time": 1729324800,
        "name": "Anonymous&#039;s Friend",
        "sub": "What&#039;s your favorite OS? Don&#39;t lie",
        "com": "Here&#039;s a test &amp; example &quot;quote&quot; with &gt;greentext",
        "filename": "my_cat&#039;s_photo",
        "ext": ".jpg"
    }"#;
    let post: Post = serde_json::from_str(raw_json).unwrap();
    assert_eq!(post.clean_sub().as_deref(), Some("What's your favorite OS? Don't lie"));
    assert_eq!(post.clean_name(), "Anonymous's Friend");
    assert_eq!(post.clean_filename().as_deref(), Some("my_cat's_photo"));
    assert!(post.clean_com().unwrap().contains("Here's a test & example \"quote\" with >greentext"));
}

#[test]
fn test_op_tab_title_fallback_to_body_with_ellipsis() {
    // 1. OP with subject: uses subject
    let op_with_sub = Post {
        no: 100,
        resto: 0,
        sub: Some("Desktop Thread".to_string()),
        com: Some("Post your desktop pictures".to_string()),
        ..Default::default()
    };
    assert_eq!(op_with_sub.tab_title(36), "Desktop Thread");

    // 2. OP with no subject, short body (<= 36 chars): uses full body content
    let op_no_sub_short = Post {
        no: 101,
        resto: 0,
        sub: None,
        com: Some("What mechanical keyboard to buy?".to_string()),
        ..Default::default()
    };
    assert_eq!(op_no_sub_short.tab_title(36), "What mechanical keyboard to buy?");

    // 3. OP with no subject, long body (> 36 chars): truncates with ellipsis
    let op_no_sub_long = Post {
        no: 102,
        resto: 0,
        sub: None,
        com: Some("Just bought a ThinkPad T480 and installed Debian 12 with XFCE, what are some essential packages?".to_string()),
        ..Default::default()
    };
    let title = op_no_sub_long.tab_title(36);
    assert_eq!(title, "Just bought a ThinkPad T480 and inst…");
    assert!(title.ends_with('…'), "Must end with ellipsis when overflowing 36 characters");

    // 4. OP with no subject and no comment: falls back to #no
    let op_no_sub_no_com = Post {
        no: 103,
        resto: 0,
        sub: None,
        com: None,
        ..Default::default()
    };
    assert_eq!(op_no_sub_no_com.tab_title(36), "#103");

    // 5. OP with no subject and HTML tags / entities in body: decodes and removes tags
    let op_with_html_com = Post {
        no: 104,
        resto: 0,
        sub: None,
        com: Some("&gt;tfw no gf<br>Why live? What&#039;s your coping mechanism?".to_string()),
        ..Default::default()
    };
    let clean_title = op_with_html_com.tab_title(36);
    assert_eq!(clean_title, ">tfw no gf Why live? What's your cop…");
}

#[tokio::test]
async fn test_country_flag_local_storage_and_archive_url() {
    use rschan::model::api::client::{country_flag_path, handle_archive_request};
    use rschan::model::api::post::Post;
    use dioxus::desktop::wry::http::Request;

    let temp_dir = std::env::temp_dir().join(format!("rschan_flag_test_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let post = Post {
        no: 999,
        resto: 0,
        country: Some("US".to_string()),
        country_name: Some("United States".to_string()),
        ..Default::default()
    };

    // 1. Verify country_flag_path
    let flag_file = country_flag_path(&temp_dir, "US");
    assert_eq!(flag_file, temp_dir.join("flags").join("us.gif"));

    // 2. Verify local_flag_url resolves to archive://
    let archive_url = post.local_flag_url(&temp_dir).expect("Must generate local flag url");
    assert!(archive_url.starts_with("archive://file"));
    assert!(archive_url.ends_with("/flags/us.gif"));
    assert!(!archive_url.contains("4cdn.org"), "Must never contain remote 4cdn.org URL");

    // 3. Verify handle_archive_request serves valid GIF
    let req = Request::builder()
        .uri(&archive_url)
        .body(Vec::new())
        .unwrap();

    let res = handle_archive_request(&req);
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers().get("content-type").unwrap(), "image/gif");

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}
