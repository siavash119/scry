//! End-to-end integration tests for Milestone 1 (`AgentBridge`):
//! - `ShellCore::handle_ipc_rpc` strict `PrivateTab` / `PrivateWindow` invisibility and named `Container` opening
//! - Live `0600` Unix socket RPC + cross-toolkit auto-discovery (`send_ipc_rpc_discover`)
//! - Built-in stdio MCP JSON-RPC 2.0 server (`run_mcp_stdio_server`) over `NotesPlugin`

#![cfg(feature = "notes")]

use scry_core::{ShellSettings, ShellTabKind, TabModifyOp, TestSandbox, WindowGeometry};
use scry_plugin_notes::NotesPlugin;
#[cfg(unix)]
use scry_runtime::{
    AgentIpcTabsResponse, IpcIncoming, bind_ipc_listener, query_live_gui_tabs,
    send_ipc_rpc_discover,
};
use scry_runtime::{
    AgentArchiveEntry, AgentDocument, AgentSearchHit, IpcRpcRequest, IpcRpcResponse, RuntimeRouter,
    RuntimeWindowId, ShellBoot, ShellCore, ShellProfile, run_mcp_stdio_server,
};
use serde_json::Value;

#[test]
fn test_ipc_rpc_strict_private_invisibility_and_named_container_open() {
    let sandbox = TestSandbox::new("agent_bridge_ipc_privacy");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));

    let win1 = core
        .workspace()
        .focused_id()
        .expect("initial focused window");

    // Open a normal note tab and a private tab inside win1.
    let (open_resp, _) = core.handle_ipc_rpc(IpcRpcRequest::OpenUrls {
        urls: vec!["note:welcome".to_string()],
        container_title: None,
        background: false,
    });
    assert!(matches!(open_resp, IpcRpcResponse::Opened { .. }));

    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: true,
            select: true,
        },
    );

    // Also open a dedicated PrivateWindow.
    let priv_win = RuntimeWindowId::unique();
    let mut priv_tree = scry_core::TabTree::new_private_window();
    priv_tree.bump_next_id(core.workspace().next_tab_id());
    priv_tree.add_private_tab(None, "Secret".to_string(), ShellTabKind::Blank);
    let _ = core.workspace_mut().open_window(
        priv_win,
        priv_tree,
        WindowGeometry::default(),
        true,
    );

    // 1. Focused window is a PrivateWindow -> GetActiveTab MUST return None.
    let (active_resp, _) = core.handle_ipc_rpc(IpcRpcRequest::GetActiveTab);
    assert_eq!(active_resp, IpcRpcResponse::ActiveTab { tab: None });

    // 2. Focus win1 where the active tab is a PrivateTab -> GetActiveTab MUST still return None.
    let _ = core.workspace_mut().focus_window(win1);
    let (active_resp2, _) = core.handle_ipc_rpc(IpcRpcRequest::GetActiveTab);
    assert_eq!(active_resp2, IpcRpcResponse::ActiveTab { tab: None });

    // 3. ListTabs MUST exclude both the PrivateTab in win1 and the entire PrivateWindow.
    let (list_resp, _) = core.handle_ipc_rpc(IpcRpcRequest::ListTabs);
    match list_resp {
        IpcRpcResponse::Tabs { tabs } => {
            assert!(
                tabs.iter().any(|t| t.url == "notes://welcome"),
                "non-private notes://welcome tab must be visible: {tabs:?}"
            );
            assert!(
                !tabs.iter().any(|t| t.title == "Secret"),
                "PrivateWindow tabs must never leak into ListTabs: {tabs:?}"
            );
            assert!(
                !tabs.iter().any(|t| t.window_id == priv_win.as_u64()),
                "PrivateWindow ID must never appear in ListTabs: {tabs:?}"
            );
        }
        other => panic!("expected Tabs response, got {other:?}"),
    }

    // 4. OpenUrls with container_title opens a named Container with both child tabs in win1.
    let (cont_resp, _) = core.handle_ipc_rpc(IpcRpcRequest::OpenUrls {
        urls: vec!["note:alpha".to_string(), "note:beta".to_string()],
        container_title: Some("Research".to_string()),
        background: false,
    });
    match cont_resp {
        IpcRpcResponse::Opened {
            urls,
            container_title,
        } => {
            assert_eq!(urls.len(), 2);
            assert_eq!(container_title.as_deref(), Some("Research"));
        }
        other => panic!("expected Opened response, got {other:?}"),
    }

    let (after_list, _) = core.handle_ipc_rpc(IpcRpcRequest::ListTabs);
    match after_list {
        IpcRpcResponse::Tabs { tabs } => {
            let cont = tabs
                .iter()
                .find(|t| t.is_container && t.title == "Research")
                .expect("Research container must exist");
            let children: Vec<&str> = tabs
                .iter()
                .filter(|t| t.parent_tab_id == Some(cont.tab_id))
                .map(|t| t.url.as_str())
                .collect();
            assert_eq!(children, vec!["notes://alpha", "notes://beta"]);
        }
        other => panic!("expected Tabs response, got {other:?}"),
    }
}

#[cfg(unix)]
#[tokio::test]
async fn test_live_unix_ipc_rpc_0600_socket_and_cross_toolkit_discovery() {
    use std::os::unix::fs::PermissionsExt;

    let sandbox = TestSandbox::new("agent_bridge_unix_rpc");
    let egui_profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox)
        .with_toolkit_id("egui")
        .with_ipc_enabled(true);
    let iced_profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox)
        .with_toolkit_id("iced")
        .with_ipc_enabled(true);

    let listener = bind_ipc_listener(&egui_profile.runtime_socket_path)
        .await
        .expect("bind egui socket");
    let mode = std::fs::metadata(&egui_profile.runtime_socket_path)
        .expect("socket metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "Unix IPC socket must be owner-only 0600");

    let server = tokio::spawn(async move {
        if let Some(IpcIncoming::Rpc { request, reply }) = listener.next_incoming().await {
            assert_eq!(request, IpcRpcRequest::ListTabs);
            reply.send(IpcRpcResponse::Tabs {
                tabs: vec![scry_runtime::AgentTabInfo {
                    window_id: 1,
                    tab_id: 42,
                    parent_tab_id: None,
                    plugin_id: Some("notes".to_string()),
                    url: "note:welcome".to_string(),
                    title: "Welcome".to_string(),
                    is_active: true,
                    is_container: false,
                }],
            });
        }
    });

    // Client starts from the `iced` profile (no iced socket bound) and auto-discovers `egui`!
    let client_profile = iced_profile.clone();
    let discovered = tokio::task::spawn_blocking(move || {
        send_ipc_rpc_discover(&client_profile, &IpcRpcRequest::ListTabs)
    })
    .await
    .expect("join discovery");
    server.await.expect("server task");

    let (toolkit, resp) = discovered.expect("must discover live egui socket");
    assert_eq!(toolkit, "egui");
    match resp {
        IpcRpcResponse::Tabs { tabs } => {
            assert_eq!(tabs.len(), 1);
            assert_eq!(tabs[0].tab_id, 42);
        }
        other => panic!("unexpected RPC reply: {other:?}"),
    }

    // With no listener running on a fresh sandbox, query_live_gui_tabs returns gui_running: false.
    let empty_sandbox = TestSandbox::new("agent_bridge_no_gui");
    let empty_profile =
        ShellProfile::sandboxed("scry", "scry", false, &empty_sandbox).with_ipc_enabled(true);
    let no_gui: AgentIpcTabsResponse = query_live_gui_tabs(&empty_profile, false, None);
    assert!(!no_gui.gui_running);
    assert!(no_gui.tabs.is_empty());
}

#[test]
fn test_mcp_stdio_end_to_end_notes_archive_search_and_read() {
    let sandbox = TestSandbox::new("agent_bridge_mcp_notes");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();
    let ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&ctx.plugin_data_dir).expect("create notes data dir");
    std::fs::write(
        ctx.plugin_data_dir.join("gpu-research.json"),
        r#"{
            "slug": "gpu-research",
            "title": "GPU Research Notes",
            "author": "alice",
            "paragraphs": ["Benchmarking wgpu mipmaps", "Sway floating dialog notes"],
            "updated_unix": 1775000000,
            "cross_links": []
        }"#,
    )
    .expect("write note json");

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"scry_archive_list","arguments":{"plugin":"notes"}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"scry_search","arguments":{"query":"mipmaps","scope":"archive"}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"scry_read","arguments":{"url":"note:gpu-research","limit":1,"offset":1}}}"#,
        "\n"
    );
    let mut reader = std::io::Cursor::new(input.as_bytes());
    let mut out: Vec<u8> = Vec::new();
    run_mcp_stdio_server(&router, &profile, &shell_settings, &mut reader, &mut out)
        .expect("run mcp server");

    let lines: Vec<Value> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid json"))
        .collect();
    assert_eq!(lines.len(), 3);

    let archives: Vec<AgentArchiveEntry> =
        serde_json::from_str(lines[0]["result"]["content"][0]["text"].as_str().unwrap())
            .expect("archives");
    assert!(
        archives.iter().any(|a| a.url == "note:gpu-research"),
        "expected note:gpu-research in archives: {archives:?}"
    );

    let hits: Vec<AgentSearchHit> =
        serde_json::from_str(lines[1]["result"]["content"][0]["text"].as_str().unwrap())
            .expect("hits");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].plugin_id, "notes");

    let doc: AgentDocument =
        serde_json::from_str(lines[2]["result"]["content"][0]["text"].as_str().unwrap())
            .expect("doc");
    assert_eq!(doc.total_items, 2);
    assert_eq!(doc.items.len(), 1);
    assert_eq!(doc.items[0].text, "Sway floating dialog notes");
}

#[test]
fn test_cross_plugin_agent_bridge_fanout_and_cli_subcommand_dispatch() {
    let sandbox = TestSandbox::new("agent_bridge_cross_plugin_fanout");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    // Seed a note in NotesPlugin's sandbox data dir.
    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("fanout-test.json"),
        r#"{
            "slug": "fanout-test",
            "title": "Cross-Plugin Fanout",
            "author": "alice",
            "paragraphs": ["Unified agent query smoke test"],
            "updated_unix": 1775000100,
            "cross_links": []
        }"#,
    )
    .expect("write note");

    let mut router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    #[cfg(feature = "chan")]
    {
        router = router.with_plugin(scry_plugin_chan::ChanCore::new_plugin());
    }
    #[cfg(feature = "x")]
    {
        router = router.with_plugin(scry_plugin_x::XPlugin::new());
    }
    #[cfg(feature = "reddit")]
    {
        router = router.with_plugin(scry_plugin_reddit::RedditPlugin::new());
    }

    // 1. Cross-plugin archive list & search fan-out succeeds cleanly even when other plugins have empty archives.
    let archives = router
        .agent_list_archives(
            &profile,
            &shell_settings,
            &scry_runtime::AgentArchiveListOptions::default(),
        )
        .expect("cross-plugin archive list");
    assert!(archives.iter().any(|a| a.url == "note:fanout-test"));

    let hits = router
        .agent_search(
            &profile,
            &shell_settings,
            &scry_runtime::AgentSearchOptions {
                query: "Unified agent query".to_string(),
                scope: scry_runtime::AgentSearchScope::Archive,
                plugin: None,
                target: None,
                limit: 10,
            },
        )
        .expect("cross-plugin archive search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].plugin_id, "notes");

    // 2. Top-level CLI dispatch (`fetch --json`, `search --json`, `archive list --json`, `tabs --json`) succeeds.
    assert!(
        router
            .execute_shell_cli(
                &profile,
                &shell_settings,
                "fetch",
                &["note:fanout-test".to_string(), "--json".to_string()],
            )
            .is_ok()
    );
    assert!(
        router
            .execute_shell_cli(
                &profile,
                &shell_settings,
                "search",
                &["Unified".to_string(), "--json".to_string()],
            )
            .is_ok()
    );
    assert!(
        router
            .execute_shell_cli(
                &profile,
                &shell_settings,
                "archive",
                &["list".to_string(), "--json".to_string()],
            )
            .is_ok()
    );
    assert!(
        router
            .execute_shell_cli(&profile, &shell_settings, "tabs", &["--json".to_string()])
            .is_ok()
    );
}
