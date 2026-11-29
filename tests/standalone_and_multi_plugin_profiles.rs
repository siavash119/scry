#![cfg(all(feature = "chan", feature = "x"))]

use std::collections::HashSet;
use std::process::Command;

use scry_core::{ExternalOpenRequest, TestSandbox};
use scry_plugin_chan::ChanPlugin;
use scry_plugin_x::XPlugin;
use scry_runtime::{
    RuntimeRouter, ShellProfile, bind_ipc_listener, ordered_settings_sections,
    try_forward_for_profile,
};

fn sandboxed_scry_cmd(sandbox: &TestSandbox) -> Command {
    let home = sandbox.join("home");
    let xdg_cfg = sandbox.join("xdg_config");
    let xdg_data = sandbox.join("xdg_data");
    let xdg_run = sandbox.join("xdg_run");
    std::fs::create_dir_all(&home).expect("create sandbox home");
    std::fs::create_dir_all(&xdg_cfg).expect("create sandbox xdg_cfg");
    std::fs::create_dir_all(&xdg_data).expect("create sandbox xdg_data");
    std::fs::create_dir_all(&xdg_run).expect("create sandbox xdg_run");

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_scry"));
    cmd.env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg_cfg)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_RUNTIME_DIR", &xdg_run);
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

    let scry_iced = make_xdg_profile(ShellProfile::multi_plugin("scry", "Scry"), "iced");
    let scry_egui = make_xdg_profile(ShellProfile::multi_plugin("scry", "Scry"), "egui");
    let chan_iced = make_xdg_profile(
        ShellProfile::standalone("scry-chan", "Scry Chan")
            .with_url_placeholder("Open /board/ or URL..."),
        "iced",
    );
    let chan_egui = make_xdg_profile(
        ShellProfile::standalone("scry-chan", "Scry Chan")
            .with_url_placeholder("Open /board/ or URL..."),
        "egui",
    );
    let x_iced = make_xdg_profile(
        ShellProfile::standalone("scry-x", "Scry X")
            .with_url_placeholder("Open x.com URL, @handle, or search..."),
        "iced",
    );
    let x_egui = make_xdg_profile(
        ShellProfile::standalone("scry-x", "Scry X")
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
    assert!(help_stdout.contains("Scry"));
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
    let multi_cookies = sandbox
        .join("xdg_data")
        .join("scry")
        .join("plugins")
        .join("x")
        .join("cookies.json");
    assert!(
        multi_cookies.is_file(),
        "scry x import-cookies must store cookies under XDG_DATA_HOME/scry/plugins/x/cookies.json"
    );
}
