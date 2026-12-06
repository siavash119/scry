//! Phase 1 red-capable feedback loop for:
//! "chan: sometimes (maybe on thread refresh?) original media gets replaced back with
//! the thumbnail (but stretched to original image resolution)"

use scry_core::{
    EphemeralMediaRole, MediaKey, MediaResidencyConfig, MediaResidencyPolicy, RetentionPolicy,
    TestSandbox,
};
use scry_plugin_chan::model::api::post::{Post, Thread};
use scry_plugin_chan::model::archive_store::ArchiveStore;
use scry_runtime::MediaStore;

fn make_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut img = image::RgbImage::new(width, height);
    for px in img.pixels_mut() {
        *px = image::Rgb(rgb);
    }
    let mut out = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut out);
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .expect("encode png");
    out
}

fn make_op(thread_no: u64, tim: u64, time: u64) -> Post {
    Post {
        no: thread_no,
        resto: 0,
        time,
        name: "Anonymous".to_string(),
        com: Some(format!("OP #{thread_no}")),
        tim: Some(tim),
        filename: Some(format!("img_{tim}")),
        ext: Some(".png".to_string()),
        w: Some(800),
        h: Some(600),
        tn_w: Some(125),
        tn_h: Some(94),
        fsize: Some(42_000),
        ..Default::default()
    }
}

#[test]
fn phase1_scenario1_unarchive_to_rolling_keeps_expanded_original_media_peekable() {
    let sb = TestSandbox::new("phase1_s1_unarchive");
    let store = ArchiveStore::new(sb.join("archive"))
        .with_rolling_cache_dir(Some(sb.join("rolling_cache")));
    let op_tim = 1_710_000_000_000u64;
    let op_time = 1_710_000_000u64;
    let op = make_op(1000, op_tim, op_time);
    let thread = Thread::new(vec![op.clone()]);

    store.save_thread("g", 1000, &thread).expect("save perm");
    let dir = store.find_permanent_thread_dir("g", 1000).expect("perm dir");
    std::fs::create_dir_all(dir.join("thumbnails")).unwrap();
    let tpath = dir.join("thumbnails").join(format!("{op_tim}s.jpg"));
    let opath = dir.join(format!("{op_tim}.png"));
    std::fs::write(&tpath, make_png(125, 94, [220, 20, 20])).unwrap();
    std::fs::write(&opath, make_png(800, 600, [20, 220, 20])).unwrap();
    store.record_validated_media_path(&tpath);
    store.record_validated_media_path(&opath);

    let orig_ref = op.thread_original_ref_at("g", 1000, 0);
    assert!(store.peek_media_ref(&orig_ref).is_some(), "pre-unarchive orig must be Some");

    // Demote to rolling cache
    store
        .unarchive_thread("g", 1000, RetentionPolicy::RollingWithArchived)
        .expect("unarchive");

    let after = store.peek_media_ref(&orig_ref);
    assert!(
        after.is_some(),
        "RED [Scenario 1]: after unarchive_thread to rolling_cache, peek_media_ref(ThreadOriginal) returned None (CardMedia falls back to stretched thumbnail!)"
    );
}

#[test]
fn phase1_scenario2_rolling_thread_original_peekable_without_warm_thread_dirs_cache() {
    let sb = TestSandbox::new("phase1_s2_rolling_cold_peek");
    let arch_dir = sb.join("archive");
    let roll_dir = sb.join("rolling_cache");
    let store1 = ArchiveStore::new(arch_dir.clone()).with_rolling_cache_dir(Some(roll_dir.clone()));

    let op_tim = 1_710_000_000_000u64;
    let op_time = 1_710_000_000u64;
    let op = make_op(2000, op_tim, op_time);
    let thread = Thread::new(vec![op.clone()]);

    store1
        .save_thread_to_rolling_cache("g", 2000, &thread)
        .expect("save rolling");
    let dir = store1.find_rolling_thread_dir("g", 2000).expect("rolling dir");
    std::fs::create_dir_all(dir.join("thumbnails")).unwrap();
    let opath = dir.join(format!("{op_tim}.png"));
    std::fs::write(&opath, make_png(800, 600, [20, 220, 20])).unwrap();

    // Simulate a fresh/rebuilt ArchiveStore (e.g. after settings change / rebuild_repo_storage)
    // where thread_dirs cache doesn't yet have the thread, but the original file is recorded/exists in rolling_cache!
    let store2 = ArchiveStore::new(arch_dir).with_rolling_cache_dir(Some(roll_dir));
    store2.record_validated_media_path(&opath);

    let orig_ref = op.thread_original_ref_at("g", 2000, 0);
    let hit = store2.peek_media_ref(&orig_ref);
    assert!(
        hit.is_some(),
        "RED [Scenario 2]: peek_media_ref(ThreadOriginal) missed rolling_cache original when thread_dirs wasn't populated (CardMedia falls back to stretched thumbnail!)"
    );
}

#[test]
fn phase1_scenario3_ephemeral_expanded_original_survives_scroll_offscreen_and_return() {
    let store = MediaStore::new();
    store.set_residency_config(MediaResidencyConfig {
        policy: MediaResidencyPolicy::EvictOnCollapse,
        ..Default::default()
    });
    let orig_key = MediaKey::Ephemeral("ephem://g/1000/orig.png".to_string());
    let orig_bytes = make_png(800, 600, [20, 220, 20]);
    store.store_ephemeral_bytes(
        1,
        EphemeralMediaRole::FullOriginal,
        false,
        &orig_key,
        orig_bytes,
    );

    // Frame 1: expanded image visible on screen
    store.begin_surface_pass(1);
    store.mark_expanded_visible(Some(1), &orig_key, Some((800, 600)));
    store.finish_surface_pass(1);
    assert!(store.is_media_available(orig_key.clone()));

    // Frame 2: user scrolls down (expanded image is offscreen, still expanded in session)
    store.begin_surface_pass(1);
    store.finish_surface_pass(1);

    // Frame 3: user scrolls back up — image is STILL expanded in session!
    assert!(
        store.is_media_available(orig_key.clone()),
        "RED [Scenario 3]: EvictOnCollapse deleted Ephemeral FullOriginal bytes on scroll-offscreen, leaving expanded post permanently stuck on stretched thumbnail!"
    );
}
