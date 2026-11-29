use std::process::Command;

use scry_core::TestSandbox;

#[test]
fn test_scry_binary_preserves_multi_plugin_profile_across_any_feature_combination() {
    let sandbox = TestSandbox::new("scry_feature_invariant_help");
    let home = sandbox.join("home");
    let xdg_cfg = sandbox.join("xdg_config");
    let xdg_data = sandbox.join("xdg_data");
    let xdg_run = sandbox.join("xdg_run");
    std::fs::create_dir_all(&home).expect("create sandbox home");
    std::fs::create_dir_all(&xdg_cfg).expect("create sandbox xdg_cfg");
    std::fs::create_dir_all(&xdg_data).expect("create sandbox xdg_data");
    std::fs::create_dir_all(&xdg_run).expect("create sandbox xdg_run");

    let out = Command::new(env!("CARGO_BIN_EXE_scry"))
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg_cfg)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_RUNTIME_DIR", &xdg_run)
        .args(["--no-ipc", "--help"])
        .output()
        .expect("run scry --help");
    assert!(
        out.status.success(),
        "scry --help failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Scry"));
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
