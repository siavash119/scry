use std::process::Command;

use scry_core::TestSandbox;

#[test]
fn test_scry_binary_preserves_multi_plugin_profile_across_any_feature_combination() {
    let sandbox = TestSandbox::new("scry_feature_invariant_help");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_scry"));
    let out = sandbox
        .isolate_command(&mut cmd)
        .args(["--no-ipc", "--help"])
        .output()
        .expect("run scry --help");
    assert!(
        out.status.success(),
        "scry --help failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("scry"));
    assert!(stdout.contains("scry [OPTIONS] [URL...]"));
    assert!(
        !stdout.contains("scry <SUBCOMMAND>"),
        "scry must never mutate into standalone CLI grammar, got:\n{stdout}"
    );
    #[cfg(any(feature = "chan", feature = "x"))]
    assert!(
        stdout.contains("scry <PLUGIN_ID> <SUBCOMMAND> [ARGS...]"),
        "scry must format multi-plugin CLI grammar even when only a single plugin is enabled, got:\n{stdout}"
    );
}

#[cfg(all(target_os = "linux", feature = "chan", feature = "x"))]
#[test]
fn test_unified_import_cookies_cli_top_level_and_plugin_subcommands_browser_picker_file_and_raw() {
    use scry_core::CookieStore;
    use scry_runtime::{
        seed_sandbox_chromium_profile_with_timestamps, seed_sandbox_gecko_profile_with_timestamps,
    };

    let sandbox = TestSandbox::new("unified_import_cookies_cli");

    // Seed isolated HOME/.mozilla/firefox (`default-release` + `work`) and XDG_CONFIG_HOME/BraveSoftware/Brave-Browser
    // Note: TestSandbox::isolate_command maps HOME -> sandbox/home and XDG_CONFIG_HOME -> sandbox/xdg-config!
    let ff_root = sandbox.join("home/.mozilla/firefox");
    let ff_def = ff_root.join("1111aaaa.default-release");
    let ff_work = ff_root.join("2222bbbb.work");
    std::fs::create_dir_all(&ff_root).expect("mkdir ff_root");
    std::fs::write(
        ff_root.join("profiles.ini"),
        "[Profile0]\nName=default-release\nIsRelative=1\nPath=1111aaaa.default-release\nDefault=1\n\n[Profile1]\nName=work\nIsRelative=1\nPath=2222bbbb.work\n",
    )
    .expect("write profiles.ini");

    seed_sandbox_gecko_profile_with_timestamps(
        &ff_def,
        "136.0",
        &[
            (
                "auth_token",
                "ff_default_older_tok",
                ".x.com",
                "/",
                2_200_000_000,
                true,
                1_700_000_000_000_000,
                1_700_000_000_000_000,
            ),
            (
                "cf_clearance",
                "leak_x_cf_must_drop",
                ".x.com",
                "/",
                2_200_000_000,
                true,
                1_760_000_000_000_000,
                1_760_000_000_000_000,
            ),
            (
                "4chan_pass",
                "ff_4chan_pass",
                ".4chan.org",
                "/",
                2_200_000_000,
                true,
                1_710_000_000_000_000,
                1_710_000_000_000_000,
            ),
        ],
    )
    .expect("seed ff default-release");

    seed_sandbox_gecko_profile_with_timestamps(
        &ff_work,
        "136.0",
        &[(
            "auth_token",
            "ff_work_profile_tok",
            ".twitter.com",
            "/",
            2_150_000_000,
            true,
            1_720_000_000_000_000,
            1_720_000_000_000_000,
        )],
    )
    .expect("seed ff work");

    let brave_root = sandbox.join("xdg-config/BraveSoftware/Brave-Browser");
    seed_sandbox_chromium_profile_with_timestamps(
        &brave_root,
        "134.0.0.0",
        &[(
            ".x.com",
            "auth_token",
            "brave_newest_tok",
            "/",
            2_050_000_000,
            true,
            1_750_000_000_000_000,
            1_750_000_000_000_000,
        )],
    )
    .expect("seed brave default");

    let run_scry = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_scry"));
        let out = sandbox
            .isolate_command(&mut cmd)
            .arg("--no-ipc")
            .args(args)
            .output()
            .expect("run scry CLI");
        assert!(
            out.status.success(),
            "scry {args:?} failed (code {:?}):\nstdout={}\nstderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    };

    let x_cookie_path = sandbox.join("xdg-data/scry/plugins/x/cookies.json");
    let chan_cookie_path = sandbox.join("xdg-data/scry/plugins/chan/cookies.json");

    // 1. Top-level `scry import-cookies --from-browser` imports across ALL registered plugins using Auto newest-timestamp!
    run_scry(&["import-cookies", "--from-browser"]);
    let x_raw = std::fs::read_to_string(&x_cookie_path).expect("x cookies.json created");
    assert!(
        !x_raw.contains("cf_clearance"),
        "Top-level scry import-cookies must enforce XPlugin allowlist and drop cf_clearance!"
    );
    let x_store = CookieStore::load_from_json(&x_raw, &[]).expect("parse x store");
    assert_eq!(
        x_store.origins["x.com"].cookies["auth_token"].value,
        "brave_newest_tok",
        "Auto must pick Brave's newer auth_token over Firefox's older auth_token"
    );

    let chan_raw = std::fs::read_to_string(&chan_cookie_path).expect("chan cookies.json created");
    let chan_store = CookieStore::load_from_json(&chan_raw, &[]).expect("parse chan store");
    assert_eq!(
        chan_store.origins["4chan.org"].cookies["4chan_pass"].value,
        "ff_4chan_pass"
    );

    // 2. Top-level `scry import-cookies --from-browser firefox:work` imports strictly from `firefox:work` and consolidates `.twitter.com` -> `x.com`!
    run_scry(&["import-cookies", "--from-browser", "firefox:work"]);
    let x_work = CookieStore::load_from_json(
        &std::fs::read_to_string(&x_cookie_path).expect("x cookies"),
        &[],
    )
    .expect("parse x store");
    assert_eq!(
        x_work.origins["x.com"].cookies["auth_token"].value,
        "ff_work_profile_tok"
    );

    // 3. `scry x import-cookies --from-browser firefox:default-release` & `scry chan import-cookies --raw ...` & `--file ...`
    run_scry(&[
        "x",
        "import-cookies",
        "--from-browser",
        "firefox:default-release",
    ]);
    let x_ff_def = CookieStore::load_from_json(
        &std::fs::read_to_string(&x_cookie_path).expect("x cookies"),
        &[],
    )
    .expect("parse x store");
    assert_eq!(
        x_ff_def.origins["x.com"].cookies["auth_token"].value,
        "ff_default_older_tok"
    );

    let cookie_file = sandbox.join("netscape_import.txt");
    std::fs::write(
        &cookie_file,
        "# Netscape HTTP Cookie File\n.desuarchive.org\tTRUE\t/\tTRUE\t2200000000\tcf_clearance\tdesu_file_cf\n",
    )
    .expect("write cookie_file");
    run_scry(&[
        "import-cookies",
        "--file",
        cookie_file.to_string_lossy().as_ref(),
    ]);
    run_scry(&[
        "import-cookies",
        "--raw",
        "curl 'https://x.com/home' -H 'Cookie: ct0=raw_top_ct0; guest_id=drop_me'",
    ]);

    let x_after_raw = CookieStore::load_from_json(
        &std::fs::read_to_string(&x_cookie_path).expect("x cookies"),
        &[],
    )
    .expect("parse x store");
    assert_eq!(
        x_after_raw.origins["x.com"].cookies["ct0"].value,
        "raw_top_ct0"
    );
    assert!(!x_after_raw.origins["x.com"].cookies.contains_key("guest_id"));

    let chan_after_file = CookieStore::load_from_json(
        &std::fs::read_to_string(&chan_cookie_path).expect("chan cookies"),
        &[],
    )
    .expect("parse chan store");
    assert_eq!(
        chan_after_file.origins["desuarchive.org"].cookies["cf_clearance"].value,
        "desu_file_cf"
    );
}

#[cfg(all(target_os = "linux", feature = "chan"))]
#[test]
fn test_scry_binary_top_level_and_plugin_prefixed_download_subcommand_routing() {
    use scry_plugin_chan::model::api::{ChanSite, SiteRegistry};
    use scry_plugin_chan::model::settings::AppSettings;
    use scry_runtime::{md5_base64, sha256_hex};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    const PNG_1X1: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE,
    ];
    const JPEG_MIN: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00];
    const WEBP_MIN: &[u8] = &[
        b'R', b'I', b'F', b'F', 0x10, 0x00, 0x00, 0x00, b'W', b'E', b'B', b'P', b'V', b'P', b'8',
        b' ', 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    let png_md5 = md5_base64(PNG_1X1);
    let png_sha = sha256_hex(PNG_1X1);

    let l4 = TcpListener::bind("127.0.0.1:0").expect("bind 4chan");
    let origin_4 = format!("http://{}", l4.local_addr().expect("addr 4chan"));
    let md5_srv = png_md5.clone();
    std::thread::spawn(move || {
        while let Ok((mut s, _)) = l4.accept() {
            let mut b = [0u8; 2048];
            let n = s.read(&mut b).unwrap_or(0);
            let req = String::from_utf8_lossy(&b[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ct, body): (&str, Vec<u8>) = if path == "/g/thread/100.json" {
                (
                    "application/json",
                    format!(
                        r#"{{"posts":[{{"no":100,"resto":0,"time":1710000100,"name":"Anonymous","sub":"CLI","com":"body","filename":"shot","ext":".png","w":1,"h":1,"tn_w":1,"tn_h":1,"tim":1710000100555,"md5":"{md5_srv}","fsize":{}}}]}}"#,
                        PNG_1X1.len()
                    )
                    .into_bytes(),
                )
            } else if path.ends_with("s.jpg") {
                ("image/jpeg", JPEG_MIN.to_vec())
            } else {
                ("image/png", PNG_1X1.to_vec())
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(hdr.as_bytes());
            let _ = s.write_all(&body);
        }
    });

    let l8 = TcpListener::bind("127.0.0.1:0").expect("bind 8chan.moe");
    let origin_8 = format!("http://{}", l8.local_addr().expect("addr 8chan"));
    let sha_srv = png_sha.clone();
    std::thread::spawn(move || {
        while let Ok((mut s, _)) = l8.accept() {
            let mut b = [0u8; 2048];
            let n = s.read(&mut b).unwrap_or(0);
            let req = String::from_utf8_lossy(&b[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (ct, body): (&str, Vec<u8>) = if path == "/v/res/500.json" {
                (
                    "application/json",
                    format!(
                        r#"{{"threadId":500,"boardUri":"v","name":"Anon","subject":"8chan","message":"body","markdown":"body","creation":"2024-03-09T16:00:00.000Z","files":[{{"originalName":"frame.png","path":"/.media/{sha_srv}.png","thumb":"/.media/t_{sha_srv}","mime":"image/png","size":{},"width":1,"height":1,"sha256":"{sha_srv}"}}],"posts":[]}}"#,
                        PNG_1X1.len()
                    )
                    .into_bytes(),
                )
            } else if path.starts_with("/.media/t_") {
                ("image/webp", WEBP_MIN.to_vec())
            } else {
                ("image/png", PNG_1X1.to_vec())
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(hdr.as_bytes());
            let _ = s.write_all(&body);
        }
    });

    let sandbox = TestSandbox::new("scry_binary_top_level_download");
    let mut reg =
        SiteRegistry::with_default_site(ChanSite::custom("4chan", &origin_4, &origin_4, &origin_4));
    let mut moe = ChanSite::eight_chan_moe();
    moe.api_base = origin_8.clone();
    moe.image_base = origin_8.clone();
    moe.static_base = origin_8.clone();
    moe.sys_base = origin_8.clone();
    reg.upsert_site(moe);

    let storage_dir = sandbox.join("xdg-data/scry/plugins/chan/storage");
    let chan_settings = AppSettings {
        storage_directory: storage_dir.clone(),
        site_registry: reg,
        enforce_rate_limits: false,
        chan_api_min_interval_ms: 0,
        ..Default::default()
    };
    let chan_cfg = sandbox.join("xdg-config/scry/plugins/chan.json");
    std::fs::create_dir_all(chan_cfg.parent().expect("parent")).expect("mkdir");
    std::fs::write(
        &chan_cfg,
        serde_json::to_string_pretty(&chan_settings).expect("chan json"),
    )
    .expect("write chan.json");

    // 1. Top-level `scry download <4chan_url>`
    let mut cmd1 = Command::new(env!("CARGO_BIN_EXE_scry"));
    let out1 = sandbox
        .isolate_command(&mut cmd1)
        .args(["--no-ipc", "download", "https://boards.4chan.org/g/thread/100"])
        .output()
        .expect("run scry download 4chan");
    assert!(
        out1.status.success(),
        "scry download 4chan failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out1.stdout),
        String::from_utf8_lossy(&out1.stderr)
    );
    assert!(storage_dir.join("4chan/g/2024-03/100/1710000100555.png").is_file());

    // 2. Top-level `scry download <8chan.moe_url>`
    let mut cmd2 = Command::new(env!("CARGO_BIN_EXE_scry"));
    let out2 = sandbox
        .isolate_command(&mut cmd2)
        .args(["--no-ipc", "download", "https://8chan.moe/v/res/500.html"])
        .output()
        .expect("run scry download 8chan.moe");
    assert!(
        out2.status.success(),
        "scry download 8chan.moe failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out2.stdout),
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(
        storage_dir
            .join("8chan.moe/v/2024-03/500")
            .join(format!("{png_sha}.png"))
            .is_file()
    );

    // 3. Plugin-prefixed `scry chan download` remains intact
    let alt_dir = sandbox.join("alt_storage");
    let mut cmd3 = Command::new(env!("CARGO_BIN_EXE_scry"));
    let out3 = sandbox
        .isolate_command(&mut cmd3)
        .args([
            "--no-ipc",
            "chan",
            "download",
            "https://boards.4chan.org/g/thread/100",
            "-d",
            alt_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("run scry chan download");
    assert!(
        out3.status.success(),
        "scry chan download failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out3.stdout),
        String::from_utf8_lossy(&out3.stderr)
    );
    assert!(alt_dir.join("4chan/g/2024-03/100/1710000100555.png").is_file());
}

#[test]
fn test_scry_mcp_binary_stdout_is_strictly_json_rpc() {
    use std::io::Write;
    use std::process::Stdio;

    let sandbox = TestSandbox::new("scry_mcp_pure_stdout");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_scry"));
    sandbox
        .isolate_command(&mut cmd)
        .env("RUST_LOG", "info")
        .args(["--no-ipc", "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().expect("spawn scry mcp");
    {
        let mut stdin = child.stdin.take().expect("mcp stdin");
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2024-11-05","capabilities":{{}},"clientInfo":{{"name":"test","version":"1.0"}}}}}}"#
        )
        .expect("write initialize");
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{}}}}"#
        )
        .expect("write tools/list");
    }

    let out = child.wait_with_output().expect("wait scry mcp");
    assert!(
        out.status.success(),
        "scry mcp exited with {:?}:\nstderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(
        lines.len(),
        2,
        "expected exactly 2 JSON-RPC responses on stdout, got:\n{stdout}"
    );
    for line in &lines {
        let parsed: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| {
            panic!("non-JSON line leaked onto `scry mcp` stdout ({e}): {line:?}")
        });
        assert_eq!(parsed["jsonrpc"], "2.0");
    }
    let init: serde_json::Value = serde_json::from_str(lines[0]).expect("init json");
    assert_eq!(init["result"]["serverInfo"]["name"], "scry-mcp");
    let tools: serde_json::Value = serde_json::from_str(lines[1]).expect("tools json");
    assert!(
        tools["result"]["tools"]
            .as_array()
            .is_some_and(|arr| arr.len() >= 7),
        "expected >=7 MCP tools, got: {tools}"
    );
}

#[cfg(all(feature = "chan", feature = "x"))]
mod standalone_and_multi_plugin_profiles {
use std::collections::HashSet;
use std::process::Command;

#[cfg(unix)]
use scry_core::ExternalOpenRequest;
use scry_core::TestSandbox;
use scry_plugin_chan::ChanPlugin;
use scry_plugin_x::XPlugin;
#[cfg(unix)]
use scry_runtime::{bind_ipc_listener, try_forward_for_profile};
use scry_runtime::{RuntimeRouter, ShellProfile, ordered_settings_sections};

fn sandboxed_scry_cmd(sandbox: &TestSandbox) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_scry"));
    sandbox.isolate_command(&mut cmd);
    cmd
}

#[tokio::test]
async fn test_scry_scry_chan_and_scry_x_simultaneous_profile_directory_and_ipc_socket_isolation() {
    let sandbox = TestSandbox::new("three_app_simultaneous_isolation");
    let xdg_cfg = sandbox.join("xdg_cfg");
    let xdg_data = sandbox.join("xdg_data");
    let xdg_run = sandbox.join("xdg_run");

    let make_xdg_profile = |base: ShellProfile, tk: &str| {
        let app = base.app_id.clone();
        let mut p = base.with_toolkit_id(tk).with_ipc_enabled(true);
        p.config_dir = xdg_cfg.join(&app);
        p.data_dir = xdg_data.join(&app);
        p.runtime_socket_path = xdg_run.join(&app).join(format!("{app}-{tk}.sock"));
        p
    };

    let scry_iced = make_xdg_profile(ShellProfile::multi_plugin("scry", "scry"), "iced");
    let scry_egui = make_xdg_profile(ShellProfile::multi_plugin("scry", "scry"), "egui");
    let chan_iced = make_xdg_profile(
        ShellProfile::standalone("scry-chan", "scry-chan")
            .with_url_placeholder("Open /board/ or URL..."),
        "iced",
    );
    let chan_egui = make_xdg_profile(
        ShellProfile::standalone("scry-chan", "scry-chan")
            .with_url_placeholder("Open /board/ or URL..."),
        "egui",
    );
    let x_iced = make_xdg_profile(
        ShellProfile::standalone("scry-x", "scry-x")
            .with_url_placeholder("Open x.com URL, @handle, or search..."),
        "iced",
    );
    let x_egui = make_xdg_profile(
        ShellProfile::standalone("scry-x", "scry-x")
            .with_url_placeholder("Open x.com URL, @handle, or search..."),
        "egui",
    );

    // Config & data dirs are strictly disjoint across scry, scry-chan, and scry-x
    let cfg_dirs: HashSet<_> = [
        &scry_iced.config_dir,
        &chan_iced.config_dir,
        &x_iced.config_dir,
    ]
    .into_iter()
    .collect();
    assert_eq!(cfg_dirs.len(), 3);

    let data_dirs: HashSet<_> = [&scry_iced.data_dir, &chan_iced.data_dir, &x_iced.data_dir]
        .into_iter()
        .collect();
    assert_eq!(data_dirs.len(), 3);

    // All 6 toolkit-namespaced IPC sockets are distinct and can bind concurrently!
    let sock_paths: HashSet<_> = [
        &scry_iced.runtime_socket_path,
        &scry_egui.runtime_socket_path,
        &chan_iced.runtime_socket_path,
        &chan_egui.runtime_socket_path,
        &x_iced.runtime_socket_path,
        &x_egui.runtime_socket_path,
    ]
    .into_iter()
    .collect();
    assert_eq!(sock_paths.len(), 6);

    #[cfg(unix)]
    {
        let l_scry = bind_ipc_listener(&scry_iced.runtime_socket_path)
            .await
            .expect("bind scry-iced.sock");
        let l_chan = bind_ipc_listener(&chan_iced.runtime_socket_path)
            .await
            .expect("bind scry-chan-iced.sock");
        let l_x = bind_ipc_listener(&x_iced.runtime_socket_path)
            .await
            .expect("bind scry-x-iced.sock");

        for (prof, listener, url) in [
            (scry_iced.clone(), &l_scry, "https://x.com/explore"),
            (
                chan_iced.clone(),
                &l_chan,
                "https://boards.4chan.org/g/",
            ),
            (x_iced.clone(), &l_x, "https://x.com/rustlang"),
        ] {
            let target_url = url.to_string();
            let send_url = target_url.clone();
            let sender = tokio::task::spawn_blocking(move || {
                try_forward_for_profile(
                    &prof,
                    &ExternalOpenRequest {
                        urls: vec![send_url],
                        ..Default::default()
                    },
                )
            });
            let got = listener.next_request().await.expect("receive IPC open");
            assert!(sender.await.expect("join sender"));
            assert_eq!(got.urls, vec![target_url]);
        }
    }

    // Settings chrome: multi-plugin `scry` includes `"plugins"` section (even with 1 plugin registered),
    // whereas standalone `scry-chan` and `scry-x` omit `"plugins"`.
    let one_plugin_scry_router = RuntimeRouter::new().with_plugin(ChanPlugin::new_plugin());
    let scry_sections = ordered_settings_sections(
        scry_iced.is_standalone,
        &one_plugin_scry_router.settings_summaries(&Default::default(), scry_iced.is_standalone),
    );
    assert!(
        scry_sections.iter().any(|s| s == "plugins"),
        "Multi-plugin scry must expose 'plugins' section even when built with a single plugin"
    );

    let chan_router = RuntimeRouter::standalone(ChanPlugin::new_plugin());
    let chan_sections = ordered_settings_sections(
        chan_iced.is_standalone,
        &chan_router.settings_summaries(&Default::default(), chan_iced.is_standalone),
    );
    assert!(!chan_sections.iter().any(|s| s == "plugins"));

    let x_router = RuntimeRouter::standalone(XPlugin::new());
    let x_sections = ordered_settings_sections(
        x_iced.is_standalone,
        &x_router.settings_summaries(&Default::default(), x_iced.is_standalone),
    );
    assert!(!x_sections.iter().any(|s| s == "plugins"));
}

#[test]
fn test_scry_root_binary_multi_plugin_cli_help_and_subcommand_dispatch() {
    let sandbox = TestSandbox::new("scry_root_binary_cli_test");

    // 1. Root `scry --help` prints multi-plugin `scry <PLUGIN_ID> <SUBCOMMAND>` grammar
    let help_out = sandboxed_scry_cmd(&sandbox)
        .arg("--no-ipc")
        .arg("--help")
        .output()
        .expect("run scry --help");
    assert!(
        help_out.status.success(),
        "scry --help failed: stderr={}",
        String::from_utf8_lossy(&help_out.stderr)
    );
    let help_stdout = String::from_utf8_lossy(&help_out.stdout);
    assert!(help_stdout.contains("scry"));
    assert!(help_stdout.contains("scry [OPTIONS] [URL...]"));
    assert!(help_stdout.contains("scry <PLUGIN_ID> <SUBCOMMAND> [ARGS...]"));
    assert!(help_stdout.contains("scry chan download "));
    assert!(help_stdout.contains("scry x import-cookies "));
    assert!(help_stdout.contains("scry x trends "));

    // 2. `scry chan --help` prints `scry chan <subcommand>` usage
    let chan_help = sandboxed_scry_cmd(&sandbox)
        .args(["--no-ipc", "chan", "--help"])
        .output()
        .expect("run scry chan --help");
    assert!(
        chan_help.status.success(),
        "scry chan --help failed: stderr={}",
        String::from_utf8_lossy(&chan_help.stderr)
    );
    let chan_stdout = String::from_utf8_lossy(&chan_help.stdout);
    assert!(
        chan_stdout.contains("scry chan download <TARGET> [OPTIONS]"),
        "Expected `scry chan` prefix in `scry chan --help`, got:\n{chan_stdout}"
    );

    // 3. `scry x import-cookies --raw ...` writes into XDG_DATA_HOME/scry/plugins/x/cookies.json
    let x_import = sandboxed_scry_cmd(&sandbox)
        .args([
            "--no-ipc",
            "x",
            "import-cookies",
            "--raw",
            "Cookie: auth_token=scry_multi_tok; ct0=scry_multi_csrf",
        ])
        .output()
        .expect("run scry x import-cookies");
    assert!(
        x_import.status.success(),
        "scry x import-cookies failed: stderr={}",
        String::from_utf8_lossy(&x_import.stderr)
    );
    #[cfg(target_os = "linux")]
    {
        let multi_cookies = sandbox
            .join("xdg-data")
            .join("scry")
            .join("plugins")
            .join("x")
            .join("cookies.json");
        assert!(
            multi_cookies.is_file(),
            "scry x import-cookies must store cookies under XDG_DATA_HOME/scry/plugins/x/cookies.json"
        );
    }
}

}

#[test]
fn test_cli_proxy_flag_help_validation_redaction_and_ephemeral_override() {
    use scry_core::{ProxyPolicy, ShellSettings};
    use scry_runtime::{
        CliDispatchHost, RuntimeCliOutcome, ShellProfile, resolve_and_dispatch_cli,
    };

    let sandbox = TestSandbox::new("cli_proxy_flag_help_validation_ephemeral");

    // 1. `scry --help` documents `--proxy`.
    let mut cmd_help = Command::new(env!("CARGO_BIN_EXE_scry"));
    let out_help = sandbox
        .isolate_command(&mut cmd_help)
        .args(["--no-ipc", "--help"])
        .output()
        .expect("run scry --help");
    assert!(out_help.status.success());
    let help_stdout = String::from_utf8_lossy(&out_help.stdout);
    assert!(
        help_stdout.contains("--proxy <URL|direct|system>"),
        "scry --help must document --proxy flag, got:\n{help_stdout}"
    );

    // 2. Invalid `--proxy` with embedded credentials fails fast (non-zero) with redacted stderr.
    let mut cmd_bad = Command::new(env!("CARGO_BIN_EXE_scry"));
    let out_bad = sandbox
        .isolate_command(&mut cmd_bad)
        .args([
            "--no-ipc",
            "--proxy",
            "ftp://alice:SuperSecretProxyPass99@proxy.example.test:21",
            "--help",
        ])
        .output()
        .expect("run scry --proxy invalid");
    assert!(
        !out_bad.status.success(),
        "invalid --proxy must exit non-zero"
    );
    let bad_stderr = String::from_utf8_lossy(&out_bad.stderr);
    assert!(
        !bad_stderr.contains("SuperSecretProxyPass99"),
        "stderr must redact proxy credentials, got:\n{bad_stderr}"
    );
    assert!(
        bad_stderr.contains("***@"),
        "stderr must contain redacted credential marker, got:\n{bad_stderr}"
    );

    // 3. Standalone (`scry-chan`, `scry-x`) and multi-plugin `resolve_and_dispatch_cli`:
    //    - `--help` lists `--proxy`
    //    - `GuiLaunch` carries ephemeral `cli_proxy_override`
    //    - Subcommands receive effective proxy (per-plugin override > CLI override > saved global)
    //    - Saved `shell.json` on disk is NEVER mutated by `--proxy`!
    struct ProxyCaptureHost {
        captured: std::sync::Mutex<Vec<(String, ProxyPolicy)>>,
    }
    impl CliDispatchHost for ProxyCaptureHost {
        fn cli_subcommand_specs(
            &self,
        ) -> Vec<(&'static str, &'static [scry_core::PluginCliSubcommand])> {
            static SPECS: &[scry_core::PluginCliSubcommand] = &[scry_core::PluginCliSubcommand {
                name: "download",
                args_synopsis: "<TARGET>",
                summary: "Download test target",
            }];
            vec![("alpha", SPECS), ("beta", SPECS)]
        }

        fn execute_plugin_cli(
            &self,
            profile: &ShellProfile,
            shell_settings: &ShellSettings,
            plugin_id: &str,
            _subcommand: &str,
            _args: &[String],
        ) -> Result<(), i32> {
            let ctx = profile.plugin_context_for(plugin_id, shell_settings);
            self.captured
                .lock()
                .expect("lock captured")
                .push((plugin_id.to_string(), ctx.proxy_policy));
            Ok(())
        }
    }

    for (app_id, standalone) in [("scry", false), ("scry-chan", true), ("scry-x", true)] {
        let profile = ShellProfile::sandboxed(app_id, app_id, standalone, sandbox.join(app_id));
        let mut saved = ShellSettings::default();
        saved.network_proxy.global = ProxyPolicy::direct();
        saved
            .network_proxy
            .set_plugin_override("beta", Some(ProxyPolicy::manual("http://127.0.0.1:8080", "")));
        saved
            .save_to(&profile.shell_settings_path())
            .expect("save shell.json");

        let host = ProxyCaptureHost {
            captured: std::sync::Mutex::new(Vec::new()),
        };

        // `--help` contains `--proxy` for all 3 binaries
        match resolve_and_dispatch_cli(&host, profile.clone(), &["--help".to_string()]) {
            Ok(RuntimeCliOutcome::Help(help)) => {
                assert!(
                    help.contains("--proxy <URL|direct|system>"),
                    "{app_id} --help must document --proxy, got:\n{help}"
                );
            }
            other => panic!("expected Help for {app_id}, got {other:?}"),
        }

        // GUI launch receives ephemeral `cli_proxy_override`
        let cli_tor = ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        match resolve_and_dispatch_cli(
            &host,
            profile.clone(),
            &[
                "--proxy".to_string(),
                "socks5h://127.0.0.1:9050".to_string(),
            ],
        ) {
            Ok(RuntimeCliOutcome::GuiLaunch {
                cli_proxy_override, ..
            }) => {
                assert_eq!(cli_proxy_override, Some(cli_tor.clone()));
            }
            other => panic!("expected GuiLaunch for {app_id}, got {other:?}"),
        }

        // Subcommand receives CLI override for plugin without override (`alpha`), while preserving
        // explicit per-plugin override (`beta`) in multi-plugin mode.
        let sub_args: Vec<String> = if standalone {
            vec![
                "--proxy=socks5h://127.0.0.1:9050".to_string(),
                "download".to_string(),
                "target".to_string(),
            ]
        } else {
            vec![
                "--proxy=socks5h://127.0.0.1:9050".to_string(),
                "alpha".to_string(),
                "download".to_string(),
                "target".to_string(),
            ]
        };
        assert!(matches!(
            resolve_and_dispatch_cli(&host, profile.clone(), &sub_args),
            Ok(RuntimeCliOutcome::SubcommandExecuted)
        ));
        if !standalone {
            let beta_args = vec![
                "--proxy=socks5h://127.0.0.1:9050".to_string(),
                "beta".to_string(),
                "download".to_string(),
                "target".to_string(),
            ];
            assert!(matches!(
                resolve_and_dispatch_cli(&host, profile.clone(), &beta_args),
                Ok(RuntimeCliOutcome::SubcommandExecuted)
            ));
        }

        let cap = host.captured.lock().expect("lock captured");
        assert_eq!(cap[0], ("alpha".to_string(), cli_tor));
        if !standalone {
            assert_eq!(
                cap[1],
                (
                    "beta".to_string(),
                    ProxyPolicy::manual("http://127.0.0.1:8080", "")
                )
            );
        }

        // Saved `shell.json` on disk MUST remain `Direct` (never mutated by CLI `--proxy`).
        let reloaded = ShellSettings::load_from(&profile.shell_settings_path())
            .expect("reload shell.json");
        assert_eq!(
            reloaded.network_proxy.global,
            ProxyPolicy::direct(),
            "{app_id}: --proxy must be ephemeral and never mutate shell.json"
        );
    }
}

#[test]
fn test_scry_cli_help_documents_start_minimized_and_parses_flag() {
    let sandbox = TestSandbox::new("scry_cli_start_minimized_help");
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_scry"));
    sandbox.isolate_command(&mut cmd);
    let out = cmd
        .arg("--help")
        .output()
        .expect("run scry --help");
    assert!(out.status.success(), "scry --help must succeed");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("--start-minimized"),
        "scry --help must document --start-minimized; got:\n{stdout}"
    );
}
