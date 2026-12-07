#![cfg(unix)]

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
