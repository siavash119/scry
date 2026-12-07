//! End-to-end integration tests for Milestone 2: Unified Cross-Plugin Archive Explorer (`scry://archive`).

#![cfg(feature = "notes")]

use scry_core::{DomainKeyCode, KeyPressInput, ShellSettings, TestSandbox};
use scry_plugin_notes::NotesPlugin;
use scry_runtime::{
    ActiveSurface, ArchiveExplorerAction, RuntimeRouter, ShellAction, ShellBoot, ShellCore,
    ShellProfile,
};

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
            "author": "arya",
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
            "author": "arya",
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
    assert_eq!(core.archive_explorer().focused_idx, 0);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(core.archive_explorer().focused_idx, 1);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("k", DomainKeyCode::KeyK),
        is_input_focused: false,
    });
    assert_eq!(core.archive_explorer().focused_idx, 0);

    // 3c. Headless Iced & egui view smoke checks over the live ArchiveExplorerState.
    #[cfg(feature = "iced")]
    {
        let _el = scry_iced::view_archive_explorer(
            core.archive_explorer(),
            scry_iced::DARK_PALETTE,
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
