//! End-to-end integration tests for Milestone 4: Background Awareness
//! (Opt-in Desktop Notifications & `ShellCommand::NextUnreadTab` / `Ctrl+Alt+u`).

#![cfg(feature = "notes")]

use scry_core::{
    DesktopNotificationMode, DomainKeyCode, KeyPressInput, ShellTabKind, TabBadge, TabModifyOp,
    TestSandbox, WindowGeometry,
};
use scry_plugin_notes::NotesPlugin;
use scry_runtime::{
    PluginOutcome, PluginRoute, RuntimeRouter, RuntimeWindowId, SettingsEvent, ShellAction,
    ShellBoot, ShellCore, ShellProfile, ShellSettingsMessage,
};

#[test]
fn test_desktop_notifications_modes_and_strict_private_suppression() {
    let sandbox = TestSandbox::new("bg_awareness_notifications");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // Open a normal tab and a private tab inside win1.
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:welcome".to_string()),
    });
    let normal_tid = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("normal tab id");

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
        url: Some("note:secret".to_string()),
    });
    let priv_tid = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("private tab id");

    // 1. Default mode is Off -> badge increments emit zero notifications.
    assert_eq!(core.settings().desktop_notifications, DesktopNotificationMode::Off);
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            normal_tid,
            TabBadge {
                primary_count: 3,
                highlight_count: 1,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert!(core.recorded_notifications().is_empty());

    // 2. Switch to HighlightsOnly via SettingsEvent -> unread-only increment stays silent; highlight increment notifies!
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetDesktopNotifications(DesktopNotificationMode::HighlightsOnly),
        false,
    )));
    assert_eq!(
        core.settings().desktop_notifications,
        DesktopNotificationMode::HighlightsOnly
    );

    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            normal_tid,
            TabBadge {
                primary_count: 5,
                highlight_count: 1,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert!(
        core.recorded_notifications().is_empty(),
        "HighlightsOnly must not fire on primary_count-only increments"
    );

    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            normal_tid,
            TabBadge {
                primary_count: 6,
                highlight_count: 2,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(core.recorded_notifications().len(), 1);
    assert_eq!(core.recorded_notifications()[0].tab_id, normal_tid);
    assert!(core.recorded_notifications()[0].body.contains("(You)"));

    // 3. Switch to AllUnread -> unread-only increment fires on normal tab,
    //    but PrivateTab MUST NEVER emit a notification even on highlight_count increments!
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetDesktopNotifications(DesktopNotificationMode::AllUnread),
        false,
    )));
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            normal_tid,
            TabBadge {
                primary_count: 8,
                highlight_count: 2,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(core.recorded_notifications().len(), 2);
    assert!(core.recorded_notifications()[1].body.contains("+2 unread"));

    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            priv_tid,
            TabBadge {
                primary_count: 10,
                highlight_count: 5,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(
        core.recorded_notifications().len(),
        2,
        "PrivateTab must NEVER emit desktop notifications"
    );

    // 4. Tabs inside a PrivateWindow MUST NEVER emit notifications even under AllUnread.
    let priv_win = RuntimeWindowId::unique();
    let mut priv_tree = scry_core::TabTree::new_private_window();
    priv_tree.bump_next_id(core.workspace().next_tab_id());
    let priv_win_tid = priv_tree.add_private_tab(
        None,
        "Secret Window Tab".to_string(),
        ShellTabKind::View(PluginRoute::unclaimed("note:secret_win")),
    );
    let _ = core.workspace_mut().open_window(
        priv_win,
        priv_tree,
        WindowGeometry::default(),
        false,
    );
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            priv_win_tid,
            TabBadge {
                primary_count: 12,
                highlight_count: 6,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(
        core.recorded_notifications().len(),
        2,
        "PrivateWindow tabs must NEVER emit desktop notifications"
    );

    // 5. Verify Session & Privacy exposes the Desktop Notifications card and persists across reload.
    let privacy_spec = core
        .settings()
        .global_section_spec("privacy", core.router());
    assert!(
        privacy_spec
            .cards
            .iter()
            .any(|c| c.title == "Desktop Notifications"),
        "Session & Privacy must expose the Desktop Notifications card"
    );

    let profile_reload = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router_reload = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (reloaded_core, _) = ShellCore::boot(ShellBoot::new(profile_reload, router_reload));
    assert_eq!(
        reloaded_core.settings().desktop_notifications,
        DesktopNotificationMode::AllUnread,
        "DesktopNotificationMode must persist across restart"
    );
}

#[test]
fn test_next_unread_tab_shortcut_prioritizes_highlights_wraps_and_respects_privacy() {
    let sandbox = TestSandbox::new("bg_awareness_next_unread");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // Create 3 tabs in win1: t1 (active), t2 (unread only), t3 (highlighted!).
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:tab1".to_string()),
    });
    let t1 = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("t1");

    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: false,
            select: true,
        },
    );
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:tab2".to_string()),
    });
    let t2 = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("t2");

    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: false,
            select: true,
        },
    );
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:tab3".to_string()),
    });
    let t3 = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("t3");

    // Also open a PrivateWindow with two tabs (one highlighted, one unread) —
    // must NOT be jumped to from normal win1, and NextUnreadTab inside priv_win must stay in priv_win!
    let priv_win = RuntimeWindowId::unique();
    let mut priv_tree = scry_core::TabTree::new_private_window();
    priv_tree.bump_next_id(core.workspace().next_tab_id());
    let pt1 = priv_tree.add_private_tab(
        None,
        "Secret 1".to_string(),
        ShellTabKind::View(PluginRoute::unclaimed("note:secret1")),
    );
    let pt2 = priv_tree.add_private_tab(
        None,
        "Secret 2".to_string(),
        ShellTabKind::View(PluginRoute::unclaimed("note:secret2")),
    );
    let _ = core.workspace_mut().open_window(
        priv_win,
        priv_tree,
        WindowGeometry::default(),
        false,
    );

    // Focus t1, set badges: t2 has primary_count=4, t3 has highlight_count=1, pt1 has highlight_count=9, pt2 has primary_count=3.
    let _ = core.workspace_mut().focus_window(win1);
    let _ = core
        .workspace_mut()
        .modify_tab(win1, TabModifyOp::Select(t1));
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none()
            .with_badge(
                t2,
                TabBadge {
                    primary_count: 4,
                    highlight_count: 0,
                    highlight_label: None,
                    alert_label: None,
                },
            )
            .with_badge(
                t3,
                TabBadge {
                    primary_count: 1,
                    highlight_count: 1,
                    highlight_label: Some("(You)".to_string()),
                    alert_label: None,
                },
            )
            .with_badge(
                pt1,
                TabBadge {
                    primary_count: 2,
                    highlight_count: 9,
                    highlight_label: Some("(You)".to_string()),
                    alert_label: None,
                },
            )
            .with_badge(
                pt2,
                TabBadge {
                    primary_count: 3,
                    highlight_count: 0,
                    highlight_label: None,
                    alert_label: None,
                },
            ),
    );

    // 1. Ctrl+Alt+u prioritizes highlighted tab t3 over unread-only t2!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("u", DomainKeyCode::KeyU)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert_eq!(core.workspace().focused_id(), Some(win1));
    assert_eq!(
        core.workspace()
            .window(win1)
            .and_then(|w| w.tab_tree().active_tab_id),
        Some(t3),
        "Ctrl+Alt+u must prioritize highlighted tabs before general unread tabs"
    );

    // 2. While t3 is STILL the sole highlighted tab and already active, pressing Ctrl+Alt+u
    //    must NOT stall on t3 — it must fall through to unread-only t2 (wrapping cleanly)!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("u", DomainKeyCode::KeyU)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert_eq!(core.workspace().focused_id(), Some(win1));
    assert_eq!(
        core.workspace()
            .window(win1)
            .and_then(|w| w.tab_tree().active_tab_id),
        Some(t2),
        "Ctrl+Alt+u must fall through from an already-active sole highlighted tab to unread tab t2 and never jump to PrivateWindow"
    );

    // 3. When invoked from inside PrivateWindow, Ctrl+Alt+u stays strictly within PrivateWindows.
    let _ = core.workspace_mut().focus_window(priv_win);
    let _ = core
        .workspace_mut()
        .modify_tab(priv_win, TabModifyOp::Select(pt2));
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(priv_win),
        input: KeyPressInput::char("u", DomainKeyCode::KeyU)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert_eq!(core.workspace().focused_id(), Some(priv_win));
    assert_eq!(
        core.workspace()
            .window(priv_win)
            .and_then(|w| w.tab_tree().active_tab_id),
        Some(pt1),
        "Ctrl+Alt+u inside a PrivateWindow must jump to highlighted tab within PrivateWindow"
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(priv_win),
        input: KeyPressInput::char("u", DomainKeyCode::KeyU)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert_eq!(core.workspace().focused_id(), Some(priv_win));
    assert_eq!(
        core.workspace()
            .window(priv_win)
            .and_then(|w| w.tab_tree().active_tab_id),
        Some(pt2),
        "Ctrl+Alt+u inside a PrivateWindow must stay in PrivateWindow and fall through to pt2"
    );
}
