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
