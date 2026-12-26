use std::collections::HashSet;
use std::path::{Path, PathBuf};

use scry_core::{CompiledKeybinds, CompiledPluginKeybinds, KeybindSequence, ShellCommand};
use scry_plugin_x::{XPlugin, X_PLUGIN_ID};
use scry_runtime::PluginCore;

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
    for marker in ["#![cfg(test)]", "#[cfg(test)]", "#[cfg(all(test"] {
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

    // 1. Zero `.unwrap(` or `.expect(` in all production code of `scry-plugin-x`, plus `scry-*` manifest bounds
    let x_manifest =
        std::fs::read_to_string(crate_root.join("Cargo.toml")).expect("scry-plugin-x Cargo.toml");
    assert!(x_manifest.contains("for scry"));
    assert!(x_manifest.contains("scry-core.workspace = true"));
    assert!(x_manifest.contains("scry-runtime.workspace = true"));
    assert!(x_manifest.contains("scry-iced = { workspace = true, optional = true }"));
    assert!(
        x_manifest
            .contains("scry-egui = { workspace = true, optional = true, default-features = false }")
    );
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
            "scry_iced",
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
            "scry_egui",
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

    // 5. SharedKeybind opt-in + unique XPlugin keybind registry + zero ShellCommand/SharedKeybind collisions
    let plugin = XPlugin::new();
    assert!(
        PluginCore::supports_shared_stream_keybinds(&plugin),
        "XPlugin must opt into SharedKeybind (`supports_shared_stream_keybinds() == true`)"
    );
    let specs = plugin.keybind_specs();
    let shared_specs = scry_core::default_stream_keybind_specs();
    let shared_ids: HashSet<&str> = shared_specs.iter().map(|s| s.action_id.as_str()).collect();
    for spec in &specs {
        assert!(
            !shared_ids.contains(spec.action_id.as_str()),
            "XPlugin::keybind_specs() must not duplicate SharedKeybind '{}'",
            spec.action_id
        );
    }

    let expected_unique_actions = [
        ("activate_quoted_post", "Alt+q", scry_core::KeybindScope::Tab),
        ("toggle_hide_reposts", "Alt+r", scry_core::KeybindScope::Tab),
        ("toggle_hide_before_op", "B", scry_core::KeybindScope::Tab),
        ("toggle_thread_mode", "v", scry_core::KeybindScope::Tab),
        ("load_more_focal", "m", scry_core::KeybindScope::Tab),
        ("load_more_selected", "M", scry_core::KeybindScope::Tab),
        ("prev_subtab", "[", scry_core::KeybindScope::Tab),
        ("next_subtab", "]", scry_core::KeybindScope::Tab),
        ("toggle_location_picker", "Alt+Shift+t", scry_core::KeybindScope::Tab),
        ("quote_focused_post", "Q", scry_core::KeybindScope::Tab),
        ("like_focused_post", "f", scry_core::KeybindScope::Tab),
        ("open_focused_author", "Alt+u", scry_core::KeybindScope::Tab),
        (
            "open_focused_author_background",
            "Alt+Shift+u",
            scry_core::KeybindScope::Tab,
        ),
        ("focus_x_search", "Alt+/", scry_core::KeybindScope::Tab),
        ("view_post_quotes", "Alt+Shift+q", scry_core::KeybindScope::Tab),
        ("bookmark_focused_post", "s", scry_core::KeybindScope::Tab),
        ("repost_focused_post", "R", scry_core::KeybindScope::Tab),
        ("toggle_pin_post", "p", scry_core::KeybindScope::Tab),
        (
            "toggle_composer_long_form",
            "Alt+m",
            scry_core::KeybindScope::Panel("x_composer".to_string()),
        ),
        (
            "reset_composer_to_new_post",
            "Alt+Shift+n",
            scry_core::KeybindScope::Panel("x_composer".to_string()),
        ),
    ];
    assert_eq!(
        specs.len(),
        expected_unique_actions.len(),
        "XPlugin::keybind_specs() must declare only X-unique actions (got {:?})",
        specs.iter().map(|s| &s.action_id).collect::<Vec<_>>()
    );
    for (expected_id, expected_seq, ref expected_scope) in expected_unique_actions {
        let found = specs
            .iter()
            .find(|s| s.action_id == expected_id)
            .unwrap_or_else(|| panic!("XPlugin::keybind_specs() missing '{expected_id}'"));
        assert_eq!(
            found.default_sequences,
            vec![expected_seq.to_string()],
            "Unexpected default sequence for '{expected_id}'"
        );
        assert_eq!(
            &found.scope, expected_scope,
            "Unexpected KeybindScope for '{expected_id}'"
        );
    }

    let mut combined_specs = specs.clone();
    combined_specs.extend(shared_specs);

    let mut seen_seqs: Vec<(String, scry_core::KeybindScope, KeybindSequence)> = Vec::new();
    for spec in &combined_specs {
        assert!(
            !spec.default_sequences.is_empty(),
            "Action '{}' must declare at least one default key sequence",
            spec.action_id
        );
        for raw in &spec.default_sequences {
            let parsed = KeybindSequence::parse(raw)
                .unwrap_or_else(|| panic!("Invalid sequence '{raw}' on '{}'", spec.action_id));
            for (prev_action, prev_scope, prev_seq) in &seen_seqs {
                let scopes_overlap = prev_scope == &spec.scope
                    || matches!(
                        (prev_scope, &spec.scope),
                        (scry_core::KeybindScope::AnyOpenPanel, scry_core::KeybindScope::Panel(_))
                            | (scry_core::KeybindScope::Panel(_), scry_core::KeybindScope::AnyOpenPanel)
                    );
                if prev_action != &spec.action_id && scopes_overlap {
                    assert!(
                        !prev_seq.conflicts_with(&parsed),
                        "Keybind conflict across XPlugin + SharedKeybind between '{}' ({:?}) and '{}' ({:?})",
                        prev_action,
                        prev_seq,
                        spec.action_id,
                        parsed
                    );
                }
            }
            seen_seqs.push((spec.action_id.clone(), spec.scope.clone(), parsed));
        }
    }

    let compiled = CompiledPluginKeybinds::compile(&combined_specs, &Default::default());
    let shell_kb = CompiledKeybinds::<ShellCommand>::default();
    let collisions = compiled.detect_shell_collisions(X_PLUGIN_ID, &shell_kb);
    assert!(
        collisions.is_empty(),
        "XPlugin + SharedKeybind specs must not collide with ShellCommand defaults: {collisions:?}"
    );

    // 6. Imageboard plugin (`scry-plugin-chan`) and standalone `scry-chan` binary must not depend on `scry-plugin-x`
    let chan_plugin_toml = std::fs::read_to_string(crate_root.join("../scry-plugin-chan/Cargo.toml"))
        .expect("scry-plugin-chan Cargo.toml");
    assert!(
        !chan_plugin_toml.contains("scry-plugin-x"),
        "scry-plugin-chan must remain independent of scry-plugin-x"
    );
    let scry_chan_toml =
        std::fs::read_to_string(crate_root.join("../scry-chan/Cargo.toml")).expect("scry-chan Cargo.toml");
    assert!(
        !scry_chan_toml.contains("scry-plugin-x") && !scry_chan_toml.contains("scry-plugin-notes"),
        "Standalone scry-chan must remain locked exclusively to ChanPlugin"
    );
    let scry_x_toml =
        std::fs::read_to_string(crate_root.join("../scry-x/Cargo.toml")).expect("scry-x Cargo.toml");
    assert!(
        !scry_x_toml.contains("scry-plugin-chan") && !scry_x_toml.contains("scry-plugin-notes"),
        "Standalone scry-x must remain locked exclusively to XPlugin"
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

    let profile = scry_runtime::ShellProfile::multi_plugin("scry", "scry");
    let filter_str = scry_runtime::default_tracing_filter(&profile);
    assert!(
        filter_str.contains("scry_plugin_x=info"),
        "Default shell tracing filter must include scry_plugin_x=info, got: {filter_str}"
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

    let tmp = scry_core::TestSandbox::new("scry_x_log_test");
    let cookies = scry_plugin_x::model::cookie_store::XCookieStore::load_from_path(
        tmp.join("cookies.json"),
    );
    cookies.import_from_raw_str(
        "Cookie: auth_token=super_secret_auth_tok_999; ct0=super_secret_csrf_888",
        false,
    );
    let endpoints = scry_plugin_x::client::XEndpoints::with_loopback_base(&format!("http://{addr}"));
    let ops = scry_plugin_x::client::GraphQlOpsRegistry::load_or_default(None);
    let limiter = scry_runtime::EndpointRateLimiter::default();
    limiter.set_enforce_rate_limits(false);
    let client = scry_plugin_x::client::XClient::new(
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
                scry_plugin_x::client::trends::fetch_place_trends(&client, 1),
            )
        })
    });
    assert!(res.is_ok(), "fetch_place_trends failed: {res:?}");
    let _ = server.await;
    drop(tmp);

    let captured = String::from_utf8(log_buf.0.lock().expect("lock").clone()).expect("utf8");
    assert!(
        captured.contains("scry_plugin_x") && captured.contains("HTTP REQ") && captured.contains("HTTP RES"),
        "Expected scry_plugin_x HTTP REQ & HTTP RES tracing logs, got:\n{captured}"
    );
    assert!(
        !captured.contains("super_secret_auth_tok_999")
            && !captured.contains("super_secret_csrf_888"),
        "Tracing logs must never leak session cookie secrets:\n{captured}"
    );
}

#[test]
fn shared_keybind_single_rebind_propagates_across_x_and_peer_plugins_and_open_x_composer_isolates_tab_shortcuts() {
    use scry_core::{
        ContainerViewMode, DomainKeyCode, DomainNamedKey, KeyPressInput, NavAction,
        STREAM_ACTION_OPEN_COMPOSER, STREAM_ACTION_TOP, ShellCommand,
    };
    use scry_plugin_x::model::post::{
        ConversationDisplayMode, ConversationThreadData, XAuthor, XPost,
    };
    use scry_plugin_x::X_COMPOSER_PANEL_KEY;
    use scry_runtime::{
        LogicalPanelId, PluginEvent, PluginOutcome, PluginPanelAction, PluginRouteMeta,
        PluginStateRef, PluginTask, PluginUpdateContext, RuntimeRouter, SettingsEvent, ShellAction,
        ShellCore, ShellSettingsMessage,
    };

    const PEER_NOTES_ID: &str = "notes";

    #[derive(Default)]
    struct PeerNotesPlugin {
        last_action_log: Option<String>,
    }

    impl PluginCore for PeerNotesPlugin {
        type Route = String;
        type Settings = ();
        type Message = ();
        type TabState = ();

        fn id(&self) -> &'static str {
            PEER_NOTES_ID
        }

        fn name(&self) -> &'static str {
            "Workspace Notes"
        }

        fn supports_shared_stream_keybinds(&self) -> bool {
            true
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("notes://{route}")),
                default_title: format!("Note: {route}"),
                icon: "📝".to_string(),
                display_type: "Note".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("notes://")?;
            Some((
                NavAction::FocusOrOpen {
                    route: slug.to_string(),
                    title: format!("Note: {slug}"),
                    focus: true,
                },
                PluginTask::none(),
            ))
        }

        fn update(
            &mut self,
            _ctx: PluginUpdateContext,
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            PluginOutcome::none()
        }

        fn on_event(
            &mut self,
            _ctx: PluginUpdateContext,
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
            event: PluginEvent<Self::Route>,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            if let PluginEvent::KeybindAction(act) = event {
                self.last_action_log = Some(act);
            }
            PluginOutcome::none()
        }
    }

    let router = RuntimeRouter::new()
        .with_plugin(XPlugin::new())
        .with_plugin(PeerNotesPlugin::default());
    let (_sandbox, mut shell) = ShellCore::sandboxed("x_notes_shared_and_panel_isolation", router);
    shell.set_settle_capture(false);

    // 1. Open X thread tab and seed 2 posts so we can observe stream_top, f, s, v, R, Q, 1-4
    let _ = shell.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://x.com/rustlang/status/200".to_string()),
    });
    let x_tid = shell
        .workspace()
        .focused_window()
        .and_then(|w| w.active_tab_id())
        .expect("x_tid");
    if let Some(tabs) = shell.router_mut().plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID) {
        let tab = tabs.entry_or_default(x_tid, false);
        let mk_post = |sid: u64, handle: &str, txt: &str| XPost {
            status_id: sid,
            author: XAuthor {
                rest_id: format!("u_{sid}"),
                name: handle.to_string(),
                handle: handle.to_string(),
                avatar_url: None,
                bio: String::new(),
                verified: false,
                protected: false,
            },
            text: txt.to_string(),
            is_note_tweet: false,
            created_at_unix: 1_700_000_000,
            created_at_display: String::new(),
            in_reply_to_status_id: None,
            in_reply_to_handle: None,
            in_reply_to_user_id: None,
            reposted_by: None,
            media: Vec::new(),
            quoted_post: None,
            poll: None,
            community_note: None,
            reply_count: 0,
            repost_count: 0,
            like_count: 0,
            bookmark_count: 0,
            view_count: None,
            liked: false,
            reposted: false,
            bookmarked: false,
            possibly_sensitive: false,
            is_tombstone: false,
            deleted: false,
        };
        tab.set_thread(Some(ConversationThreadData {
            focal_status_id: 200,
            ancestors: vec![mk_post(100, "anc", "Ancestor")],
            focal_post: Some(mk_post(200, "rustlang", "Focal")),
            replies: Vec::new(),
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        }));
        tab.loading = false;
        tab.stream.focused_idx = 1;
    }

    // Rebind SharedKeybind `stream_top` from `g` -> `Ctrl+ArrowUp` and `open_composer` from `a` -> `Ctrl+Shift+a`!
    let _ = shell.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetStreamKeybind {
            action_id: STREAM_ACTION_TOP.to_string(),
            raw_csv: "Ctrl+ArrowUp".to_string(),
        },
        false,
    )));
    let _ = shell.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetStreamKeybind {
            action_id: STREAM_ACTION_OPEN_COMPOSER.to_string(),
            raw_csv: "Ctrl+Shift+m".to_string(),
        },
        false,
    )));

    // Old `g` must not move X stream to top; new `Ctrl+ArrowUp` jumps X stream to idx 0!
    let _ = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| s.stream.focused_idx),
        Some(1)
    );
    let _ = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::ArrowUp, DomainKeyCode::ArrowUp).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .map(|s| s.stream.focused_idx),
        Some(0),
        "Single SharedKeybind rebind on stream_top must govern XPlugin"
    );

    // Open a NotesPlugin tab (`notes://welcome`) -> same rebound `Ctrl+ArrowUp` and `Ctrl+Shift+a` govern NotesPlugin too!
    let _ = shell.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::NewTab,
    });
    let _ = shell.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("notes://welcome".to_string()),
    });
    let _ = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::ArrowUp, DomainKeyCode::ArrowUp).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .router()
            .plugin::<PeerNotesPlugin>(PEER_NOTES_ID)
            .and_then(|n| n.last_action_log.as_deref()),
        Some(STREAM_ACTION_TOP),
        "Single SharedKeybind rebind on stream_top must also govern NotesPlugin"
    );
    let _ = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("M", DomainKeyCode::KeyM)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .router()
            .plugin::<PeerNotesPlugin>(PEER_NOTES_ID)
            .and_then(|n| n.last_action_log.as_deref()),
        Some(STREAM_ACTION_OPEN_COMPOSER),
        "Single SharedKeybind rebind on open_composer must also govern NotesPlugin"
    );

    // 2. Dock open `XComposer` (`"x_composer"`) and test PanelKeybind isolation over Notes, UnifiedFeed, and Blank tabs!
    let _ = shell.dispatch(ShellAction::PanelAction {
        plugin_id: X_PLUGIN_ID.to_string(),
        action: PluginPanelAction::Open {
            panel_key: X_COMPOSER_PANEL_KEY.to_string(),
            pin_to_tab: None,
        },
    });
    let composer_pid = LogicalPanelId::workspace(X_PLUGIN_ID, X_COMPOSER_PANEL_KEY);
    assert!(
        shell
            .dockable_panels()
            .get(&composer_pid)
            .is_some_and(|p| p.is_open)
    );

    // Currently on Notes tab (`notes://quick-note-1`): press XPlugin single-letter tab keys `f`, `s`, `v`, `1`..`4`, `R`, `Q`
    let assert_x_tab_untouched = |shell: &ShellCore, label: &str| {
        let x_tab = shell
            .router()
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .expect("x_tab");
        let focused_p = x_tab.find_post(100).expect("p100");
        assert!(!focused_p.liked, "`f` leaked onto X tab while viewing {label}");
        assert!(
            !focused_p.bookmarked,
            "`s` leaked onto X tab while viewing {label}"
        );
        assert_eq!(
            x_tab.display_mode(),
            ConversationDisplayMode::FlatChronological,
            "`v` leaked onto X tab while viewing {label}"
        );
        assert!(
            x_tab.pending_repost_confirm.is_none(),
            "`R` leaked onto X tab while viewing {label}"
        );
        assert_eq!(
            shell
                .router()
                .plugin::<XPlugin>(X_PLUGIN_ID)
                .map(|c| c.composer.normal.draft.target.chip_label()),
            Some("New Post".to_string()),
            "`Q` leaked onto XComposer target while viewing {label}"
        );
    };

    let send_x_tab_keys = |shell: &mut ShellCore| {
        for (ch, code, shift) in [
            ("f", DomainKeyCode::KeyF, false),
            ("s", DomainKeyCode::KeyS, false),
            ("v", DomainKeyCode::KeyV, false),
            ("1", DomainKeyCode::Digit1, false),
            ("2", DomainKeyCode::Digit2, false),
            ("3", DomainKeyCode::Digit3, false),
            ("4", DomainKeyCode::Digit4, false),
            ("R", DomainKeyCode::KeyR, true),
            ("Q", DomainKeyCode::KeyQ, true),
        ] {
            let mut inp = KeyPressInput::char(ch, code);
            if shift {
                inp = inp.with_shift();
            }
            let _ = shell.dispatch(ShellAction::KeyPressed {
                window_id: None,
                input: inp,
                is_input_focused: false,
            });
        }
    };

    // Over NotesPlugin tab:
    send_x_tab_keys(&mut shell);
    assert_x_tab_untouched(&shell, "NotesPlugin");

    // Over Blank tab:
    let _ = shell.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::NewTab,
    });
    send_x_tab_keys(&mut shell);
    assert_x_tab_untouched(&shell, "Blank");

    // Over UnifiedFeed container tab:
    let _ = shell.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::NewContainer,
    });
    let cid = shell
        .workspace()
        .focused_window()
        .and_then(|w| w.active_tab_id())
        .expect("cid");
    let _ = shell.dispatch(ShellAction::SetContainerViewMode {
        container_id: cid,
        mode: ContainerViewMode::UnifiedFeed,
    });
    send_x_tab_keys(&mut shell);
    assert_x_tab_untouched(&shell, "UnifiedFeed");

    // Meanwhile, PanelKeybind `Alt+m` (`Panel("x_composer")`) and SharedKeybind `AnyOpenPanel`
    // (`Alt+v`, `Alt+a`, `Ctrl+Enter`, `Ctrl+s`) STILL control XComposer over the non-X tab!
    let _ = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt(),
        is_input_focused: true,
    });
    assert!(
        shell
            .router()
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .is_some_and(|c| c.composer.normal.draft.long_form),
        "Alt+m PanelKeybind must toggle XComposer long_form over non-X tab"
    );
    let fx_paste = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("v", DomainKeyCode::KeyV).with_alt(),
        is_input_focused: true,
    });
    assert!(
        !fx_paste.clipboard_reads.is_empty(),
        "Alt+v AnyOpenPanel SharedKeybind must trigger XComposer clipboard read over non-X tab"
    );
    let fx_attach = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("a", DomainKeyCode::KeyA).with_alt(),
        is_input_focused: true,
    });
    assert!(
        !fx_attach.file_dialogs.is_empty(),
        "Alt+a AnyOpenPanel SharedKeybind must trigger XComposer file dialog over non-X tab"
    );
    let _ = shell.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter).with_ctrl(),
        is_input_focused: true,
    });
    assert!(
        shell
            .router()
            .plugin::<XPlugin>(X_PLUGIN_ID)
            .and_then(|c| c.composer.normal.status_error.as_deref())
            .is_some(),
        "Ctrl+Enter AnyOpenPanel SharedKeybind must reach XComposer submit validation over non-X tab"
    );
}

#[test]
fn x_async_media_tasks_never_call_sync_store_writes_directly() {
    let media_tasks_src = include_str!("../src/core/media_tasks.rs");
    for banned in [".write_thumb_bytes(", ".write_orig_bytes("] {
        assert!(
            !media_tasks_src.contains(banned),
            "crates/scry-plugin-x/src/core/media_tasks.rs must use `write_*_bytes_async` (spawn_blocking) instead of sync `{banned}`"
        );
    }
}
