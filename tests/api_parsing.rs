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
