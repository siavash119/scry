//! End-to-end integration tests for Milestone 3: `Bookmark`, `VisitHistory`, and `QuickSwitcher`.

#![cfg(feature = "notes")]

use scry_core::{
    DomainKeyCode, DomainNamedKey, KeyPressInput, QuickSwitcherKind, ShellSettings, ShellTabKind,
    TabModifyOp, TestSandbox, WindowGeometry,
};
use scry_plugin_notes::NotesPlugin;
use scry_runtime::{
    QuickSwitcherAction, RuntimeRouter, RuntimeWindowId, ShellAction, ShellBoot, ShellCore,
    ShellProfile,
};

#[tokio::test]
async fn test_bookmarks_visit_history_private_exclusion_and_quick_switcher_workflow() {
    let sandbox = TestSandbox::new("bookmarks_history_quick_switcher");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    // Seed a note on disk so QuickSwitcher can surface it from Archives too.
    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("sway-guide.json"),
        r#"{
            "slug": "sway-guide",
            "title": "Sway Floating Rules",
            "author": "alice",
            "paragraphs": ["Configure floating dialogs"],
            "updated_unix": 1775000500,
            "cross_links": []
        }"#,
    )
    .expect("write note");

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile.clone(), router));
    core.set_settle_capture(true);
    let win1 = core.workspace().focused_id().expect("initial window");

    // 1. Navigating to a non-private route records VisitHistory and persists atomically.
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:welcome".to_string()),
    });
    assert!(
        core.visit_history()
            .entries
            .iter()
            .any(|e| e.url == "notes://welcome"),
        "non-private route must be recorded in VisitHistory"
    );
    assert!(profile.visit_history_file_path().is_file());

    // 2. Pressing Ctrl+Shift+d bookmarks the active tab and persists bookmarks.json.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("D", DomainKeyCode::KeyD)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(core.is_url_bookmarked("notes://welcome"));
    assert!(profile.bookmarks_file_path().is_file());

    // 3. Visiting a route inside a PrivateWindow MUST NOT record VisitHistory or leak into normal QuickSwitcher!
    let priv_win = RuntimeWindowId::unique();
    let mut priv_tree = scry_core::TabTree::new_private_window();
    priv_tree.bump_next_id(core.workspace().next_tab_id());
    priv_tree.add_private_tab(None, "New Private Tab".to_string(), ShellTabKind::Blank);
    let _ = core.workspace_mut().open_window(
        priv_win,
        priv_tree,
        WindowGeometry::default(),
        true,
    );
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(priv_win),
        url: Some("note:secret-private".to_string()),
    });
    assert!(
        !core
            .visit_history()
            .entries
            .iter()
            .any(|e| e.url.contains("secret-private")),
        "PrivateWindow visits must NEVER be recorded in VisitHistory"
    );

    // 4. Refocus normal window and open QuickSwitcher via Ctrl+Shift+k.
    let _ = core.workspace_mut().focus_window(win1);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("K", DomainKeyCode::KeyK)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(core.quick_switcher().is_open);
    let _ = core.settle().await;
    assert!(
        !core
            .quick_switcher()
            .items
            .iter()
            .any(|i| i.subtitle.contains("secret-private") || i.title.contains("secret-private")),
        "PrivateWindow tabs must never appear in a normal window's QuickSwitcher"
    );

    // 5. Fuzzy search matches Archive ("sway-guide"), Bookmark, History, and Commands.
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::SetQuery("Sway Floating".to_string()),
    });
    assert!(
        core.quick_switcher()
            .items
            .iter()
            .any(|i| i.kind == QuickSwitcherKind::Archive && i.title.contains("Sway Floating"))
    );

    // 6. Keyboard ArrowDown / ArrowUp and Escape dismissal.
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::SetQuery(String::new()),
    });
    assert!(core.quick_switcher().items.len() >= 2);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown),
        is_input_focused: true,
    });
    assert_eq!(core.quick_switcher().selected_idx, 1);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::ArrowUp, DomainKeyCode::ArrowUp),
        is_input_focused: true,
    });
    assert_eq!(core.quick_switcher().selected_idx, 0);

    // Regression: Ctrl+n while QuickSwitcher is open must step selection, NOT trigger ShellCommand::NewWindow!
    let windows_before = core.workspace().window_ids().len();
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("n", DomainKeyCode::KeyN).with_ctrl(),
        is_input_focused: true,
    });
    assert_eq!(core.quick_switcher().selected_idx, 1);
    assert_eq!(core.workspace().window_ids().len(), windows_before);

    // Headless Iced & egui rendering smoke checks while QuickSwitcher is open.
    #[cfg(feature = "iced")]
    {
        let _el = scry_iced::view_quick_switcher(
            iced::window::Id::unique(),
            core.quick_switcher(),
            scry_iced::DARK_PALETTE,
        );
    }
    #[cfg(feature = "egui")]
    {
        let ctx = egui::Context::default();
        let snap = core.quick_switcher().clone();
        let palette = scry_egui::DARK_PALETTE;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = scry_egui::show_quick_switcher(ui.ctx(), &snap, &palette, true);
        });
        out.textures_delta.clear();
    }

    // Pressing Escape dismisses QuickSwitcher via CloseOverlay.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    assert!(!core.quick_switcher().is_open);

    // 7. Re-open and activate a Shell Command ("Open Archive Explorer") via Enter.
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::Open,
    });
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::SetQuery("Open Archive Explorer".to_string()),
    });
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: true,
    });
    assert!(!core.quick_switcher().is_open);
    let frame = core.frame();
    assert!(matches!(
        frame.windows.first().map(|w| &w.active_surface),
        Some(scry_runtime::ActiveSurface::ArchiveTab { .. })
    ));

    // Also test PrivateTab inside a normal window does not record VisitHistory.
    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: true,
            select: true,
        },
    );
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:private-tab-only".to_string()),
    });
    assert!(
        !core
            .visit_history()
            .entries
            .iter()
            .any(|e| e.url.contains("private-tab-only"))
    );
}

#[tokio::test]
async fn test_quick_switcher_page_down_and_page_up_navigation() {
    let sandbox = TestSandbox::new("quick_switcher_page_nav");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // Open 24 tabs so QuickSwitcher has > 2 pages of results.
    for i in 0..24 {
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(win1),
            url: Some(format!("note:item-{i:02}")),
        });
        if i < 23 {
            let _ = core.workspace_mut().modify_tab(
                win1,
                TabModifyOp::AddBlankTab {
                    parent_id: None,
                    force_private: false,
                    select: true,
                },
            );
        }
    }

    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("K", DomainKeyCode::KeyK)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(core.quick_switcher().is_open);
    assert!(core.quick_switcher().items.len() >= 20);
    assert_eq!(core.quick_switcher().selected_idx, 0);

    // PageDown must advance selection by a page (>= 6 rows).
    let fx_down = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown),
        is_input_focused: true,
    });
    assert!(fx_down.key_consumed, "PageDown must be consumed by QuickSwitcher");
    let after_pgdn = core.quick_switcher().selected_idx;
    assert!(
        after_pgdn >= 6,
        "PageDown must jump down by a page (>= 6 rows), got selected_idx={after_pgdn}"
    );

    // PageUp must jump back up to 0.
    let fx_up = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::PageUp, DomainKeyCode::PageUp),
        is_input_focused: true,
    });
    assert!(fx_up.key_consumed, "PageUp must be consumed by QuickSwitcher");
    assert_eq!(core.quick_switcher().selected_idx, 0);
}

#[tokio::test]
async fn test_open_tabs_search_full_text_jump_regex_paging_and_privacy_isolation() {
    let sandbox = TestSandbox::new("open_tabs_search_e2e");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();
    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");

    // Seed three notes with distinct paragraph bodies so we can verify body matching,
    // regex matching, cross-window toggle, and strict private isolation.
    std::fs::write(
        notes_ctx.plugin_data_dir.join("alpha.json"),
        r#"{
            "slug": "alpha",
            "title": "Alpha Design",
            "author": "alice",
            "paragraphs": [
                "Introductory overview of the architecture",
                "Quantum entanglement benchmark number 42",
                "Closing thoughts"
            ],
            "updated_unix": 1775000100,
            "cross_links": []
        }"#,
    )
    .expect("write alpha");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("beta.json"),
        r#"{
            "slug": "beta",
            "title": "Beta Notes",
            "author": "bob",
            "paragraphs": [
                "Completely unrelated grocery list",
                "Another note mentioning quantum physics"
            ],
            "updated_unix": 1775000200,
            "cross_links": []
        }"#,
    )
    .expect("write beta");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("secret-vault.json"),
        r#"{
            "slug": "secret-vault",
            "title": "Private Vault",
            "author": "eve",
            "paragraphs": [
                "Top secret quantum launch code"
            ],
            "updated_unix": 1775000300,
            "cross_links": []
        }"#,
    )
    .expect("write secret-vault");

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // Tab 1 in win1: note:alpha
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:alpha".to_string()),
    });
    let alpha_tab = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("alpha tab");

    // Private tab in win1: note:secret-vault (MUST NOT leak into normal window OpenTabsSearch)
    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: true,
            select: true,
        },
    );
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:secret-vault".to_string()),
    });

    // Switch back to a normal blank tab in win1 so activating alpha actually switches tabs.
    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: false,
            select: true,
        },
    );

    // Window 2 (normal): note:beta
    let win2 = RuntimeWindowId::unique();
    let mut tree2 = scry_core::TabTree::new();
    tree2.bump_next_id(core.workspace().next_tab_id());
    tree2.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let _ = core
        .workspace_mut()
        .open_window(win2, tree2, WindowGeometry::default(), false);
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win2),
        url: Some("note:beta".to_string()),
    });
    let beta_tab = core
        .workspace()
        .window(win2)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("beta tab");

    // Window 3 (PrivateWindow): note:secret-vault
    let priv_win = RuntimeWindowId::unique();
    let mut priv_tree = scry_core::TabTree::new_private_window();
    priv_tree.bump_next_id(core.workspace().next_tab_id());
    priv_tree.add_private_tab(None, "New Private Tab".to_string(), ShellTabKind::Blank);
    let _ = core
        .workspace_mut()
        .open_window(priv_win, priv_tree, WindowGeometry::default(), false);
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(priv_win),
        url: Some("note:secret-vault".to_string()),
    });

    // 1. Open via Ctrl+Alt+f in win1.
    let fx_open = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert!(fx_open.key_consumed, "Ctrl+Alt+f must open OpenTabsSearch");
    assert!(core.open_tabs_search().is_open);
    assert!(!core.open_tabs_search().is_private_window);
    assert!(!core.open_tabs_search().all_windows);

    // 2. Substring query "quantum" in win1 (current window only):
    //    MUST find alpha's paragraph 1, MUST NOT find beta (win2), MUST NOT find secret-vault (private tab or priv_win).
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(win1),
        action: scry_runtime::OpenTabsSearchAction::SetQuery("quantum".to_string()),
    });
    let hits = &core.open_tabs_search().hits;
    assert_eq!(
        hits.len(),
        1,
        "expected only win1 non-private hit, got {hits:?}"
    );
    assert_eq!(hits[0].tab_id, alpha_tab);
    assert_eq!(hits[0].item_key, 1, "paragraph index 1 has 'Quantum entanglement'");
    assert!(hits[0].snippet.contains("Quantum entanglement"));

    // 3. Toggle All Windows in win1: MUST now include beta (win2) and STILL exclude private tab & PrivateWindow.
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(win1),
        action: scry_runtime::OpenTabsSearchAction::ToggleAllWindows,
    });
    assert!(core.open_tabs_search().all_windows);
    let hits_all = &core.open_tabs_search().hits;
    assert_eq!(
        hits_all.len(),
        2,
        "expected alpha + beta across normal windows, still excluding private tabs/windows, got {hits_all:?}"
    );
    assert!(hits_all.iter().any(|h| h.tab_id == alpha_tab));
    assert!(hits_all.iter().any(|h| h.tab_id == beta_tab));
    assert!(
        !hits_all.iter().any(|h| h.snippet.contains("launch code")),
        "private content must NEVER leak into normal OpenTabsSearch"
    );

    // 4. Regex query `/number\s+\d+/` matches only alpha's paragraph 1.
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(win1),
        action: scry_runtime::OpenTabsSearchAction::SetQuery(r"/number\s+\d+/".to_string()),
    });
    assert_eq!(core.open_tabs_search().hits.len(), 1);
    assert_eq!(core.open_tabs_search().hits[0].tab_id, alpha_tab);
    assert_eq!(core.open_tabs_search().hits[0].item_key, 1);

    // 5. Activate hit: closes modal, focuses alpha_tab, and emits ScrollOp::AlignItem for item_key 1.
    let fx_act = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: true,
    });
    assert!(fx_act.key_consumed);
    assert!(!core.open_tabs_search().is_open);
    assert_eq!(
        core.workspace()
            .window(win1)
            .and_then(|w| w.tab_tree().active_tab_id),
        Some(alpha_tab)
    );
    assert!(
        fx_act
            .scroll_intents
            .iter()
            .flat_map(|(_, intents)| intents.iter())
            .any(|si| {
                si.tab_id == alpha_tab
                    && matches!(
                        si.op,
                        scry_runtime::ScrollOp::AlignItem { item_key: 1, .. }
                    )
            }),
        "activating OpenTabsSearch hit must emit ScrollOp::AlignItem for matched item_key, got {:?}",
        fx_act.scroll_intents
    );

    // 6. Inside PrivateWindow: searches ONLY priv_win tabs, refuses ToggleAllWindows, never sees alpha/beta.
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(priv_win),
        action: scry_runtime::OpenTabsSearchAction::Open,
    });
    assert!(core.open_tabs_search().is_open);
    assert!(core.open_tabs_search().is_private_window);
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(priv_win),
        action: scry_runtime::OpenTabsSearchAction::ToggleAllWindows,
    });
    assert!(
        !core.open_tabs_search().all_windows,
        "PrivateWindow must not enable All Windows"
    );
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(priv_win),
        action: scry_runtime::OpenTabsSearchAction::SetQuery("quantum".to_string()),
    });
    let priv_hits = &core.open_tabs_search().hits;
    assert_eq!(priv_hits.len(), 1);
    assert!(priv_hits[0].snippet.contains("launch code"));
    assert_eq!(priv_hits[0].window_id, priv_win.0);

    // Escape closes modal cleanly and MUST purge private query so it never leaks into normal windows.
    let fx_esc = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(priv_win),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    assert!(fx_esc.key_consumed);
    assert!(!core.open_tabs_search().is_open);
    assert!(
        core.open_tabs_search().query.is_empty(),
        "closing OpenTabsSearch in PrivateWindow must clear private query"
    );

    // Re-opening in normal window win1 must start with an empty query (zero leak) and support author search.
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(win1),
        action: scry_runtime::OpenTabsSearchAction::Open,
    });
    assert!(core.open_tabs_search().query.is_empty());
    let _ = core.dispatch(ShellAction::OpenTabsSearch {
        window_id: Some(win1),
        action: scry_runtime::OpenTabsSearchAction::SetQuery("alice".to_string()),
    });
    assert!(
        core.open_tabs_search()
            .hits
            .iter()
            .any(|h| h.tab_id == alpha_tab && h.author == "alice"),
        "OpenTabsSearch must match notes by author"
    );
}
