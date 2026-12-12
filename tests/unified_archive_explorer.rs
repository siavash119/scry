//! End-to-end integration tests for Milestone 2: Unified Cross-Plugin Archive Explorer (`scry://archive`).

#![cfg(feature = "notes")]

use scry_core::{DomainKeyCode, DomainNamedKey, KeyPressInput, ShellSettings, TestSandbox};
use scry_plugin_notes::NotesPlugin;
use scry_runtime::{
    ActiveSurface, AgentDocument, ArchiveExplorerAction, ArchiveExportFormat, HostEffects,
    RuntimeRouter, SettingsPickerKind, ShellAction, ShellBoot, ShellCore, ShellProfile,
};

async fn drain_shell_tasks(core: &mut ShellCore<RuntimeRouter>, mut fx: HostEffects) {
    while !fx.shell_tasks.is_empty() {
        let tasks = std::mem::take(&mut fx.shell_tasks);
        let mut next_fx = HostEffects::none();
        for task in tasks {
            let action = task.await;
            next_fx.merge(core.dispatch(action));
        }
        fx = next_fx;
    }
}

#[tokio::test]
async fn test_unified_archive_explorer_shortcut_url_routing_filtering_and_two_step_delete() {
    let sandbox = TestSandbox::new("unified_archive_explorer");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    // Seed two notes in the sandbox data directory.
    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("alpha-guide.json"),
        r#"{
            "slug": "alpha-guide",
            "title": "Alpha Wayland Guide",
            "author": "alice",
            "paragraphs": ["Sway floating dialog configuration"],
            "updated_unix": 1775000200,
            "cross_links": []
        }"#,
    )
    .expect("write alpha");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("beta-bench.json"),
        r#"{
            "slug": "beta-bench",
            "title": "Beta Benchmark",
            "author": "alice",
            "paragraphs": ["wgpu mipmap numbers"],
            "updated_unix": 1775000100,
            "cross_links": []
        }"#,
    )
    .expect("write beta");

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

    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    core.set_settle_capture(true);

    // 1. Pressing `Ctrl+Shift+a` fires `ShellCommand::OpenArchive` and opens `scry://archive`.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("A", DomainKeyCode::KeyA)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    let _ = core.settle().await;
    let frame = core.frame();
    assert!(
        matches!(
            frame.windows.first().map(|w| &w.active_surface),
            Some(ActiveSurface::ArchiveTab { .. })
        ),
        "Ctrl+Shift+a must open ActiveSurface::ArchiveTab"
    );
    assert!(
        core.archive_explorer()
            .entries
            .iter()
            .any(|e| e.thread_id == "alpha-guide")
    );
    assert!(
        core.archive_explorer()
            .entries
            .iter()
            .any(|e| e.thread_id == "beta-bench")
    );

    // 2. Query filtering narrows live entries off-thread and drops stale request_gen completions.
    let stale_gen = core.archive_explorer().request_gen;
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetQuery("Wayland".to_string()),
    });
    let _ = core.settle().await;
    assert_eq!(core.archive_explorer().entries.len(), 1);
    assert_eq!(core.archive_explorer().entries[0].thread_id, "alpha-guide");
    // Delivering a stale completion from an older request_gen must be ignored!
    let _ = core.dispatch(ShellAction::ArchiveExplorerLoaded {
        request_gen: stale_gen,
        result: Ok(Vec::new()),
    });
    assert_eq!(
        core.archive_explorer().entries.len(),
        1,
        "stale request_gen completion must not overwrite newer ArchiveExplorer entries"
    );

    // 3. Clearing query and navigating directly via URL `scry://archive/notes` reuses the tab and sets plugin filter,
    //    then navigating back to `scry://archive` clears the plugin filter back to `None`.
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetQuery(String::new()),
    });
    let _ = core.settle().await;
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("scry://archive/notes".to_string()),
    });
    let _ = core.settle().await;
    assert_eq!(
        core.archive_explorer().plugin_filter.as_deref(),
        Some("notes")
    );
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("scry://archive".to_string()),
    });
    let _ = core.settle().await;
    assert_eq!(core.archive_explorer().plugin_filter, None);

    // 3b. Mouseless keyboard navigation (`j` / `k` / `D`) inside `scry://archive`.
    assert_eq!(core.archive_explorer().focused_idx(), 0);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(core.archive_explorer().focused_idx(), 1);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("k", DomainKeyCode::KeyK),
        is_input_focused: false,
    });
    assert_eq!(core.archive_explorer().focused_idx(), 0);

    // 3c. Headless Iced & egui view smoke checks over the live ArchiveExplorerState.
    #[cfg(feature = "iced")]
    {
        #[derive(Clone)]
        #[allow(dead_code)]
        enum SmokeMsg {
            Action(ArchiveExplorerAction),
            Stream(scry_iced::VirtualStreamMessage<()>),
        }
        let ctrl = scry_iced::VirtualStreamController::new();
        let cache = scry_iced::MediaCache::new();
        let _el = scry_iced::view_archive_explorer(
            core.archive_explorer(),
            &ctrl,
            &cache,
            scry_iced::DARK_PALETTE,
            800.0,
            false,
            SmokeMsg::Action,
            SmokeMsg::Stream,
        );
    }
    #[cfg(feature = "egui")]
    {
        let ctx = egui::Context::default();
        let state_snapshot = core.archive_explorer().clone();
        let palette = scry_egui::DARK_PALETTE;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = scry_egui::show_archive_explorer(ui, &state_snapshot, &palette);
        });
        out.textures_delta.clear();
    }

    // 4. Two-step delete: Cancel preserves file, Confirm deletes file and refreshes list.
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::RequestDelete {
            plugin_id: "notes".to_string(),
            site: "notes".to_string(),
            container: "workspace".to_string(),
            thread_id: "beta-bench".to_string(),
            title: "Beta Benchmark".to_string(),
        },
    });
    assert!(core.archive_explorer().pending_delete.is_some());
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::CancelDelete,
    });
    assert!(core.archive_explorer().pending_delete.is_none());
    assert!(notes_ctx.plugin_data_dir.join("beta-bench.json").is_file());

    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::RequestDelete {
            plugin_id: "notes".to_string(),
            site: "notes".to_string(),
            container: "workspace".to_string(),
            thread_id: "beta-bench".to_string(),
            title: "Beta Benchmark".to_string(),
        },
    });
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::ConfirmDelete,
    });
    let _ = core.settle().await;
    assert!(!notes_ctx.plugin_data_dir.join("beta-bench.json").is_file());
    assert!(
        !core
            .archive_explorer()
            .entries
            .iter()
            .any(|e| e.thread_id == "beta-bench")
    );

    // 5. Opening an archive entry opens its tab cleanly.
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::OpenEntry {
            url: "note:alpha-guide".to_string(),
            background: false,
        },
    });
    let after_open = core.frame();
    assert!(matches!(
        after_open.windows.first().map(|w| &w.active_surface),
        Some(ActiveSurface::PluginTab { route, .. }) if route.plugin_id == "notes"
    ));
}

#[tokio::test]
async fn test_archive_explorer_body_search_toggle_off_thread_hits_and_activate() {
    let sandbox = TestSandbox::new("archive_body_search");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    // Seed a note whose distinctive phrase appears ONLY in the body, not in the title or slug.
    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("signal-note.json"),
        r#"{
            "slug": "signal-note",
            "title": "Signal Telemetry Overview",
            "author": "alice",
            "paragraphs": [
                "Introductory overview paragraph.",
                "Contains distinctive zirconium-quasar-9182 phrase in body."
            ],
            "updated_unix": 1775000300,
            "cross_links": []
        }"#,
    )
    .expect("write signal note");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("decoy-note.json"),
        r#"{
            "slug": "decoy-note",
            "title": "Decoy Hardware Notes",
            "author": "alice",
            "paragraphs": ["Unrelated thermal readings."],
            "updated_unix": 1775000200,
            "cross_links": []
        }"#,
    )
    .expect("write decoy note");

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, boot_fx) = ShellCore::boot(ShellBoot::new(profile, router));
    drain_shell_tasks(&mut core, boot_fx).await;

    // Open `scry://archive`.
    let fx = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("scry://archive".to_string()),
    });
    drain_shell_tasks(&mut core, fx).await;

    // 1. With `search_bodies == false`, querying the body-only phrase must not activate body search.
    let fx = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetQuery("zirconium-quasar-9182".to_string()),
    });
    drain_shell_tasks(&mut core, fx).await;
    assert!(!core.archive_explorer().search_bodies);
    assert!(!core.archive_explorer().is_body_search_active());
    assert!(core.archive_explorer().body_hits.is_empty());

    // 2. Toggle body search ON, drain `HostEffects::shell_tasks`, and verify off-thread hits.
    let fx = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::ToggleSearchBodies,
    });
    assert!(core.archive_explorer().search_bodies);
    assert!(core.archive_explorer().is_body_search_active());
    assert!(
        !fx.shell_tasks.is_empty(),
        "ToggleSearchBodies with non-empty query must enqueue an off-thread body search task"
    );
    drain_shell_tasks(&mut core, fx).await;

    assert!(core.archive_explorer().is_body_search_active());
    assert_eq!(core.archive_explorer().body_hits.len(), 1);
    let hit = &core.archive_explorer().body_hits[0];
    assert_eq!(hit.url, "note:signal-note");
    assert_eq!(hit.title, "Signal Telemetry Overview");
    assert!(
        hit.snippet.contains("zirconium-quasar-9182"),
        "body hit snippet must contain the matched body phrase, got: {}",
        hit.snippet
    );

    // 3. `SharedStreamAction::Activate` (Enter) opens the focused body hit URL.
    let fx = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: false,
    });
    drain_shell_tasks(&mut core, fx).await;
    let frame = core.frame();
    assert!(matches!(
        frame.windows.first().map(|w| &w.active_surface),
        Some(ActiveSurface::PluginTab { route, .. })
            if route.plugin_id == "notes" && route.uri.contains("signal-note")
    ));

    // 4. Return to `scry://archive` and toggle `ToggleSearchBodies` OFF:
    //    `body_hits` clears and normal `entries` reload.
    let fx = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("scry://archive".to_string()),
    });
    drain_shell_tasks(&mut core, fx).await;

    let fx = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::ToggleSearchBodies,
    });
    drain_shell_tasks(&mut core, fx).await;
    assert!(!core.archive_explorer().search_bodies);
    assert!(!core.archive_explorer().is_body_search_active());
    assert!(core.archive_explorer().body_hits.is_empty());

    let fx = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetQuery(String::new()),
    });
    drain_shell_tasks(&mut core, fx).await;
    assert!(
        core.archive_explorer()
            .entries
            .iter()
            .any(|e| e.thread_id == "signal-note")
    );
    assert!(
        core.archive_explorer()
            .entries
            .iter()
            .any(|e| e.thread_id == "decoy-note")
    );
}

#[tokio::test]
async fn test_archive_explorer_markdown_and_json_export_via_shell_core() {
    let sandbox = TestSandbox::new("archive_export_core");
    let mut profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("export-target.json"),
        r#"{
            "slug": "export-target",
            "title": "Exportable Research Note",
            "author": "alice",
            "paragraphs": [
                "First paragraph about zero-copy buffers.",
                "Second paragraph with benchmark conclusions."
            ],
            "updated_unix": 1775000400,
            "cross_links": []
        }"#,
    )
    .expect("write export-target note");

    // Keep all paths inside `TestSandbox`, but allow native file picker intent emission so we can
    // assert `SettingsPickerKind::ExportArchiveAs` and drive `ShellAction::ArchiveExportPicked`.
    profile.is_sandboxed = false;

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, boot_fx) = ShellCore::boot(ShellBoot::new(profile, router));
    drain_shell_tasks(&mut core, boot_fx).await;

    let fx = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("scry://archive".to_string()),
    });
    drain_shell_tasks(&mut core, fx).await;

    // 1. Markdown export via `ExportEntry` -> `SettingsPickerKind::ExportArchiveAs` -> `ArchiveExportPicked`.
    let fx = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::ExportEntry {
            url: "note:export-target".to_string(),
            title: "Exportable Research Note".to_string(),
            format: ArchiveExportFormat::Markdown,
        },
    });
    assert!(
        fx.settings_pickers.iter().any(|p| matches!(
            p,
            SettingsPickerKind::ExportArchiveAs {
                url,
                format: ArchiveExportFormat::Markdown,
                ..
            } if url == "note:export-target"
        )),
        "ExportEntry(Markdown) must emit SettingsPickerKind::ExportArchiveAs"
    );

    let md_dest = sandbox.path().join("exports").join("research-note.md");
    let fx = core.dispatch(ShellAction::ArchiveExportPicked {
        url: "note:export-target".to_string(),
        format: ArchiveExportFormat::Markdown,
        path: Some(md_dest.clone()),
    });
    drain_shell_tasks(&mut core, fx).await;

    assert!(md_dest.is_file(), "exported Markdown file must exist");
    let md_content = std::fs::read_to_string(&md_dest).expect("read exported markdown");
    assert!(
        md_content.contains("# Exportable Research Note"),
        "exported Markdown must contain '# ' heading, got:\n{md_content}"
    );
    assert!(md_content.contains("First paragraph about zero-copy buffers."));
    assert!(md_content.contains("Second paragraph with benchmark conclusions."));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&md_dest)
            .expect("stat exported markdown")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "exported Markdown must be written with 0600 mode");
    }
    let md_status = core
        .archive_explorer()
        .status_message
        .as_deref()
        .unwrap_or_default();
    assert!(
        md_status.contains(&md_dest.display().to_string()),
        "status_message must report exported Markdown path, got: {md_status}"
    );

    // 2. JSON export via `ExportEntry` -> `SettingsPickerKind::ExportArchiveAs` -> `ArchiveExportPicked`.
    let fx = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::ExportEntry {
            url: "note:export-target".to_string(),
            title: "Exportable Research Note".to_string(),
            format: ArchiveExportFormat::Json,
        },
    });
    assert!(
        fx.settings_pickers.iter().any(|p| matches!(
            p,
            SettingsPickerKind::ExportArchiveAs {
                url,
                format: ArchiveExportFormat::Json,
                ..
            } if url == "note:export-target"
        )),
        "ExportEntry(Json) must emit SettingsPickerKind::ExportArchiveAs"
    );

    let json_dest = sandbox.path().join("exports").join("research-note.json");
    let fx = core.dispatch(ShellAction::ArchiveExportPicked {
        url: "note:export-target".to_string(),
        format: ArchiveExportFormat::Json,
        path: Some(json_dest.clone()),
    });
    drain_shell_tasks(&mut core, fx).await;

    assert!(json_dest.is_file(), "exported JSON file must exist");
    let json_content = std::fs::read_to_string(&json_dest).expect("read exported json");
    let parsed: AgentDocument =
        serde_json::from_str(&json_content).expect("exported JSON must parse as AgentDocument");
    assert_eq!(parsed.url, "note:export-target");
    assert_eq!(parsed.title, "Exportable Research Note");
    assert_eq!(parsed.items.len(), 2);
    assert_eq!(
        parsed.items[0].text,
        "First paragraph about zero-copy buffers."
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&json_dest)
            .expect("stat exported json")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "exported JSON must be written with 0600 mode");
    }
    let json_status = core
        .archive_explorer()
        .status_message
        .as_deref()
        .unwrap_or_default();
    assert!(
        json_status.contains(&json_dest.display().to_string()),
        "status_message must report exported JSON path, got: {json_status}"
    );
}

#[test]
fn test_cli_scry_export_markdown_and_json() {
    let sandbox = TestSandbox::new("cli_scry_export");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("cli-export-note.json"),
        r#"{
            "slug": "cli-export-note",
            "title": "CLI Export Verification",
            "author": "alice",
            "paragraphs": ["Headless export body paragraph."],
            "updated_unix": 1775000500,
            "cross_links": []
        }"#,
    )
    .expect("write cli-export-note");

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let url = "note:cli-export-note".to_string();

    let md_path = sandbox.path().join("cli-out.md");
    let md_args = vec![
        url.clone(),
        "--format".to_string(),
        "markdown".to_string(),
        "--output".to_string(),
        md_path.display().to_string(),
    ];
    router
        .execute_shell_cli(&profile, &shell_settings, "export", &md_args)
        .expect("scry export --format markdown must succeed");

    assert!(md_path.is_file());
    let md_text = std::fs::read_to_string(&md_path).expect("read cli markdown");
    assert!(md_text.contains("# CLI Export Verification"));
    assert!(md_text.contains("Headless export body paragraph."));

    let json_path = sandbox.path().join("cli-out.json");
    let json_args = vec![
        url,
        "--format".to_string(),
        "json".to_string(),
        "--output".to_string(),
        json_path.display().to_string(),
    ];
    router
        .execute_shell_cli(&profile, &shell_settings, "export", &json_args)
        .expect("scry export --format json must succeed");

    assert!(json_path.is_file());
    let json_text = std::fs::read_to_string(&json_path).expect("read cli json");
    let doc: AgentDocument =
        serde_json::from_str(&json_text).expect("cli json export must parse as AgentDocument");
    assert_eq!(doc.url, "note:cli-export-note");
    assert_eq!(doc.title, "CLI Export Verification");
    assert_eq!(doc.items.len(), 1);
    assert_eq!(doc.items[0].text, "Headless export body paragraph.");
}

#[tokio::test]
async fn test_archive_explorer_scroll_ops_sorting_and_site_container_filters() {
    use scry_runtime::{ArchiveSortOrder, ScrollAlignMode, ScrollOp};

    let sandbox = TestSandbox::new("unified_archive_scroll_sort_facets");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("zebra-old.json"),
        r#"{
            "slug": "zebra-old",
            "title": "Zebra Old",
            "author": "alice",
            "paragraphs": ["p1", "p2", "p3"],
            "updated_unix": 1775000100,
            "cross_links": []
        }"#,
    )
    .expect("write zebra");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("alpha-new.json"),
        r#"{
            "slug": "alpha-new",
            "title": "Alpha New",
            "author": "alice",
            "paragraphs": ["p1"],
            "updated_unix": 1775000300,
            "cross_links": []
        }"#,
    )
    .expect("write alpha");

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    core.set_settle_capture(true);

    // Open scry://archive
    let _ = core.dispatch(ShellAction::OpenArchiveTab {
        window_id: None,
        plugin_filter: None,
    });
    let _ = core.settle().await;
    let ids = |c: &ShellCore<RuntimeRouter>| -> Vec<String> {
        c.archive_explorer()
            .entries
            .iter()
            .map(|e| e.thread_id.clone())
            .collect()
    };
    let initial_ids = ids(&core);
    assert!(initial_ids.len() >= 2);
    // Default sort = Newest: alpha-new (1775000300) before zebra-old (1775000100)
    let pos_alpha = initial_ids.iter().position(|id| id == "alpha-new").unwrap();
    let pos_zebra = initial_ids.iter().position(|id| id == "zebra-old").unwrap();
    assert!(pos_alpha < pos_zebra);
    assert_eq!(core.archive_explorer().available_sites, vec!["notes"]);
    assert_eq!(
        core.archive_explorer().available_containers,
        vec!["workspace"]
    );

    // 1. j / k / t / b / G / g emit archive_scroll_ops!
    let fx_j = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(core.archive_explorer().focused_idx(), 1);
    assert!(fx_j.archive_scroll_ops.iter().any(|op| matches!(
        op,
        ScrollOp::AlignItem {
            mode: ScrollAlignMode::FocusStep { is_down: true },
            ..
        }
    )));

    let fx_k = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("k", DomainKeyCode::KeyK),
        is_input_focused: false,
    });
    assert_eq!(core.archive_explorer().focused_idx(), 0);
    assert!(fx_k.archive_scroll_ops.iter().any(|op| matches!(
        op,
        ScrollOp::AlignItem {
            mode: ScrollAlignMode::FocusStep { is_down: false },
            ..
        }
    )));

    let fx_t = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("t", DomainKeyCode::KeyT),
        is_input_focused: false,
    });
    assert!(fx_t.archive_scroll_ops.iter().any(|op| matches!(
        op,
        ScrollOp::AlignItem {
            mode: ScrollAlignMode::AlignEdge { align_top: true },
            ..
        }
    )));

    let fx_b = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("b", DomainKeyCode::KeyB),
        is_input_focused: false,
    });
    assert!(fx_b.archive_scroll_ops.iter().any(|op| matches!(
        op,
        ScrollOp::AlignItem {
            mode: ScrollAlignMode::AlignEdge { align_top: false },
            ..
        }
    )));

    let fx_bottom = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("G", DomainKeyCode::KeyG).with_shift(),
        is_input_focused: false,
    });
    assert!(
        fx_bottom
            .archive_scroll_ops
            .iter()
            .any(|op| matches!(op, ScrollOp::SnapBottom))
    );

    // 2. Sorting: Oldest, MostReplies, TitleAsc
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetSortOrder(ArchiveSortOrder::Oldest),
    });
    let _ = core.settle().await;
    let oldest_ids = ids(&core);
    assert!(
        oldest_ids.iter().position(|id| id == "zebra-old").unwrap()
            < oldest_ids.iter().position(|id| id == "alpha-new").unwrap()
    );

    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetSortOrder(ArchiveSortOrder::MostReplies),
    });
    let _ = core.settle().await;
    let replies_ids = ids(&core);
    assert!(
        replies_ids.iter().position(|id| id == "zebra-old").unwrap()
            < replies_ids.iter().position(|id| id == "alpha-new").unwrap()
    );

    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetSortOrder(ArchiveSortOrder::TitleAsc),
    });
    let _ = core.settle().await;
    let alpha_ids = ids(&core);
    assert!(
        alpha_ids.iter().position(|id| id == "alpha-new").unwrap()
            < alpha_ids.iter().position(|id| id == "zebra-old").unwrap()
    );

    // 3. Site & Container filter narrowing
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetSiteFilter(Some("4chan".to_string())),
    });
    let _ = core.settle().await;
    assert!(core.archive_explorer().entries.is_empty());

    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetSiteFilter(Some("notes".to_string())),
    });
    let _ = core.settle().await;
    assert_eq!(core.archive_explorer().entries.len(), initial_ids.len());

    // 3b. Re-entering unfiltered `scry://archive/notes` after a filtered route clears stale site/container.
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("scry://archive/notes?site=notes&container=workspace".to_string()),
    });
    let _ = core.settle().await;
    assert_eq!(core.archive_explorer().site_filter.as_deref(), Some("notes"));
    assert_eq!(
        core.archive_explorer().container_filter.as_deref(),
        Some("workspace")
    );
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("scry://archive/notes".to_string()),
    });
    let _ = core.settle().await;
    assert_eq!(core.archive_explorer().plugin_filter.as_deref(), Some("notes"));
    assert_eq!(core.archive_explorer().site_filter, None);
    assert_eq!(core.archive_explorer().container_filter, None);

    // 3b-ii. Interactive filters persist across tab switches away from & back to `scry://archive`.
    let archive_tab_id = core
        .workspace()
        .focused_window()
        .and_then(|w| w.active_tab_id())
        .expect("archive tab should be active");
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetSiteFilter(Some("notes".to_string())),
    });
    let _ = core.dispatch(ShellAction::ArchiveExplorer {
        window_id: None,
        action: ArchiveExplorerAction::SetContainerFilter(Some("workspace".to_string())),
    });
    let _ = core.settle().await;
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(core.archive_explorer().focused_idx(), 1);
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("note:alpha-new".to_string()),
    });
    let _ = core.settle().await;
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: None,
        tab_id: archive_tab_id,
    });
    let _ = core.settle().await;
    assert_eq!(core.archive_explorer().plugin_filter.as_deref(), Some("notes"));
    assert_eq!(core.archive_explorer().site_filter.as_deref(), Some("notes"));
    assert_eq!(
        core.archive_explorer().container_filter.as_deref(),
        Some("workspace")
    );
    assert_eq!(core.archive_explorer().focused_idx(), 1);

    // 3b-iii. Router passes `scry://archive` & `scry://archive/chan` active route to `chan` sidebar header actions.
    #[cfg(feature = "chan")]
    {
        let chan_router = RuntimeRouter::new().with_plugin(scry_plugin_chan::ChanCore::new());
        let chan_archive_route =
            scry_runtime::PluginRoute::archive_filtered(Some("chan"), None, None);
        let notes_archive_route =
            scry_runtime::PluginRoute::archive_filtered(Some("notes"), None, None);
        let all_archive_route = scry_runtime::PluginRoute::archive(None);
        assert!(
            chan_router
                .sidebar_header_actions(Some(&chan_archive_route), core.settings(), true)
                .iter()
                .any(|(pid, a)| pid == "chan" && a.action_id == "open_archives" && a.is_active),
            "chan Archives sidebar header action must be active on scry://archive/chan"
        );
        assert!(
            chan_router
                .sidebar_header_actions(Some(&all_archive_route), core.settings(), true)
                .iter()
                .any(|(pid, a)| pid == "chan" && a.action_id == "open_archives" && a.is_active),
            "chan Archives sidebar header action must be active on unfiltered scry://archive"
        );
        assert!(
            !chan_router
                .sidebar_header_actions(Some(&notes_archive_route), core.settings(), true)
                .iter()
                .any(|(pid, a)| pid == "chan" && a.action_id == "open_archives" && a.is_active),
            "chan Archives sidebar header action must NOT be active on scry://archive/notes"
        );
    }

    // 3c. Synced toolkit viewport_height and scroll_y drive PageDown and JumpBack (`Ctrl+o`).
    core.archive_explorer_mut()
        .sync_viewport_from_toolkit(0, 420.0, 900.0);
    let fx_pgdn = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(scry_core::DomainNamedKey::PageDown, DomainKeyCode::PageDown),
        is_input_focused: false,
    });
    assert!(
        fx_pgdn
            .archive_scroll_ops
            .iter()
            .any(|op| matches!(op, ScrollOp::ScrollBy(dy) if (*dy - 720.0).abs() < 1.0)),
        "PageDown must scale by synced viewport_height (900 * 0.8 = 720px), got: {:?}",
        fx_pgdn.archive_scroll_ops
    );
    core.archive_explorer_mut()
        .sync_viewport_from_toolkit(0, 420.0, 900.0);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("G", DomainKeyCode::KeyG).with_shift(),
        is_input_focused: false,
    });
    let fx_back = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
        is_input_focused: false,
    });
    assert!(
        fx_back
            .archive_scroll_ops
            .iter()
            .any(|op| matches!(op, ScrollOp::ScrollToY(y) if (*y - 420.0).abs() < 1.0)),
        "Ctrl+o JumpBack must restore synced scroll_y (420px), got: {:?}",
        fx_back.archive_scroll_ops
    );

    // 4. Alt+r skips non-rescan plugins cleanly (NotesPlugin does not support rescan)
    let fx_alt_r = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("r", DomainKeyCode::KeyR).with_alt(),
        is_input_focused: false,
    });
    assert!(fx_alt_r.shell_tasks.is_empty());
}
