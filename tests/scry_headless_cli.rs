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

#[cfg(all(feature = "chan", feature = "x"))]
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
    let x_store = CookieStore::load_or_migrate(&x_raw, "x.com", &[]).expect("parse x store");
    assert_eq!(
        x_store.origins["x.com"].cookies["auth_token"].value,
        "brave_newest_tok",
        "Auto must pick Brave's newer auth_token over Firefox's older auth_token"
    );

    let chan_raw = std::fs::read_to_string(&chan_cookie_path).expect("chan cookies.json created");
    let chan_store =
        CookieStore::load_or_migrate(&chan_raw, "4chan.org", &[]).expect("parse chan store");
    assert_eq!(
        chan_store.origins["4chan.org"].cookies["4chan_pass"].value,
        "ff_4chan_pass"
    );

    // 2. Top-level `scry import-cookies --from-browser firefox:work` imports strictly from `firefox:work` and consolidates `.twitter.com` -> `x.com`!
    run_scry(&["import-cookies", "--from-browser", "firefox:work"]);
    let x_work = CookieStore::load_or_migrate(
        &std::fs::read_to_string(&x_cookie_path).expect("x cookies"),
        "x.com",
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
    let x_ff_def = CookieStore::load_or_migrate(
        &std::fs::read_to_string(&x_cookie_path).expect("x cookies"),
        "x.com",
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

    let x_after_raw = CookieStore::load_or_migrate(
        &std::fs::read_to_string(&x_cookie_path).expect("x cookies"),
        "x.com",
        &[],
    )
    .expect("parse x store");
    assert_eq!(
        x_after_raw.origins["x.com"].cookies["ct0"].value,
        "raw_top_ct0"
    );
    assert!(!x_after_raw.origins["x.com"].cookies.contains_key("guest_id"));

    let chan_after_file = CookieStore::load_or_migrate(
        &std::fs::read_to_string(&chan_cookie_path).expect("chan cookies"),
        "4chan.org",
        &[],
    )
    .expect("parse chan store");
    assert_eq!(
        chan_after_file.origins["desuarchive.org"].cookies["cf_clearance"].value,
        "desu_file_cf"
    );
}
