use std::process::Command;

use scry_core::TestSandbox;
use scry_plugin_x::{X_PLUGIN_ID, XPlugin};
use scry_runtime::{RuntimeRouter, ShellProfile, ordered_settings_sections};

fn sandboxed_cmd(bin: &str, sandbox: &TestSandbox) -> Command {
    let home = sandbox.join("home");
    let xdg_cfg = sandbox.join("xdg_config");
    let xdg_data = sandbox.join("xdg_data");
    let xdg_run = sandbox.join("xdg_run");
    std::fs::create_dir_all(&home).expect("create sandbox home");
    std::fs::create_dir_all(&xdg_cfg).expect("create sandbox xdg_cfg");
    std::fs::create_dir_all(&xdg_data).expect("create sandbox xdg_data");
    std::fs::create_dir_all(&xdg_run).expect("create sandbox xdg_run");

    let mut cmd = Command::new(bin);
    cmd.env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg_cfg)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_RUNTIME_DIR", &xdg_run);
    cmd
}

#[test]
fn test_scry_x_standalone_profile_isolation_settings_chrome_and_cli_binary() {
    let sandbox = TestSandbox::new("scry_x_standalone_binary_test");

    // 1. Standalone profile resolves isolated config, data, socket, URL placeholder, and single-plugin chrome
    let base = ShellProfile::standalone("scry-x", "Scry X")
        .with_url_placeholder("Open x.com URL, @handle, or search...")
        .with_profile_dir(sandbox.path())
        .with_ipc_enabled(false);
    let iced_prof = base.clone().with_toolkit_id("iced");
    let egui_prof = base.clone().with_toolkit_id("egui");
    assert!(iced_prof.is_standalone);
    assert_eq!(iced_prof.app_id, "scry-x");
    assert_eq!(iced_prof.app_name, "Scry X");
    assert_eq!(
        iced_prof.url_placeholder,
        "Open x.com URL, @handle, or search..."
    );
    assert_eq!(
        iced_prof.runtime_socket_path,
        sandbox
            .path()
            .join("run")
            .join("scry-x")
            .join("scry-x-iced.sock")
    );
    assert_eq!(
        egui_prof.runtime_socket_path,
        sandbox
            .path()
            .join("run")
            .join("scry-x")
            .join("scry-x-egui.sock")
    );

    let router = RuntimeRouter::standalone(XPlugin::new());
    let summaries = router.settings_summaries(&scry_core::ShellSettings::default(), true);
    let sections = ordered_settings_sections(true, &summaries);
    assert!(
        !sections.iter().any(|id| id == "plugins"),
        "scry-x standalone Settings must omit multi-plugin Plugins toggle section: {sections:?}"
    );
    assert!(sections.iter().any(|id| id.starts_with("x:")));

    // 2. Compiled `scry-x` binary dispatches top-level `--help` and `import-cookies` strictly inside sandboxed XDG dirs
    let bin = env!("CARGO_BIN_EXE_scry-x");
    let help_out = sandboxed_cmd(bin, &sandbox)
        .arg("--no-ipc")
        .arg("--help")
        .output()
        .expect("run scry-x --help");
    assert!(
        help_out.status.success(),
        "scry-x --help failed: stderr={}",
        String::from_utf8_lossy(&help_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&help_out.stdout);
    assert!(
        stdout.contains("Scry X") && stdout.contains("scry-x [OPTIONS] [URL...]"),
        "Expected standalone Scry X header in --help, got:\n{stdout}"
    );
    assert!(stdout.contains("scry-x import-cookies "));
    assert!(stdout.contains("scry-x download "));
    assert!(stdout.contains("scry-x post "));
    assert!(stdout.contains("scry-x trends "));
    assert!(!stdout.contains("PLUGIN SUBCOMMANDS:"));
    assert!(!stdout.contains("scry-x x "));

    let import_out = sandboxed_cmd(bin, &sandbox)
        .arg("--no-ipc")
        .arg("import-cookies")
        .arg("--raw")
        .arg("Cookie: auth_token=test_tok_123; ct0=test_csrf_456")
        .output()
        .expect("run scry-x import-cookies");
    assert!(
        import_out.status.success(),
        "scry-x import-cookies failed: stderr={}",
        String::from_utf8_lossy(&import_out.stderr)
    );
    let isolated_cookies = sandbox
        .join("xdg_data")
        .join("scry-x")
        .join("plugins")
        .join(X_PLUGIN_ID)
        .join("cookies.json");
    assert!(
        isolated_cookies.is_file(),
        "scry-x import-cookies must write isolated cookies.json inside XDG_DATA_HOME/scry-x/plugins/x/cookies.json (missing {:?})",
        isolated_cookies
    );
}
