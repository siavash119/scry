use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bough_core::{CompiledKeybinds, CompiledPluginKeybinds, KeybindSequence, ShellCommand};
use bough_plugin_x::{XPlugin, X_PLUGIN_ID};
use bough_runtime::PluginCore;

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

fn strip_cfg_test_module(src: &str) -> &str {
    for marker in ["#[cfg(test)]", "#[cfg(all(test"] {
        if let Some(idx) = src.find(marker) {
            return &src[..idx];
        }
    }
    src
}

#[test]
fn x_plugin_zero_unwrap_zero_cross_toolkit_contamination_and_zero_keybind_collisions() {
    let crate_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src_dir = crate_root.join("src");

    // 1. Zero `.unwrap(` or `.expect(` in all production code of `bough-plugin-x`
    let mut all_rs = Vec::new();
    collect_rs_files(&src_dir, &mut all_rs);
    assert!(!all_rs.is_empty());
    for file in &all_rs {
        let raw = std::fs::read_to_string(file).expect("read rs");
        let prod = strip_cfg_test_module(&raw);
        assert!(
            !prod.contains(".unwrap("),
            "Production .unwrap() found in {}",
            file.display()
        );
        assert!(
            !prod.contains(".expect("),
            "Production .expect() found in {}",
            file.display()
        );
    }

    // 2. Zero `iced` tokens in toolkit-free modules (`model`, `client`, `core`, `cli.rs`) and `egui_view`
    let mut non_iced = Vec::new();
    for rel in ["model", "client", "core", "egui_view"] {
        collect_rs_files(&src_dir.join(rel), &mut non_iced);
    }
    non_iced.push(src_dir.join("cli.rs"));
    for file in &non_iced {
        let raw = std::fs::read_to_string(file).expect("read non-iced rs");
        let prod = strip_cfg_test_module(&raw);
        for banned in [
            "bough_iced",
            "iced::",
            "use iced",
            "crate::iced_view",
            "tiny_skia",
            "tiny-skia",
        ] {
            assert!(
                !prod.contains(banned),
                "{} must not import or reference Iced ('{banned}')",
                file.display()
            );
        }
    }

    // 3. Zero `egui` tokens in toolkit-free modules (`model`, `client`, `core`, `cli.rs`) and `iced_view`
    let mut non_egui = Vec::new();
    for rel in ["model", "client", "core", "iced_view"] {
        collect_rs_files(&src_dir.join(rel), &mut non_egui);
    }
    non_egui.push(src_dir.join("cli.rs"));
    for file in &non_egui {
        let raw = std::fs::read_to_string(file).expect("read non-egui rs");
        let prod = strip_cfg_test_module(&raw);
        for banned in [
            "bough_egui",
            "egui::",
            "use egui",
            "eframe::",
            "use eframe",
            "egui_virtual_list",
            "crate::egui_view",
        ] {
            assert!(
                !prod.contains(banned),
                "{} must not import or reference egui ('{banned}')",
                file.display()
            );
        }
    }

    // 4. Zero hardcoded keybinding reminder strings in UI & core copy files
    let mut copy_files = Vec::new();
    for rel in ["core", "iced_view", "egui_view"] {
        collect_rs_files(&src_dir.join(rel), &mut copy_files);
    }
    for file in &copy_files {
        let raw = std::fs::read_to_string(file).expect("read copy rs");
        let prod = strip_cfg_test_module(&raw);
        for banned_hint in [
            "(Ctrl+",
            "(Alt+",
            "(Shift+",
            "[Ctrl+",
            "[Alt+",
            "press Enter",
            "or Enter",
        ] {
            assert!(
                !prod.contains(banned_hint),
                "{} must not hardcode keybind reminder '{banned_hint}' in UI labels",
                file.display()
            );
        }
    }

    // 4b. Zero hardcoded `https://x.com` URLs outside `endpoints.rs` and `route.rs`
    for file in &all_rs {
        let fname = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(fname, "endpoints.rs" | "route.rs") {
            continue;
        }
        let raw = std::fs::read_to_string(file).expect("read rs");
        let prod = strip_cfg_test_module(&raw);
        assert!(
            !prod.contains("https://x.com"),
            "{} must route all X URLs/Referers through XEndpoints instead of hardcoding 'https://x.com'",
            file.display()
        );
    }

    // 5. Complete mouseless keybind registry + zero ShellCommand collisions + zero intra-plugin conflicts
    let plugin = XPlugin::new();
    let specs = plugin.keybind_specs();
    let action_ids: HashSet<&str> = specs.iter().map(|s| s.action_id.as_str()).collect();
    for required_action in [
        "stream_next",
        "stream_prev",
        "stream_top",
        "stream_bottom",
        "stream_activate",
        "stream_zoom_media",
        "stream_jump_back",
        "stream_jump_forward",
        "media_tile_1",
        "media_tile_2",
        "media_tile_3",
        "media_tile_4",
        "media_tile_prev",
        "media_tile_next",
        "toggle_inline_expand",
        "toggle_post_nesting",
        "toggle_sub_nesting",
        "navigate_next_nested",
        "navigate_prev_nested",
        "close_focused_nested_post",
        "activate_quoted_post",
        "open_external_player",
        "open_in_browser",
        "toggle_hide_reposts",
        "toggle_media_only",
        "toggle_thread_mode",
        "toggle_auto_refresh",
        "prev_subtab",
        "next_subtab",
        "toggle_location_picker",
        "refresh_stream",
        "toggle_pin_thread",
        "load_more_focal",
        "load_more_selected",
        "toggle_hide_before_op",
        "open_composer",
        "reply_focused_post",
        "quote_focused_post",
        "like_focused_post",
        "bookmark_focused_post",
        "repost_focused_post",
        "delete_focused_post",
        "submit_composer",
        "toggle_composer_long_form",
        "paste_composer_clipboard",
        "attach_composer_file",
    ] {
        assert!(
            action_ids.contains(required_action),
            "XPlugin::keybind_specs() is missing mouseless action '{required_action}'"
        );
    }

    let mut seen_seqs: Vec<(String, KeybindSequence)> = Vec::new();
    for spec in &specs {
        assert!(
            !spec.default_sequences.is_empty(),
            "Action '{}' must declare at least one default key sequence",
            spec.action_id
        );
        for raw in &spec.default_sequences {
            let parsed = KeybindSequence::parse(raw)
                .unwrap_or_else(|| panic!("Invalid sequence '{raw}' on '{}'", spec.action_id));
            for (prev_action, prev_seq) in &seen_seqs {
                if prev_action != &spec.action_id {
                    assert!(
                        !prev_seq.conflicts_with(&parsed),
                        "Intra-plugin keybind conflict between '{}' ({:?}) and '{}' ({:?})",
                        prev_action,
                        prev_seq,
                        spec.action_id,
                        parsed
                    );
                }
            }
            seen_seqs.push((spec.action_id.clone(), parsed));
        }
    }

    let compiled = CompiledPluginKeybinds::compile(&specs, &Default::default());
    let shell_kb = CompiledKeybinds::<ShellCommand>::default();
    let collisions = compiled.detect_shell_collisions(X_PLUGIN_ID, &shell_kb);
    assert!(
        collisions.is_empty(),
        "XPlugin keybind specs must not collide with ShellCommand defaults: {collisions:?}"
    );

    // 6. Standalone `rschan` root Cargo.toml must remain completely untouched by `bough-plugin-x`
    let ws_cargo = std::fs::read_to_string(crate_root.join("../../Cargo.toml")).expect("root toml");
    let rschan_section = ws_cargo.split("[package]").nth(1).unwrap_or("");
    assert!(
        !rschan_section.contains("bough-plugin-x"),
        "Standalone rschan must remain locked exclusively to ChanPlugin"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn default_shell_tracing_filter_enables_x_plugin_http_logs_without_leaking_cookies() {
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[derive(Clone, Default)]
    struct SharedLogBuf(Arc<Mutex<Vec<u8>>>);

    struct GuardWriter<'a>(std::sync::MutexGuard<'a, Vec<u8>>);
    impl Write for GuardWriter<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for SharedLogBuf {
        type Writer = GuardWriter<'a>;
        fn make_writer(&'a self) -> Self::Writer {
            GuardWriter(self.0.lock().expect("lock log buf"))
        }
    }

    let profile = bough_runtime::ShellProfile::multi_plugin("bough", "Bough");
    let filter_str = bough_runtime::default_tracing_filter(&profile);
    assert!(
        filter_str.contains("bough_plugin_x=info"),
        "Default shell tracing filter must include bough_plugin_x=info, got: {filter_str}"
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = vec![0u8; 4096];
            let _ = stream.read(&mut buf).await;
            let body = r#"[{"trends":[{"name":"RustLang","query":"RustLang","tweet_volume":4200}],"locations":[{"name":"Worldwide","woeid":1}]}]"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    let tmp = std::env::temp_dir().join(format!("bough_x_log_test_{}", addr.port()));
    let _ = std::fs::create_dir_all(&tmp);
    let cookies = bough_plugin_x::model::cookie_store::XCookieStore::load_from_path(
        tmp.join("cookies.json"),
    );
    cookies.import_from_raw_str(
        "Cookie: auth_token=super_secret_auth_tok_999; ct0=super_secret_csrf_888",
        false,
    );
    let endpoints = bough_plugin_x::client::XEndpoints::with_loopback_base(&format!("http://{addr}"));
    let ops = bough_plugin_x::client::GraphQlOpsRegistry::load_or_default(None);
    let limiter = bough_runtime::EndpointRateLimiter::default();
    limiter.set_enforce_rate_limits(false);
    let client = bough_plugin_x::client::XClient::new(
        endpoints,
        cookies,
        ops,
        limiter,
    );

    let log_buf = SharedLogBuf::default();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(filter_str))
        .with_ansi(false)
        .with_writer(log_buf.clone())
        .finish();

    let res = tracing::subscriber::with_default(subscriber, || {
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(
                bough_plugin_x::client::trends::fetch_place_trends(&client, 1),
            )
        })
    });
    assert!(res.is_ok(), "fetch_place_trends failed: {res:?}");
    let _ = server.await;
    let _ = std::fs::remove_dir_all(&tmp);

    let captured = String::from_utf8(log_buf.0.lock().expect("lock").clone()).expect("utf8");
    assert!(
        captured.contains("bough_plugin_x") && captured.contains("HTTP REQ") && captured.contains("HTTP RES"),
        "Expected bough_plugin_x HTTP REQ & HTTP RES tracing logs, got:\n{captured}"
    );
    assert!(
        !captured.contains("super_secret_auth_tok_999")
            && !captured.contains("super_secret_csrf_888"),
        "Tracing logs must never leak session cookie secrets:\n{captured}"
    );
}
