#![cfg(all(
    any(feature = "egui", feature = "egui-glow"),
    feature = "chan",
    feature = "notes"
))]

use scry_core::{ShellCommand, TestSandbox};
use scry_egui::{BrowserShell, DockablePanelId, DockablePanelUiAction, ShellProfile, ViewRouter};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};
use scry_plugin_notes::{NOTES_PLUGIN_ID, NotesMessage, NotesPlugin, QUICK_NOTE_PANEL_KEY};

#[test]
fn test_multi_plugin_egui_shell_notes_cross_link_to_chan_dockable_pin_detach_and_containers() {
    let sandbox = TestSandbox::new("egui_multi_plugin_tracer_bullet");
    let profile = ShellProfile::sandboxed("scry-egui-e2e", "scry", false, &sandbox);
    let router = ViewRouter::new()
        .with_plugin(ChanPlugin::new_plugin())
        .with_plugin(NotesPlugin::new());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();

    // 1. Multi-plugin shell boots onto Blank tab; open `notes://welcome`
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    shell.submit_url("notes://welcome");
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    assert_eq!(shell.active_url_input(), "notes://welcome");
    let welcome_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("welcome tab");

    // 2. Click cross-plugin link `/g/ Technology Board` -> routes to `ChanPlugin` child tab!
    shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::OpenCrossLink("https://boards.4chan.org/g/".to_string()),
    );
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    let g_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("/g/ tab");
    assert_ne!(g_tid, welcome_tid);
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.get_node(g_tid))
            .and_then(|n| n.parent_id),
        Some(welcome_tid),
        "cross-plugin link from NotesEguiView must open /g/ as child tab under welcome note"
    );
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.get_node(g_tid))
            .and_then(|n| n.kind.as_view())
            .map(|r| r.plugin_id.as_str()),
        Some(CHAN_PLUGIN_ID)
    );

    // 3. Switch back to `notes://welcome`, open `"quick_note"` DockablePanel, pin to `welcome_tid`,
    //    and detach to `AuxiliaryWindow` (`show_viewport_immediate`), persisting `DockablePanelPrefs`!
    shell.execute_shell_command(None, ShellCommand::SelectPrevTab);
    assert_eq!(shell.active_url_input(), "notes://welcome");
    shell.send_plugin_message::<NotesPlugin>(NOTES_PLUGIN_ID, NotesMessage::ToggleScratchpad);
    assert!(shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));
    shell.run_headless_frame(&ctx, egui::RawInput::default());

    let panel_id = DockablePanelId::new(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY);
    let wid = shell.workspace().focused_id().expect("wid");
    shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::ScratchpadChanged("Cross-plugin scratchpad entry".to_string()),
    );

    // Pin `"quick_note"` to `welcome_tid`
    shell.handle_dockable_panel_ui_action(Some(wid), &panel_id, DockablePanelUiAction::TogglePin);
    assert_eq!(
        shell
            .plugin_header_context(NOTES_PLUGIN_ID)
            .panel_pinned_tab(QUICK_NOTE_PANEL_KEY),
        Some(welcome_tid)
    );

    // Detach into `AuxiliaryWindow` (`show_viewport_immediate`) + `AlwaysOnTop`, verifying `shell.json` prefs
    shell.handle_dockable_panel_ui_action(
        Some(wid),
        &panel_id,
        DockablePanelUiAction::ToggleDetach,
    );
    shell.handle_dockable_panel_ui_action(
        Some(wid),
        &panel_id,
        DockablePanelUiAction::ToggleAlwaysOnTop,
    );
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    assert!(
        shell
            .plugin_header_context(NOTES_PLUGIN_ID)
            .is_panel_detached(QUICK_NOTE_PANEL_KEY)
    );
    let saved_prefs = shell
        .settings()
        .dockable_panels
        .get(&panel_id.prefs_key())
        .expect("persisted DockablePanelPrefs");
    assert!(saved_prefs.detached);
    assert!(saved_prefs.always_on_top);

    // Exercise Container tab (`FolderOverview` + `UnifiedFeed`) spanning Notes + Chan children!
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let cont_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container tid");
    shell.submit_url("notes://roadmap");
    shell.run_headless_frame(&ctx, egui::RawInput::default());

    let select_cont = shell
        .router_mut()
        .encode_route::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            &scry_plugin_notes::NotesRoute {
                slug: "roadmap".to_string(),
            },
        );
    assert!(select_cont.is_some());

    // Select container tab and render both UnifiedFeed and FolderOverview modes
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(cont_tid)
    );
    shell.run_headless_frame(&ctx, egui::RawInput::default());

    // Also render standalone `SettingsWindow` (`Ctrl+,` / `OpenSettings`) & `scry://settings`!
    shell.open_settings(Some("notes:general"));
    assert!(shell.settings().is_window_open());
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    shell.open_settings_tab(Some("appearance"));
    shell.run_headless_frame(&ctx, egui::RawInput::default());
}

#[test]
fn test_middle_click_autoscroll_on_notes_and_folder_overview_cancels_on_any_key_press() {
    use scry_plugin_notes::NotesEguiView;

    let sandbox = TestSandbox::new("egui_autoscroll_notes_folder_any_key");
    let profile = ShellProfile::sandboxed("scry-egui-autoscroll", "scry", false, &sandbox);
    let router = ViewRouter::new()
        .with_plugin(ChanPlugin::new_plugin())
        .with_plugin(NotesPlugin::new());
    let mut shell = BrowserShell::new(profile, router);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 500.0));

    let base_raw = |time: f64| egui::RawInput {
        screen_rect: Some(screen),
        time: Some(time),
        predicted_dt: 0.05,
        ..Default::default()
    };

    shell.run_headless_frame(&ctx, base_raw(0.0));
    shell.submit_url("notes://welcome");
    shell.run_headless_frame(&ctx, base_raw(0.05));
    let welcome_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("welcome tab");

    // Append 30 paragraphs so NotesEguiView scrollable overflows viewport height
    for idx in 0..30 {
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::DraftChanged(
                welcome_tid,
                format!("Scrollable note paragraph #{idx} with tall enough text."),
            ),
        );
        shell.send_plugin_message::<NotesPlugin>(
            NOTES_PLUGIN_ID,
            NotesMessage::AppendParagraph(welcome_tid),
        );
    }
    shell.run_headless_frame(&ctx, base_raw(0.10));

    // Middle-click inside NotesEguiView content pane -> activates MiddleClickAutoScroll
    let anchor = egui::pos2(700.0, 220.0);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.15),
            predicted_dt: 0.05,
            events: vec![
                egui::Event::PointerMoved(anchor),
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    assert!(
        shell
            .router()
            .plugin_view::<NotesEguiView>(NOTES_PLUGIN_ID)
            .and_then(|v| v.autoscroll_origin(welcome_tid))
            .is_some(),
        "Middle-click in NotesEguiView must activate MiddleClickAutoScroll"
    );

    // Deflect pointer downward -> velocity auto-scroll advances vertical scroll offset
    let deflected = egui::pos2(700.0, 380.0);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.25),
            predicted_dt: 0.10,
            events: vec![
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerMoved(deflected),
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, base_raw(0.35));
    let notes_scroll_y = shell
        .router()
        .plugin_view::<NotesEguiView>(NOTES_PLUGIN_ID)
        .and_then(|v| v.scroll_y(welcome_tid))
        .unwrap_or(0.0);
    assert!(
        notes_scroll_y > 10.0,
        "NotesEguiView MiddleClickAutoScroll must advance scroll_y (got {notes_scroll_y})"
    );

    // Press a non-Escape key (`Key::M`) -> keeps `welcome_tid` open and cancels MiddleClickAutoScroll immediately!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.40),
            predicted_dt: 0.05,
            events: vec![egui::Event::Key {
                key: egui::Key::M,
                physical_key: Some(egui::Key::M),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(welcome_tid)
    );
    assert!(
        shell
            .router()
            .plugin_view::<NotesEguiView>(NOTES_PLUGIN_ID)
            .and_then(|v| v.autoscroll_origin(welcome_tid))
            .is_none(),
        "Pressing ANY key (not only Escape) must cancel NotesEguiView MiddleClickAutoScroll"
    );

    // Now test FolderOverview MiddleClickAutoScroll + non-Escape key cancellation!
    let wid = shell.workspace().focused_id().expect("wid");
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let cont_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container tid");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    // Add 25 Blank child tabs under `cont_tid` so Auto resolves to `FolderOverview` and overflows vertically
    for _ in 0..25 {
        let fx = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddBlankTab {
                parent_id: Some(cont_tid),
                force_private: false,
                select: false,
            },
        );
        shell.commit(fx);
    }
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(cont_tid)
    );
    shell.run_headless_frame(&ctx, base_raw(0.45));

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.50),
            predicted_dt: 0.05,
            events: vec![
                egui::Event::PointerMoved(anchor),
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    assert!(
        shell.folder_overview_autoscroll_origin(cont_tid).is_some(),
        "Middle-click in FolderOverview must activate MiddleClickAutoScroll"
    );

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.60),
            predicted_dt: 0.10,
            events: vec![
                egui::Event::PointerButton {
                    pos: anchor,
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerMoved(deflected),
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, base_raw(0.70));
    let folder_scroll_y = shell.folder_overview_scroll_y(cont_tid).unwrap_or(0.0);
    assert!(
        folder_scroll_y > 10.0,
        "FolderOverview MiddleClickAutoScroll must advance scroll_y (got {folder_scroll_y})"
    );

    // Press non-Escape key (`Key::Space`) -> cancels FolderOverview MiddleClickAutoScroll!
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.75),
            predicted_dt: 0.05,
            events: vec![egui::Event::Key {
                key: egui::Key::Space,
                physical_key: Some(egui::Key::Space),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
    );
    assert!(
        shell.folder_overview_autoscroll_origin(cont_tid).is_none(),
        "Pressing ANY key must cancel FolderOverview MiddleClickAutoScroll"
    );
}

#[test]
fn test_egui_sidebar_scrolls_to_reveal_offscreen_selected_tab_even_when_virtualized() {
    let sandbox = TestSandbox::new("egui_sidebar_offscreen_tab_scroll");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let mut shell = BrowserShell::new(profile, ViewRouter::new());
    let ctx = egui::Context::default();
    let wid = shell.workspace().focused_id().expect("wid");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 560.0));
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };

    // Open 85 tabs (> 64 row virtualization threshold) so bottom tabs are far off-screen
    for _ in 0..84 {
        shell.execute_shell_command(Some(wid), ShellCommand::NewTab);
    }
    let visible_ids: Vec<scry_core::TabId> = shell
        .focused_tree()
        .expect("tree")
        .flatten_visible()
        .iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(visible_ids.len(), 85);
    let first_tid = visible_ids[0];
    let last_tid = *visible_ids.last().expect("last tid");

    // Select `first_tid` and run frames -> `first_tid` is visible at top of sidebar
    let fx_sel = shell
        .workspace_mut()
        .modify_tab(wid, scry_core::TabModifyOp::Select(first_tid));
    shell.commit(fx_sel);
    shell.run_headless_frame(&ctx, raw());
    shell.run_headless_frame(&ctx, raw());
    let first_rect =
        scry_egui::sidebar_tab_row_rect(&ctx, wid, first_tid).expect("first_tid row rect");
    assert!(
        first_rect.min.y >= 60.0 && first_rect.max.y <= 560.0,
        "first_tid must be visible inside sidebar viewport, got {first_rect:?}"
    );
    assert!(
        scry_egui::sidebar_tab_row_rect(&ctx, wid, last_tid).is_none(),
        "Virtualized off-screen last_tid (index 84) must not be mounted while viewing top of sidebar"
    );

    // Switch to off-screen `last_tid` via `SelectPrevTab` -> sidebar scrolls immediately on Frame 1!
    shell.execute_shell_command(Some(wid), ShellCommand::SelectPrevTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(last_tid)
    );
    shell.run_headless_frame(&ctx, raw());
    let last_rect = scry_egui::sidebar_tab_row_rect(&ctx, wid, last_tid)
        .expect("Switching to off-screen virtualized last_tid must scroll sidebar and mount row");
    assert!(
        last_rect.min.y >= 60.0 && last_rect.max.y <= 560.0,
        "Newly selected last_tid must be scrolled into visible sidebar viewport, got {last_rect:?}"
    );

    // Switch back to `first_tid` via `SelectNextTab` -> sidebar scrolls back to top!
    shell.execute_shell_command(Some(wid), ShellCommand::SelectNextTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(first_tid)
    );
    shell.run_headless_frame(&ctx, raw());
    let first_rect_again = scry_egui::sidebar_tab_row_rect(&ctx, wid, first_tid)
        .expect("Switching back to first_tid must scroll sidebar back to top");
    assert!(
        first_rect_again.min.y >= 60.0 && first_rect_again.max.y <= 300.0,
        "first_tid must be scrolled back near top of sidebar viewport, got {first_rect_again:?}"
    );
}
