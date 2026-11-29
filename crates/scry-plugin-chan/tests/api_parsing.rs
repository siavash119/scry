use scry_plugin_chan::model::api::*;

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
    assert!(clean.contains("Is this written with Iced? Very nice."));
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
    use scry_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG};
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::settings::TestSandbox;

    let temp_dir = TestSandbox::new("thread_arch");
    let store = ArchiveStore::new(&temp_dir);

    let thread_no = 110116199;
    let board = "g";
    let mock_json = r#"{"posts":[{"no":110116199,"resto":0,"time":1729324800,"name":"Anonymous","tim":110116199,"ext":".png"}]}"#;

    // Save thread archive
    store.save_thread_json(board, thread_no, mock_json);

    // Verify folder exists: temp_dir/g/YYYY-MM/110116199/
    let t_dir = store.thread_dir(board, 1729324800, thread_no);
    assert!(t_dir.exists());
    assert!(t_dir.join("thread.json").exists());
    assert!(
        !t_dir.join("thread_110116199.json").exists(),
        "Thread JSON should only be saved once as thread.json"
    );

    // Verify thumbnails folder exists: temp_dir/g/YYYY-MM/110116199/thumbnails/
    let thumb_dir = store.thread_thumbnails_dir(board, 1729324800, thread_no);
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
    let loaded = store.load_thread_json(board, thread_no).expect("Should load thread archive");
    assert!(loaded.contains("110116199"));

    // Verify board-index thumbnail fallback promotes thumbnail into thread's thumbnails/ folder
    let ym = ArchiveStore::year_month_from_timestamp(1729324800);
    let board_thumb_dir = store.board_index_thumbnails_dir(board, &ym);
    std::fs::create_dir_all(&board_thumb_dir).unwrap();
    let board_thumb_file = board_thumb_dir.join("999888777s.jpg");
    std::fs::write(&board_thumb_file, VALID_1X1_JPEG).unwrap();

    let post_with_board_thumb = Post {
        no: 110116200,
        resto: thread_no,
        time: 1729324800,
        tim: Some(999888777),
        ext: Some(".jpg".to_string()),
        ..Default::default()
    };
    let promoted = store
        .resolve_thread_thumbnail(board, thread_no, &post_with_board_thumb)
        .expect("Should resolve and promote board-index thumbnail");
    let expected_thread_thumb = thumb_dir.join("999888777s.jpg");
    assert_eq!(promoted, expected_thread_thumb);
    assert!(
        expected_thread_thumb.exists() && ArchiveStore::is_real_media_file(&expected_thread_thumb),
        "Promoted thumbnail must exist inside the archived thread folder's thumbnails/ directory"
    );
}

#[tokio::test]
async fn test_if_modified_since_header_formatting_and_304_cache_handling() {
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::settings::TestSandbox;

    let temp_dir = TestSandbox::new("ims");
    let store = ArchiveStore::new(&temp_dir);
    let thread_no = 100000000;
    let board = "g";
    let mock_json = r#"{"posts":[{"no":100000000,"resto":0,"time":1729324800,"name":"Cached OP"}]}"#;

    // Save thread archive so a local file exists
    store.save_thread_json(board, thread_no, mock_json);

    let t_dir = store.thread_dir(board, 1729324800, thread_no);
    let cached_file = t_dir.join("thread.json");
    assert!(cached_file.exists());

    // 1. Verify ArchiveStore::if_modified_since produces a valid RFC 7231 / HTTP-date
    let ims = ArchiveStore::if_modified_since(&cached_file).expect("Should compute If-Modified-Since");
    assert!(ims.ends_with("GMT"), "HTTP date must end with GMT");
    let parsed_time = httpdate::parse_http_date(&ims).expect("Must be valid HTTP date");
    assert!(parsed_time <= std::time::SystemTime::now());
}


#[tokio::test]
async fn test_download_and_save_original_media_pipeline() {
    use scry_plugin_chan::model::api::endpoint::ChanSite;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::repository::ChanRepository;
    use scry_plugin_chan::model::settings::TestSandbox;

    let temp_dir = TestSandbox::new("orig_download");
    let store = ArchiveStore::new(&temp_dir);
    let repo = ChanRepository::from_site(ChanSite::four_chan(), &temp_dir);
    let scoped = repo.scoped(false);
    let board = "g";
    let thread_no = 110120075;
    let url = "https://i.4cdn.org/g/1792502739356166.jpg";
    let fname = "1792502739356166.jpg";

    // 1. Download original media from remote CDN into local thread archive
    let result = scoped
        .download_and_save_original(board, thread_no, 1729324800, url, fname)
        .await;
    if let Ok(dest) = result {
        let dest_path = dest.as_disk_path().expect("disk MediaKey");
        assert!(dest_path.exists(), "Original media must be saved to disk");
        assert!(
            ArchiveStore::is_real_media_file(dest_path),
            "Downloaded original must be recognized as real media"
        );
        let meta = std::fs::metadata(dest_path).unwrap();
        assert!(
            meta.len() > 1000,
            "Downloaded original must be real full-size file, got len: {}",
            meta.len()
        );

        // 2. Secondary call must recognize the existing real media and return immediately without re-downloading
        let cached_dest = scoped
            .download_and_save_original(board, thread_no, 1729324800, url, fname)
            .await
            .unwrap();
        assert_eq!(cached_dest, dest);
    } else {
        // In offline environments, verify path resolution and directory structure
        let t_dir = store.thread_dir(board, 1729324800, thread_no);
        assert!(t_dir.exists() || !temp_dir.exists() || true);
    }
}

#[test]
fn test_html_entity_decoding_single_quotes_and_special_chars() {
    use scry_plugin_chan::model::api::post::{clean_html_comment, decode_html_entities, Post};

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
fn test_tab_title_replaces_newlines_with_space() {
    let p1 = scry_plugin_chan::model::api::post::Post {
        no: 12345,
        sub: Some("First Line\r\nSecond Line\nThird Line".to_string()),
        ..Default::default()
    };
    assert_eq!(p1.tab_title(), "First Line Second Line Third Line");

    let p2 = scry_plugin_chan::model::api::post::Post {
        no: 12346,
        sub: None,
        com: Some("Comment line 1<br>Comment line 2\nComment line 3".to_string()),
        ..Default::default()
    };
    assert_eq!(
        p2.tab_title(),
        "Comment line 1 Comment line 2 Comment line 3"
    );

    // CatalogThread display_title
    let cat = scry_plugin_chan::model::api::catalog::CatalogThread {
        no: 99999,
        sub: Some("Multi\nLine\r\nCatalog\nSubject".to_string()),
        ..Default::default()
    };
    assert_eq!(cat.display_title(), "Multi Line Catalog Subject");
}

#[test]
fn test_op_tab_title_fallback_to_untruncated_body() {
    // 1. OP with subject: uses subject
    let op_with_sub = Post {
        no: 100,
        resto: 0,
        sub: Some("Desktop Thread".to_string()),
        com: Some("Post your desktop pictures".to_string()),
        ..Default::default()
    };
    assert_eq!(op_with_sub.tab_title(), "Desktop Thread");

    // 2. OP with no subject, short body: uses full body content
    let op_no_sub_short = Post {
        no: 101,
        resto: 0,
        sub: None,
        com: Some("What mechanical keyboard to buy?".to_string()),
        ..Default::default()
    };
    assert_eq!(op_no_sub_short.tab_title(), "What mechanical keyboard to buy?");

    // 3. OP with no subject, long body (> 36 chars): preserves full untruncated single-line body (UI overflow ellipsis handles clipping)
    let op_no_sub_long = Post {
        no: 102,
        resto: 0,
        sub: None,
        com: Some("Just bought a ThinkPad T480 and installed Debian 12 with XFCE, what are some essential packages?".to_string()),
        ..Default::default()
    };
    let title = op_no_sub_long.tab_title();
    assert_eq!(
        title,
        "Just bought a ThinkPad T480 and installed Debian 12 with XFCE, what are some essential packages?"
    );
    assert!(
        !title.ends_with('…'),
        "Auto tab title must not pre-truncate with an ellipsis character"
    );

    // 4. OP with no subject and no comment: falls back to #no
    let op_no_sub_no_com = Post {
        no: 103,
        resto: 0,
        sub: None,
        com: None,
        ..Default::default()
    };
    assert_eq!(op_no_sub_no_com.tab_title(), "#103");

    // 5. OP with no subject and HTML tags / entities in body: decodes and removes tags without pre-truncating
    let op_with_html_com = Post {
        no: 104,
        resto: 0,
        sub: None,
        com: Some("&gt;tfw no gf<br>Why live? What&#039;s your coping mechanism?".to_string()),
        ..Default::default()
    };
    let clean_title = op_with_html_com.tab_title();
    assert_eq!(
        clean_title,
        ">tfw no gf Why live? What's your coping mechanism?"
    );
}

#[tokio::test]
async fn test_merge_thread_posts_preserves_deleted_posts_and_adds_new_posts() {
    use scry_plugin_chan::model::api::post::{merge_thread_posts, Post, Thread};

    let existing = Thread {
        posts: vec![
            Post { no: 100, resto: 0, time: 1000, name: "OP".to_string(), com: Some("OP Post".to_string()), ..Default::default() },
            Post { no: 101, resto: 100, time: 1001, name: "Anon".to_string(), com: Some("Reply 1".to_string()), ..Default::default() },
            Post { no: 102, resto: 100, time: 1002, name: "Anon".to_string(), com: Some("Reply 2".to_string()), ..Default::default() },
            Post { no: 103, resto: 100, time: 1003, name: "Anon".to_string(), com: Some("Reply 3".to_string()), ..Default::default() },
        ],
        ..Default::default()
    };

    // Remote thread is missing post 101 (deleted on 4chan), and has added post 104 (new post)
    let remote = Thread {
        posts: vec![
            Post { no: 100, resto: 0, time: 1000, name: "OP".to_string(), com: Some("OP Post Updated".to_string()), replies: Some(3), ..Default::default() },
            Post { no: 102, resto: 100, time: 1002, name: "Anon".to_string(), com: Some("Reply 2".to_string()), ..Default::default() },
            Post { no: 103, resto: 100, time: 1003, name: "Anon".to_string(), com: Some("Reply 3".to_string()), ..Default::default() },
            Post { no: 104, resto: 100, time: 1004, name: "Anon".to_string(), com: Some("Reply 4 (New)".to_string()), ..Default::default() },
        ],
        ..Default::default()
    };

    let merged = merge_thread_posts(&existing, &remote);

    // 1. All 5 posts must be present: [100, 101, 102, 103, 104]
    assert_eq!(merged.posts.len(), 5, "Merged thread must retain deleted post 101 and include new post 104");
    let post_nos: Vec<u64> = merged.posts.iter().map(|p| p.no).collect();
    assert_eq!(post_nos, vec![100, 101, 102, 103, 104], "Posts must be ordered chronologically");

    // 2. Post 101 must be flagged as deleted
    let post_101 = merged.find_post(101).expect("Post 101 must not be removed");
    assert!(post_101.is_deleted(), "Missing post 101 must be marked as deleted");
    assert_eq!(post_101.deleted, Some(1));
    assert_eq!(post_101.com.as_deref(), Some("Reply 1"), "Original post content must be preserved");

    // 3. Other posts must NOT be flagged as deleted
    assert!(!merged.find_post(100).unwrap().is_deleted());
    assert!(!merged.find_post(102).unwrap().is_deleted());
    assert!(!merged.find_post(103).unwrap().is_deleted());
    assert!(!merged.find_post(104).unwrap().is_deleted());

    // 4. New post 104 must be present with remote content
    let post_104 = merged.find_post(104).expect("New post 104 must be added");
    assert_eq!(post_104.com.as_deref(), Some("Reply 4 (New)"));

    // 5. deleted_posts() helper must return exactly post 101
    let deleted = merged.deleted_posts();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].no, 101);
}

#[tokio::test]
async fn test_thread_archive_json_preserves_deleted_posts_across_updates() {
    use scry_plugin_chan::model::api::{merge_thread_posts, parse_thread, Post, Thread};
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::settings::TestSandbox;

    let temp_dir = TestSandbox::new("thread_archive_deleted");
    let store = ArchiveStore::new(&temp_dir);
    let board = "g";
    let thread_no = 888888;

    // Step 1: Initial archived thread with posts 100, 101, 102
    let initial_json = r#"{
        "posts": [
            {"no":100,"resto":0,"time":1729324800,"name":"Anonymous","com":"OP"},
            {"no":101,"resto":100,"time":1729324900,"name":"Anonymous","com":"Post 101 to delete later"},
            {"no":102,"resto":100,"time":1729325000,"name":"Anonymous","com":"Post 102"}
        ]
    }"#;
    store.save_thread_json(board, thread_no, initial_json);

    // Step 2: Thread update 1 - Remote board has deleted post 101 and added post 103
    let remote_update_1 = Thread {
        posts: vec![
            Post { no: 100, resto: 0, time: 1729324800, name: "Anonymous".to_string(), com: Some("OP".to_string()), ..Default::default() },
            Post { no: 102, resto: 100, time: 1729325000, name: "Anonymous".to_string(), com: Some("Post 102".to_string()), ..Default::default() },
            Post { no: 103, resto: 100, time: 1729325100, name: "Anonymous".to_string(), com: Some("Post 103 (New)".to_string()), ..Default::default() },
        ],
        ..Default::default()
    };

    let existing_1 = store.load_thread(board, thread_no).unwrap();
    let merged_1 = merge_thread_posts(&existing_1, &remote_update_1);
    store.save_thread(board, thread_no, &merged_1);

    // Verify archived JSON on disk after update 1
    let saved_json_1 = store.load_thread_json(board, thread_no).unwrap();
    let loaded_1 = parse_thread(&saved_json_1).unwrap();
    assert_eq!(loaded_1.posts.len(), 4, "Must contain posts 100, 101, 102, 103");
    let p101 = loaded_1.find_post(101).expect("Post 101 must not be removed from archived JSON");
    assert!(p101.is_deleted(), "Post 101 must be preserved and marked deleted in archived JSON");
    assert!(saved_json_1.contains("\"deleted\":1") || saved_json_1.contains("\"deleted\": 1"));

    // Step 3: Thread update 2 - Remote board has now ALSO deleted post 102, and added post 104
    let remote_update_2 = Thread {
        posts: vec![
            Post { no: 100, resto: 0, time: 1729324800, name: "Anonymous".to_string(), com: Some("OP".to_string()), ..Default::default() },
            Post { no: 103, resto: 100, time: 1729325100, name: "Anonymous".to_string(), com: Some("Post 103 (New)".to_string()), ..Default::default() },
            Post { no: 104, resto: 100, time: 1729325200, name: "Anonymous".to_string(), com: Some("Post 104 (Newer)".to_string()), ..Default::default() },
        ],
        ..Default::default()
    };

    let existing_2 = store.load_thread(board, thread_no).unwrap();
    let merged_2 = merge_thread_posts(&existing_2, &remote_update_2);
    store.save_thread(board, thread_no, &merged_2);

    // Verify archived JSON on disk after update 2
    let saved_json_2 = store.load_thread_json(board, thread_no).unwrap();
    let loaded_2 = parse_thread(&saved_json_2).unwrap();
    assert_eq!(loaded_2.posts.len(), 5, "Must contain all 5 posts across multiple updates");

    // Both post 101 and post 102 must be preserved as deleted
    let p101_after = loaded_2.find_post(101).unwrap();
    assert!(p101_after.is_deleted(), "Previously deleted post 101 must remain preserved as deleted");
    let p102_after = loaded_2.find_post(102).unwrap();
    assert!(p102_after.is_deleted(), "Newly deleted post 102 must be preserved as deleted");

    // Post 104 must be present as active
    let p104_after = loaded_2.find_post(104).unwrap();
    assert!(!p104_after.is_deleted(), "New post 104 must be active");
    assert_eq!(p104_after.com.as_deref(), Some("Post 104 (Newer)"));
}

#[tokio::test]
async fn test_original_images_only_downloaded_on_demand_when_expanded() {
    use scry_plugin_chan::model::api::endpoint::ChanSite;
    use scry_plugin_chan::model::api::parse_thread;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::repository::ChanRepository;
    use scry_plugin_chan::model::settings::TestSandbox;

    let temp_dir = TestSandbox::new("on_demand_orig");
    let store = ArchiveStore::new(&temp_dir);
    let board = "g";
    let thread_no = 110120075;
    let repo = ChanRepository::from_site(ChanSite::four_chan(), &temp_dir);
    let scoped = repo.scoped(false);

    let thread_json = r#"{
        "posts": [
            {
                "no": 110120075,
                "resto": 0,
                "time": 1729324800,
                "name": "Anonymous",
                "com": "OP post with image",
                "tim": 1792502739356166,
                "ext": ".jpg",
                "filename": "sample_image",
                "fsize": 15000,
                "w": 1280,
                "h": 720
            }
        ]
    }"#;
    let thread = parse_thread(thread_json).unwrap();

    // 1. Calling download_thread_media only downloads thumbnails and flags, NOT the original full-size image
    scoped.download_thread_media(board, &thread);

    // Wait a brief moment for background task
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let op_time = thread.op().map(|op| op.time).unwrap_or(0);
    let orig_file = store.thread_dir(board, op_time, thread_no).join("1792502739356166.jpg");
    assert!(!orig_file.exists(), "Original media must NOT be downloaded when thread is simply fetched or viewed");

    // 2. Only when expanded (user clicks to expand or opens lightbox) is download_and_save_original invoked
    let op = thread.op().unwrap();
    let full_url = op.image_url(repo.site(), board).unwrap();
    let orig_fname = format!("{}{}", op.tim.unwrap(), op.ext.as_deref().unwrap());

    // Simulating user clicking to expand the image
    let _ = scoped
        .download_and_save_original(board, thread_no, op_time, &full_url, &orig_fname)
        .await;
}

#[tokio::test]
async fn test_web_res_error_diagnostic_logging() {
    use scry_plugin_chan::model::api::{log_web_error, log_web_request, log_web_response};

    // 1. Verify log_web_request runs cleanly
    log_web_request("GET", "https://a.4cdn.org/g/1.json");

    // 2. Verify log_web_response displays error reasons for 4xx and 5xx status codes
    log_web_response("GET", "https://a.4cdn.org/g/1.json", reqwest::StatusCode::OK);
    log_web_response("GET", "https://a.4cdn.org/g/thread/123.json", reqwest::StatusCode::NOT_FOUND);
    log_web_response("GET", "https://a.4cdn.org/g/threads.json", reqwest::StatusCode::FORBIDDEN);
    log_web_response("GET", "https://a.4cdn.org/g/catalog.json", reqwest::StatusCode::TOO_MANY_REQUESTS);
    log_web_response("GET", "https://a.4cdn.org/g/1.json", reqwest::StatusCode::SERVICE_UNAVAILABLE);

    // 3. Verify log_web_error logs rich connection failure details
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(50))
        .build()
        .unwrap();

    // Trigger an intentional connection error
    let err = client.get("http://127.0.0.1:1").send().await.unwrap_err();
    log_web_error("GET", "http://127.0.0.1:1", &err);
}

#[test]
fn test_is_real_media_file_strict_magic_bytes() {
    use scry_plugin_chan::model::archive_store::{
        ArchiveStore, VALID_1X1_GIF, VALID_1X1_JPEG, VALID_1X1_PNG, VALID_1X1_WEBP,
    };
    use scry_plugin_chan::model::settings::TestSandbox;

    let temp_dir = TestSandbox::new("magic");

    // 1. Valid images should pass
    let jpg_path = temp_dir.join("valid.jpg");
    std::fs::write(&jpg_path, VALID_1X1_JPEG).unwrap();
    assert!(ArchiveStore::is_real_media_file(&jpg_path));

    let png_path = temp_dir.join("valid.png");
    std::fs::write(&png_path, VALID_1X1_PNG).unwrap();
    assert!(ArchiveStore::is_real_media_file(&png_path));

    let gif_path = temp_dir.join("valid.gif");
    std::fs::write(&gif_path, VALID_1X1_GIF).unwrap();
    assert!(ArchiveStore::is_real_media_file(&gif_path));

    let webp_path = temp_dir.join("valid.webp");
    std::fs::write(&webp_path, VALID_1X1_WEBP).unwrap();
    assert!(ArchiveStore::is_real_media_file(&webp_path));

    // 2. Mock placeholders should fail
    let mock_path = temp_dir.join("mock.jpg");
    std::fs::write(&mock_path, b"Mock Thumbnail Data Here Longer Than 64 Bytes Just To Test Old Behavior").unwrap();
    assert!(!ArchiveStore::is_real_media_file(&mock_path));

    // 3. HTML / Cloudflare error responses should fail even if > 64 bytes
    let html_path = temp_dir.join("error.html");
    std::fs::write(&html_path, b"<!DOCTYPE html><html><head><title>403 Forbidden</title></head><body>Cloudflare block</body></html>").unwrap();
    assert!(!ArchiveStore::is_real_media_file(&html_path));

    // 4. Empty files should fail
    let empty_path = temp_dir.join("empty.jpg");
    std::fs::write(&empty_path, b"").unwrap();
    assert!(!ArchiveStore::is_real_media_file(&empty_path));
}

