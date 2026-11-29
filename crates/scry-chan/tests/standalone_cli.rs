use std::process::Command;

use scry_core::TestSandbox;
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};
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
fn test_scry_chan_standalone_profile_isolation_settings_chrome_and_cli_binary() {
    let sandbox = TestSandbox::new("scry_chan_standalone_binary_test");

    // 1. Standalone profile resolves isolated config, data, socket, URL placeholder, and single-plugin chrome
    let base = ShellProfile::standalone("scry-chan", "Scry Chan")
        .with_url_placeholder("Open /board/ or URL...")
        .with_profile_dir(sandbox.path())
        .with_ipc_enabled(false);
    let iced_prof = base.clone().with_toolkit_id("iced");
    let egui_prof = base.clone().with_toolkit_id("egui");
    assert!(iced_prof.is_standalone);
    assert_eq!(iced_prof.app_id, "scry-chan");
    assert_eq!(iced_prof.app_name, "Scry Chan");
    assert_eq!(iced_prof.url_placeholder, "Open /board/ or URL...");
    assert_eq!(
        iced_prof.runtime_socket_path,
        sandbox
            .path()
            .join("run")
            .join("scry-chan")
            .join("scry-chan-iced.sock")
    );
    assert_eq!(
        egui_prof.runtime_socket_path,
        sandbox
            .path()
            .join("run")
            .join("scry-chan")
            .join("scry-chan-egui.sock")
    );

    let router = RuntimeRouter::standalone(ChanPlugin::new_plugin());
    let summaries = router.settings_summaries(&scry_core::ShellSettings::default(), true);
    let sections = ordered_settings_sections(true, &summaries);
    assert!(
        !sections.iter().any(|id| id == "plugins"),
        "scry-chan standalone Settings must omit multi-plugin Plugins toggle section: {sections:?}"
    );
    assert!(sections.iter().any(|id| id == "chan:general"));

    // 2. Compiled `scry-chan` binary dispatches top-level `--help` and `rescan` strictly inside sandboxed XDG/profile dirs
    let bin = env!("CARGO_BIN_EXE_scry-chan");
    let help_out = sandboxed_cmd(bin, &sandbox)
        .arg("--no-ipc")
        .arg("--help")
        .output()
        .expect("run scry-chan --help");
    assert!(
        help_out.status.success(),
        "scry-chan --help failed: stderr={}",
        String::from_utf8_lossy(&help_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&help_out.stdout);
    assert!(
        stdout.contains("Scry Chan") && stdout.contains("scry-chan [OPTIONS] [URL...]"),
        "Expected standalone Scry Chan header in --help, got:\n{stdout}"
    );
    assert!(stdout.contains("scry-chan download "));
    assert!(stdout.contains("scry-chan screenshot "));
    assert!(stdout.contains("scry-chan import-cookies "));
    assert!(stdout.contains("scry-chan rescan"));
    assert!(stdout.contains("scry-chan rebuild-db"));
    assert!(!stdout.contains("PLUGIN SUBCOMMANDS:"));
    assert!(!stdout.contains("scry-chan chan "));

    let rescan_out = sandboxed_cmd(bin, &sandbox)
        .arg("--no-ipc")
        .arg("rescan")
        .output()
        .expect("run scry-chan rescan");
    assert!(
        rescan_out.status.success(),
        "scry-chan rescan failed: stderr={}",
        String::from_utf8_lossy(&rescan_out.stderr)
    );
    let isolated_db = sandbox
        .join("xdg_data")
        .join("scry-chan")
        .join("plugins")
        .join(CHAN_PLUGIN_ID)
        .join("storage")
        .join("archive.db");
    assert!(
        isolated_db.is_file(),
        "scry-chan rescan must create isolated SQLite archive inside XDG_DATA_HOME/scry-chan/plugins/chan/storage/archive.db (missing {:?})",
        isolated_db
    );
}
