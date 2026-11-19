#![cfg(any(feature = "egui", feature = "egui-glow"))]

use bough_core::{ShellCommand, TestSandbox};
use bough_egui::{BrowserShell, DockablePanelId, DockablePanelUiAction, ShellProfile, ViewRouter};
use bough_plugin_notes::{NOTES_PLUGIN_ID, NotesMessage, NotesPlugin, QUICK_NOTE_PANEL_KEY};
use rschan::{CHAN_PLUGIN_ID, ChanPlugin};

#[test]
fn test_multi_plugin_egui_shell_notes_cross_link_to_chan_dockable_pin_detach_and_containers() {
    let sandbox = TestSandbox::new("egui_multi_plugin_tracer_bullet");
    let profile = ShellProfile::sandboxed("bough-egui-e2e", "Bough", false, &sandbox);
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
            &bough_plugin_notes::NotesRoute {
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

    // Also render standalone `SettingsWindow` (`Ctrl+,` / `OpenSettings`) & `bough://settings`!
    shell.open_settings(Some("notes:general"));
    assert!(shell.settings().is_window_open());
    shell.run_headless_frame(&ctx, egui::RawInput::default());
    shell.open_settings_tab(Some("appearance"));
    shell.run_headless_frame(&ctx, egui::RawInput::default());
}
