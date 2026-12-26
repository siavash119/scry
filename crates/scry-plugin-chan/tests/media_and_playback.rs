
#[cfg(unix)]
static EPHEMERAL_PLAYER_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

mod expanded_media_residency {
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
fn test_unarchive_to_rolling_keeps_expanded_original_media_peekable() {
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
fn test_rolling_thread_original_peekable_without_warm_thread_dirs_cache() {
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
fn test_ephemeral_expanded_original_survives_scroll_offscreen_and_return() {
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

}


#[cfg(unix)]
mod private_tab_video {
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use scry_core::{
    KeyModifiers, NavAction, ShellSettings, ShellTabKind, Size2D, TabModifyOp, WindowGeometry,
};
use scry_plugin_chan::core::PostStreamMessage;
use scry_plugin_chan::model::command::ChanCommand;
use scry_plugin_chan::model::settings::{SettingsMessage, TestSandbox};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanCore, Message};
use scry_runtime::{
    MediaStore, PluginRoute, PluginUpdateContext, RuntimeRouter, RuntimeWindowId, ShellProfile,
    ShellWorkspace,
};

fn spawn_local_video_server() -> (String, usize) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test server");
    let addr = listener.local_addr().expect("local addr");
    let thread_json = r#"{"posts":[{"no":700,"resto":0,"time":1729324800,"name":"Anonymous","com":"Private video test","filename":"clip","ext":".webm","w":640,"h":360,"tn_w":125,"tn_h":70,"tim":1792502739356701,"fsize":4096}]}"#;
    let webm_bytes: Vec<u8> =
        b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01\x42\xF7\x81\x01\x42\xF2\x81\x04\x42\xF3\x81\x08\x42\x82\x84webmMockWebmPayloadBytes"
            .to_vec();
    let expected_len = webm_bytes.len();

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut req_buf = [0u8; 2048];
            let n = stream.read(&mut req_buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&req_buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ctype, body): (&str, &[u8]) = if path.ends_with(".json") {
                ("application/json", thread_json.as_bytes())
            } else if path.ends_with(".webm") {
                ("video/webm", &webm_bytes)
            } else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            };
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(body);
        }
    });

    (format!("http://{addr}"), expected_len)
}

fn count_files_recursive(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += count_files_recursive(&p);
        } else {
            total += 1;
        }
    }
    total
}

fn wait_for_player_log_lines(log_file: &Path, expected_count: usize) -> Vec<String> {
    for _ in 0..50 {
        let content = std::fs::read_to_string(log_file).unwrap_or_default();
        let lines: Vec<String> = content
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if lines.len() >= expected_count {
            return lines;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::fs::read_to_string(log_file)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

#[tokio::test]
async fn test_open_video_in_private_tab_stages_ephemeral_media_and_purges_on_close() {
    let _ephemeral_guard = super::EPHEMERAL_PLAYER_TEST_LOCK.lock().await;
    let sandbox = TestSandbox::new("private_tab_video_e2e");
    let bin_dir = sandbox.path().join("mock_bin");
    let xdg_runtime_dir = sandbox.path().join("xdg_runtime");
    std::fs::create_dir_all(&bin_dir).expect("create mock_bin");
    std::fs::create_dir_all(&xdg_runtime_dir).expect("create xdg_runtime");

    let log_file = sandbox.path().join("player_invocations.log");
    let xdg_open_path = bin_dir.join("xdg-open");
    let script = format!(
        "#!/bin/sh\nif [ -f \"$1\" ]; then\n  printf 'FILE:%s:%s\\n' \"$1\" \"$(wc -c < \"$1\" | tr -d ' ')\" >> \"{}\"\nelse\n  printf 'ARG:%s\\n' \"$1\" >> \"{}\"\nfi\n",
        log_file.display(),
        log_file.display(),
    );
    std::fs::write(&xdg_open_path, script).expect("write mock xdg-open");
    let mut perms = std::fs::metadata(&xdg_open_path)
        .expect("meta")
        .permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&xdg_open_path, perms).expect("chmod +x");

    let orig_path = std::env::var("PATH").unwrap_or_default();
    unsafe {
        std::env::set_var("PATH", format!("{}:{orig_path}", bin_dir.display()));
        std::env::set_var("XDG_RUNTIME_DIR", &xdg_runtime_dir);
    }

    let (base_url, expected_webm_len) = spawn_local_video_server();
    let mut profile = ShellProfile::sandboxed("scry-chan-priv-video", "scry-chan", true, &sandbox);
    profile.is_sandboxed = false;
    let archive_data_dir = profile.data_dir.clone();

    let shell_settings = ShellSettings::default();
    let mut router = RuntimeRouter::new().with_plugin(ChanCore::new_plugin());
    let _ = router.init_all(&profile, &shell_settings);

    let win_id = RuntimeWindowId::unique();
    let mut workspace = ShellWorkspace::new();
    let fx = workspace.open_window(
        win_id,
        router.default_tree(true),
        WindowGeometry {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        },
        false,
    );
    let mut media = MediaStore::new();
    let _ = router.reconcile(
        &workspace,
        &fx,
        KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );

    async fn pump(
        win: RuntimeWindowId,
        router: &mut RuntimeRouter,
        ws: &mut ShellWorkspace,
        media: &mut MediaStore,
        initial: scry_runtime::PluginOutcome<PluginRoute, scry_runtime::RouterMessage>,
    ) {
        let mut queue = vec![initial];
        while let Some(out) = queue.pop() {
            let msgs = out.tasks.collect_all().await;
            for rmsg in msgs {
                let active_tab = ws.window(win).and_then(|w| w.active_tab_id());
                let is_private = ws
                    .window(win)
                    .is_some_and(|w| w.tab_tree().is_private_context(active_tab));
                let ctx = PluginUpdateContext {
                    active_tab,
                    is_private,
                    current_window: Some(win),
                    window_size: Size2D::new(1280.0, 840.0),
                    modifiers: KeyModifiers::EMPTY,
                    ..Default::default()
                };
                queue.push(router.update_plugin(ws, ctx, media, rmsg));
            }
        }
    }

    let mk_ctx = |ws: &ShellWorkspace| {
        let active_tab = ws.window(win_id).and_then(|w| w.active_tab_id());
        let is_private = ws
            .window(win_id)
            .is_some_and(|w| w.tab_tree().is_private_context(active_tab));
        PluginUpdateContext {
            active_tab,
            is_private,
            current_window: Some(win_id),
            window_size: Size2D::new(1280.0, 840.0),
            modifiers: KeyModifiers::EMPTY,
            ..Default::default()
        }
    };

    for msg in [
        SettingsMessage::SiteApiBaseChanged(base_url.clone()),
        SettingsMessage::SiteImageBaseChanged(base_url),
        SettingsMessage::SaveSiteConfig,
    ] {
        let ctx = mk_ctx(&workspace);
        let out = router.send_plugin_message::<ChanCore>(
            &workspace,
            ctx,
            &mut media,
            CHAN_PLUGIN_ID,
            Message::Settings(msg),
        );
        pump(win_id, &mut router, &mut workspace, &mut media, out).await;
    }

    let route = match router
        .parse_url("/wsg/thread/700", None, true, &shell_settings, false)
        .expect("parse thread url")
        .0
    {
        NavAction::OpenNew { route, .. } | NavAction::FocusOrOpen { route, .. } => route,
        other => panic!("unexpected nav action: {other:?}"),
    };

    let priv_fx = workspace.modify_tab(
        win_id,
        TabModifyOp::AddTab {
            parent_id: None,
            title: "/wsg/ - #700".to_string(),
            kind: ShellTabKind::View(route),
            force_private: true,
            select: true,
        },
    );
    let priv_tab_id = workspace
        .window(win_id)
        .and_then(|w| w.active_tab_id())
        .expect("private tab selected");
    assert!(
        workspace
            .window(win_id)
            .is_some_and(|w| w.tab_tree().is_private_context(Some(priv_tab_id))),
        "tab must be in PrivateTab context"
    );

    for (_, out) in router.reconcile(
        &workspace,
        &priv_fx,
        KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    ) {
        pump(win_id, &mut router, &mut workspace, &mut media, out).await;
    }

    // Exercise all 4 video/external-media player entrypoints in a PrivateTab:
    // 1. Left-click thumbnail (`PostStreamMessage::ToggleExpandMedia`)
    // 2. `e` keybind (`ChanCommand::ToggleInlineExpand`)
    // 3. Gallery click / right-click external open (`PostStreamMessage::OpenMediaExternal`)
    // 4. `i` keybind (`ChanCommand::OpenImageExternal`)
    let entrypoints = [
        Message::PostStream(PostStreamMessage::ToggleExpandMedia(vec![700])),
        Message::CommandTriggered(ChanCommand::ToggleInlineExpand),
        Message::PostStream(PostStreamMessage::OpenMediaExternal(700)),
        Message::CommandTriggered(ChanCommand::OpenImageExternal),
    ];

    for (idx, msg) in entrypoints.into_iter().enumerate() {
        let ctx = mk_ctx(&workspace);
        let out =
            router.send_plugin_message::<ChanCore>(&workspace, ctx, &mut media, CHAN_PLUGIN_ID, msg);
        pump(win_id, &mut router, &mut workspace, &mut media, out).await;
        let lines = wait_for_player_log_lines(&log_file, idx + 1);
        assert_eq!(
            lines.len(),
            idx + 1,
            "entrypoint #{idx} in PrivateTab did not launch external media player; lines={lines:?}"
        );
    }

    let lines = wait_for_player_log_lines(&log_file, 4);
    let mut staged_paths: Vec<PathBuf> = Vec::new();
    for line in &lines {
        let rest = line
            .strip_prefix("FILE:")
            .unwrap_or_else(|| panic!("expected FILE:<path>:<size>, got {line}"));
        let (path_str, size_str) = rest
            .rsplit_once(':')
            .unwrap_or_else(|| panic!("expected size suffix in {line}"));
        assert_eq!(
            size_str.parse::<usize>().expect("byte size"),
            expected_webm_len,
            "staged .webm byte count mismatch"
        );
        let staged_path = PathBuf::from(path_str);
        assert!(
            staged_path.starts_with(&xdg_runtime_dir),
            "staged file {staged_path:?} must reside inside XDG_RUNTIME_DIR {xdg_runtime_dir:?}"
        );
        assert!(staged_path.is_file(), "staged file must exist before close");

        let file_name = staged_path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("utf8 filename");
        assert!(
            file_name.ends_with(".webm"),
            "staged file {file_name} must preserve .webm extension for OS MIME dispatch"
        );
        assert!(
            file_name
                .strip_prefix("media_")
                .and_then(|s| s.strip_suffix(".webm"))
                .is_some_and(|hex| hex.len() == 16 && hex.chars().all(|c| c.is_ascii_hexdigit())),
            "staged filename {file_name} must be opaque media_<16-hex>.webm without post metadata"
        );
        for leaked_token in ["wsg", "clip", "1792502739356701"] {
            assert!(
                !file_name.contains(leaked_token),
                "staged filename {file_name} leaked private post metadata '{leaked_token}'"
            );
        }

        let file_mode = std::fs::metadata(&staged_path)
            .expect("staged file metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            file_mode, 0o600,
            "staged ephemeral file must be owner-only 0600, got {file_mode:o}"
        );
        let dir_mode = std::fs::metadata(staged_path.parent().expect("parent dir"))
            .expect("staged dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            dir_mode, 0o700,
            "staged ephemeral directory must be owner-only 0700, got {dir_mode:o}"
        );

        staged_paths.push(staged_path);
    }

    // Zero ArchiveStore disk persistence for PrivateTab video playback
    let archive_threads_dir = archive_data_dir.join("wsg");
    assert_eq!(
        count_files_recursive(&archive_threads_dir),
        0,
        "PrivateTab video playback must write zero files into ArchiveStore"
    );

    // Closing the window containing the sole PrivateTab triggers `all_private_closed` ->
    // `MediaStore::clear_private()`, immediately unlinking all staged ephemeral video files
    // and removing the staging directory.
    let close_fx = workspace.close_window(win_id);
    assert!(
        close_fx.all_private_closed,
        "closing the window with the sole PrivateTab must emit all_private_closed"
    );
    let _ = router.reconcile(
        &workspace,
        &close_fx,
        KeyModifiers::EMPTY,
        &mut media,
        &shell_settings,
        true,
    );

    for staged_path in &staged_paths {
        assert!(
            !staged_path.exists(),
            "staged ephemeral file {staged_path:?} must be unlinked on AllPrivateClosed"
        );
    }
    assert_eq!(
        count_files_recursive(&xdg_runtime_dir),
        0,
        "XDG_RUNTIME_DIR must contain zero leftover staged files after AllPrivateClosed"
    );
}

}


mod soundpost_playback {
use scry_core::TestSandbox;
use scry_plugin_chan::model::repository::ScopedChanRepo;
use scry_runtime::{
    ExternalMediaPlayer, purge_ephemeral_player_files, stage_ephemeral_media_file,
    verify_audio_payload,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn valid_id3_mp3_bytes() -> Vec<u8> {
    let mut v = b"ID3\x03\x00\x00\x00\x00\x00\x00".to_vec();
    v.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00]);
    v
}

fn spawn_loopback_audio_server(
    handler: impl Fn(&str) -> (u16, Vec<(String, String)>, Vec<u8>) + Send + Sync + 'static,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let seen_requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_clone = Arc::clone(&seen_requests);
    let handler = Arc::new(handler);

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
            if let Ok(mut g) = seen_clone.lock() {
                g.push(req_text.clone());
            }
            let path = req_text
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, headers, body) = handler(path);
            let reason = match status {
                200 => "OK",
                302 => "Found",
                404 => "Not Found",
                _ => "Error",
            };
            let mut resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                body.len()
            );
            for (k, v) in headers {
                resp.push_str(&format!("{k}: {v}\r\n"));
            }
            resp.push_str("\r\n");
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });

    (format!("127.0.0.1:{}", addr.port()), seen_requests)
}

#[test]
fn verify_audio_payload_accepts_real_audio_magic_and_rejects_html_and_garbage() {
    assert_eq!(verify_audio_payload(&valid_id3_mp3_bytes()), Ok("mp3"));
    assert_eq!(verify_audio_payload(&[0xFF, 0xFB, 0x90, 0x64]), Ok("mp3"));
    assert_eq!(verify_audio_payload(b"OggS\x00\x02\x00\x00"), Ok("ogg"));
    assert_eq!(verify_audio_payload(b"fLaC\x00\x00\x00\x22"), Ok("flac"));
    assert_eq!(
        verify_audio_payload(b"RIFF\x24\x00\x00\x00WAVEfmt "),
        Ok("wav")
    );
    assert_eq!(
        verify_audio_payload(b"\x00\x00\x00\x18ftypM4A \x00\x00\x00\x00"),
        Ok("m4a")
    );
    assert_eq!(
        verify_audio_payload(&[0x1A, 0x45, 0xDF, 0xA3, 0x01]),
        Ok("webm")
    );

    assert!(verify_audio_payload(b"").is_err());
    assert!(verify_audio_payload(b"<!DOCTYPE html><html>403</html>").is_err());
    assert!(verify_audio_payload(b"\x7fELF\x02\x01\x01\x00").is_err());
    assert!(verify_audio_payload(b"plain text not audio").is_err());
}

#[tokio::test]
async fn soundpost_loopback_fetch_enforces_size_cap_magic_bytes_redirects_and_cookie_isolation() {
    let mp3 = valid_id3_mp3_bytes();
    let mp3_for_srv = mp3.clone();
    let (authority, seen) = spawn_loopback_audio_server(move |path| match path {
        "/ok.mp3" => (200, vec![], mp3_for_srv.clone()),
        "/huge.mp3" => (200, vec![], vec![b'I'; 4096]),
        "/html.mp3" => (200, vec![], b"<html>blocked</html>".to_vec()),
        "/hop1.mp3" => (
            302,
            vec![("Location".to_string(), "/hop2.mp3".to_string())],
            vec![],
        ),
        "/hop2.mp3" => (
            302,
            vec![("Location".to_string(), "/ok.mp3".to_string())],
            vec![],
        ),
        "/loop.mp3" => (
            302,
            vec![("Location".to_string(), "/loop.mp3".to_string())],
            vec![],
        ),
        "/evil_redir.mp3" => (
            302,
            vec![(
                "Location".to_string(),
                "https://evil.untrusted.example/track.mp3".to_string(),
            )],
            vec![],
        ),
        _ => (404, vec![], b"not found".to_vec()),
    });

    let trusted = vec![authority.clone()];

    // 1. Valid MP3 downloads cleanly without Cookie header
    let (bytes, ext) = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/ok.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect("valid loopback mp3");
    assert_eq!(ext, "mp3");
    assert_eq!(bytes, mp3);
    {
        let reqs = seen.lock().expect("lock seen");
        assert!(
            reqs.iter()
                .all(|r| !r.to_ascii_lowercase().contains("\ncookie:")),
            "Soundpost fetcher must NEVER send Cookie headers"
        );
    }

    // 2. Oversized payload rejected before/during streaming
    let huge_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/huge.mp3"),
        &trusted,
        1024,
        true,
    )
    .await
    .expect_err("oversized payload must be rejected");
    assert!(huge_err.contains("safety limit"), "got: {huge_err}");

    // 3. HTML masquerading as MP3 rejected
    let html_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/html.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect_err("HTML payload must be rejected");
    assert!(html_err.contains("HTML"), "got: {html_err}");

    // 4. Valid 2-hop redirect on allowlisted host succeeds
    let (redir_bytes, redir_ext) = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/hop1.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect("2-hop allowlisted redirect should succeed");
    assert_eq!(redir_ext, "mp3");
    assert_eq!(redir_bytes, mp3);

    // 5. Redirect loop exceeding 3 hops rejected
    let loop_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/loop.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect_err("redirect loop must be rejected");
    assert!(loop_err.contains("redirects"), "got: {loop_err}");

    // 6. Redirect to untrusted host blocked
    let evil_err = ScopedChanRepo::fetch_verified_soundpost_audio(
        &format!("http://{authority}/evil_redir.mp3"),
        &trusted,
        1024 * 1024,
        true,
    )
    .await
    .expect_err("redirect to untrusted host must be blocked");
    assert!(
        evil_err.contains("evil.untrusted.example"),
        "got: {evil_err}"
    );
}

#[cfg(unix)]
#[test]
fn external_media_player_play_with_audio_passes_mpv_flags_and_rejects_non_mpv_and_purges() {
    use std::os::unix::fs::PermissionsExt;
    let _ephemeral_guard = super::EPHEMERAL_PLAYER_TEST_LOCK.blocking_lock();

    let sandbox = TestSandbox::new("soundpost_mpv_player");
    let log_path = sandbox.join("mock_mpv_args.txt");
    let mock_script = sandbox.join("mock_mpv.sh");
    std::fs::write(
        &mock_script,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\n", log_path.display()),
    )
    .expect("write mock mpv");
    std::fs::set_permissions(&mock_script, std::fs::Permissions::from_mode(0o700))
        .expect("chmod 0700");

    let player = ExternalMediaPlayer::with_command(mock_script.to_string_lossy().to_string());
    let staged_audio: PathBuf =
        stage_ephemeral_media_file(&valid_id3_mp3_bytes(), Some("mp3"), true)
            .expect("stage audio");
    assert!(staged_audio.exists());
    let mode = std::fs::metadata(&staged_audio)
        .expect("stat staged audio")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "staged companion audio must be 0600");

    let img_path = sandbox.join("547685883.jpg");
    std::fs::write(&img_path, b"\xFF\xD8\xFF\xE0").expect("write dummy jpg");
    player
        .play_with_audio(
            &img_path.to_string_lossy(),
            &staged_audio.to_string_lossy(),
            true,
            true,
        )
        .expect("image soundpost launch");
    let img_args = std::fs::read_to_string(&log_path).expect("read image args");
    assert!(img_args.contains(&format!("--audio-file={}", staged_audio.display())));
    assert!(img_args.contains("--loop-file=inf"));
    assert!(img_args.contains("--image-display-duration=inf"));
    assert!(img_args.contains(&img_path.to_string_lossy().to_string()));

    let vid_path = sandbox.join("547686028.webm");
    std::fs::write(&vid_path, [0x1A, 0x45, 0xDF, 0xA3]).expect("write dummy webm");
    player
        .play_with_audio(
            &vid_path.to_string_lossy(),
            &staged_audio.to_string_lossy(),
            false,
            true,
        )
        .expect("video soundpost launch");
    let vid_args = std::fs::read_to_string(&log_path).expect("read video args");
    assert!(vid_args.contains(&format!("--audio-file={}", staged_audio.display())));
    assert!(vid_args.contains("--loop-file=inf"));
    assert!(
        !vid_args.contains("--image-display-duration=inf"),
        "video soundpost must not pass --image-display-duration=inf"
    );

    // Non-mpv configured player returns actionable error
    let vlc_player = ExternalMediaPlayer::with_command("vlc --fullscreen");
    let vlc_err = vlc_player
        .play_with_audio(
            &vid_path.to_string_lossy(),
            &staged_audio.to_string_lossy(),
            false,
            true,
        )
        .expect_err("non-mpv player must return error");
    assert!(vlc_err.contains("mpv"), "got: {vlc_err}");

    // Ephemeral purge removes staged companion audio cleanly
    purge_ephemeral_player_files();
    assert!(
        !staged_audio.exists(),
        "purge_ephemeral_player_files must delete staged companion audio"
    );
}

}
