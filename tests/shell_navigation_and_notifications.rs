#![cfg(feature = "notes")]


#[cfg(feature = "notes")]
mod background_awareness {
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

    // 2. Switch to HighlightsAndWatched via SettingsEvent -> unread-only increment on unwatched tab stays silent; highlight increment notifies!
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetDesktopNotifications(
            DesktopNotificationMode::HighlightsAndWatched,
        ),
        false,
    )));
    assert_eq!(
        core.settings().desktop_notifications,
        DesktopNotificationMode::HighlightsAndWatched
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
        "HighlightsAndWatched must not fire on primary_count-only increments for unwatched tabs"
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
    assert_eq!(core.recorded_notifications()[1].body, "+2 new items");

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

    // 5. Verify Session & Privacy exposes the Desktop Notifications card with "Highlights & Watched" and persists across reload.
    let privacy_spec = core
        .settings()
        .global_section_spec("privacy", core.router());
    let notif_card = privacy_spec
        .cards
        .iter()
        .find(|c| c.title == "Desktop Notifications")
        .expect("Session & Privacy must expose the Desktop Notifications card");
    let has_highlights_and_watched = notif_card.controls.iter().any(|ctrl| {
        matches!(
            ctrl,
            scry_runtime::SettingsControlSpec::SegmentedChoices { options, .. }
                if options.iter().any(|opt| opt.label == "Highlights & Watched")
        )
    });
    assert!(
        has_highlights_and_watched,
        "Desktop Notifications card must expose the 'Highlights & Watched' option"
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
fn test_watched_tabs_combined_notifications_focus_suppression_and_container_inheritance() {
    let sandbox = TestSandbox::new("watched_tabs_notifications");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // Test Notification button works in sandboxed mode (no OS spawn) and notes when alerts are Off.
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::TestDesktopNotification,
        false,
    )));
    assert!(
        matches!(
            core.settings().status(),
            Some(scry_runtime::SettingsStatus::Success(msg)) if msg.contains("currently Off")
        ),
        "TestDesktopNotification when Off should note alerts are Off"
    );

    // Enable HighlightsAndWatched mode.
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetDesktopNotifications(
            DesktopNotificationMode::HighlightsAndWatched,
        ),
        false,
    )));
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::TestDesktopNotification,
        false,
    )));
    assert!(
        matches!(
            core.settings().status(),
            Some(scry_runtime::SettingsStatus::Success(msg)) if msg == "Test desktop notification sent."
        ),
        "TestDesktopNotification when enabled should report sent status"
    );

    // Tab 1 (watched via Ctrl+Alt+b)
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:watched-thread".to_string()),
    });
    let watched_tid = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("watched tab");

    let fx = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("b", DomainKeyCode::KeyB)
            .with_ctrl()
            .with_alt(),
        is_input_focused: false,
    });
    assert!(fx.key_consumed, "Ctrl+Alt+b must be consumed by ToggleWatchTab");
    assert!(fx.session_saved, "ToggleWatchTab must persist session state");
    assert!(core.workspace().is_tab_effectively_watched(watched_tid));
    let toast = core
        .tab_toast(watched_tid)
        .expect("ToggleWatchTab must emit a TabToast");
    assert_eq!(toast.icon, scry_core::IconId::Bell);
    assert!(toast.message.contains("Watching"));

    // Tab 2 (unwatched background tab)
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
        url: Some("note:unwatched-thread".to_string()),
    });
    let unwatched_tid = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("unwatched tab");

    // 1. OS focus suppression: focus win1 while watched_tid is active -> suppressed!
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win1),
        tab_id: watched_tid,
    });
    let _ = core.dispatch(ShellAction::SetOsWindowFocused {
        window_id: win1,
        focused: true,
    });
    assert_eq!(core.os_focused_window(), Some(win1));
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            watched_tid,
            TabBadge {
                primary_count: 2,
                highlight_count: 1,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert!(
        core.recorded_notifications().is_empty(),
        "Active tab in the OS-focused window must suppress notifications"
    );

    // 2. Unfocus OS window -> active watched_tid now emits 1 combined notification!
    let _ = core.dispatch(ShellAction::SetOsWindowFocused {
        window_id: win1,
        focused: false,
    });
    assert_eq!(core.os_focused_window(), None);
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            watched_tid,
            TabBadge {
                primary_count: 7,
                highlight_count: 2,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(core.recorded_notifications().len(), 1);
    assert_eq!(core.recorded_notifications()[0].tab_id, watched_tid);
    assert_eq!(
        core.recorded_notifications()[0].body,
        "+5 new items (1 (You))"
    );
    assert!(
        core.recorded_notifications()[0]
            .icon_path
            .as_ref()
            .is_some_and(|p| p.ends_with("scry-notification-icon-dark.png") && p.is_file()),
        "Notification without a post thumbnail must fall back to the cached theme-matched default app icon"
    );

    // 3. Re-focus OS window on unwatched_tid -> background watched_tid STILL notifies (+1 new item)
    //    and attaches its locally cached post thumbnail when provided!
    let custom_thumb = sandbox.path().join("reply_thumb.png");
    std::fs::write(&custom_thumb, b"\x89PNG\r\n\x1a\n").expect("write mock thumb");
    let _ = core.dispatch(ShellAction::SelectTab {
        window_id: Some(win1),
        tab_id: unwatched_tid,
    });
    let _ = core.dispatch(ShellAction::SetOsWindowFocused {
        window_id: win1,
        focused: true,
    });
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none()
            .with_notification_icon(watched_tid, custom_thumb.clone())
            .with_badge(
            watched_tid,
            TabBadge {
                primary_count: 8,
                highlight_count: 2,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(core.recorded_notifications().len(), 2);
    assert_eq!(core.recorded_notifications()[1].body, "+1 new item");
    assert_eq!(
        core.recorded_notifications()[1].icon_path.as_ref(),
        Some(&custom_thumb),
        "Locally cached post thumbnail must take precedence over fallback app icon"
    );

    // 4. Container inheritance & no double-firing on Container rollups:
    let add_container_fx = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddContainer {
            parent_id: None,
            title: "Watched Folder".to_string(),
            select: false,
        },
    );
    let container_id = add_container_fx.affected_tab.expect("container id");
    let add_child_fx = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: Some(container_id),
            force_private: false,
            select: false,
        },
    );
    let child_tid = add_child_fx.affected_tab.expect("child tab id");
    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::Rename {
            tab_id: child_tid,
            title: "Child Thread".to_string(),
        },
    );

    // Watch the Container via ShellAction::ToggleWatchTab.
    let _ = core.dispatch(ShellAction::ToggleWatchTab(container_id));
    assert!(core.workspace().is_tab_effectively_watched(container_id));
    assert!(core.workspace().is_tab_effectively_watched(child_tid));

    // Badge update on child_tid emits 1 notification with child's title;
    // badge update on container_id (rollup) MUST NOT emit a second notification!
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none()
            .with_badge(
                child_tid,
                TabBadge {
                    primary_count: 4,
                    highlight_count: 0,
                    highlight_label: None,
                    alert_label: None,
                },
            )
            .with_badge(
                container_id,
                TabBadge {
                    primary_count: 4,
                    highlight_count: 0,
                    highlight_label: None,
                    alert_label: None,
                },
            ),
    );
    assert_eq!(
        core.recorded_notifications().len(),
        3,
        "Container rollup must never double-fire notifications"
    );
    assert_eq!(core.recorded_notifications()[2].tab_id, child_tid);
    assert_eq!(core.recorded_notifications()[2].title, "Child Thread");
    assert_eq!(core.recorded_notifications()[2].body, "+4 new items");

    // 5. PrivateTab inside a watched Container or explicitly watched MUST NEVER notify!
    let add_priv_child_fx = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: Some(container_id),
            force_private: true,
            select: false,
        },
    );
    let priv_child_tid = add_priv_child_fx.affected_tab.expect("private child id");
    let _ = core.dispatch(ShellAction::ToggleWatchTab(priv_child_tid));
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            priv_child_tid,
            TabBadge {
                primary_count: 10,
                highlight_count: 3,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(
        core.recorded_notifications().len(),
        3,
        "PrivateTab must NEVER emit notifications even when watched"
    );

    // 6. DesktopNotificationMode::Off acts as a master mute even for watched tabs.
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetDesktopNotifications(DesktopNotificationMode::Off),
        false,
    )));
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            watched_tid,
            TabBadge {
                primary_count: 20,
                highlight_count: 5,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(
        core.recorded_notifications().len(),
        3,
        "DesktopNotificationMode::Off must suppress notifications even on watched tabs"
    );

    // 7. Persisted watched state survives session reload.
    let profile_reload = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router_reload = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (reloaded_core, _) = ShellCore::boot(ShellBoot::new(profile_reload, router_reload));
    assert!(
        reloaded_core
            .workspace()
            .is_tab_effectively_watched(watched_tid),
        "WatchedTab state must persist across session reload"
    );
    assert!(
        reloaded_core
            .workspace()
            .is_tab_effectively_watched(child_tid),
        "Watched Container inheritance must persist across session reload"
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

}


#[cfg(feature = "notes")]
mod bookmarks_history_quick_switcher {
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

#[tokio::test]
async fn test_hint_mode_enter_modifiers_cancel_and_private_isolation() {
    let sandbox = TestSandbox::new("hint_mode_e2e");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let shell_settings = ShellSettings::default();

    let notes_ctx = profile.plugin_context_for("notes", &shell_settings);
    std::fs::create_dir_all(&notes_ctx.plugin_data_dir).expect("create notes dir");
    std::fs::write(
        notes_ctx.plugin_data_dir.join("hint-demo.json"),
        r#"{
            "slug": "hint-demo",
            "title": "Hint Demo",
            "author": "alice",
            "paragraphs": ["Hint mode demonstration note."],
            "updated_unix": 1775000500,
            "cross_links": [
                ["External Alpha", "https://example.com/alpha"],
                ["External Beta", "https://example.com/beta"],
                ["Internal Gamma", "note:gamma"]
            ]
        }"#,
    )
    .expect("write note");

    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _boot_fx) = ShellCore::boot(ShellBoot::new(profile.clone(), router));
    // Include 'x' so we explicitly verify pre-Stage-1 capture never fires CloseActiveTab ('x').
    let _ = core.dispatch(ShellAction::Settings(scry_runtime::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::SetHintLabelAlphabet("xsadf".to_string()),
        false,
    )));
    let win1 = core.workspace().focused_id().expect("primary window");

    // 1. Blank tab has zero visible hints -> does not enter HintMode.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: false,
    });
    assert!(!core.hint_mode().active);

    // 2. Open note:hint-demo (has 2 inline URLs + 1 cross-link = 3 HintTargets -> labels "x", "s", "a").
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:hint-demo".to_string()),
    });
    let note_tab = core
        .workspace()
        .window(win1)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("note tab");

    // 3. Blocked when a text input has focus.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: true,
    });
    assert!(!core.hint_mode().active);

    // 4. Enter via ';' and test Escape cancellation.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: false,
    });
    assert!(core.hint_mode().active);
    assert_eq!(core.hint_mode().targets.len(), 3);
    assert_eq!(core.hint_mode().targets[0].label, "x");
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(!core.hint_mode().active);

    // 5. Enter via Ctrl+Shift+u, press bare modifier (Other) -> must stay active; then Shift+x (ForceExternal on target 0) -> must NOT close tab!
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("u", DomainKeyCode::KeyU)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(core.hint_mode().active);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Other, DomainKeyCode::Other).with_shift(),
        is_input_focused: false,
    });
    assert!(
        core.hint_mode().active,
        "bare modifier press must not cancel HintMode"
    );
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("X", DomainKeyCode::KeyX).with_shift(),
        is_input_focused: false,
    });
    assert!(!core.hint_mode().active);
    assert_eq!(
        core.workspace()
            .window(win1)
            .and_then(|w| w.tab_tree().active_tab_id),
        Some(note_tab),
        "pressing 'x' in HintMode must not trigger CloseActiveTab"
    );
    assert!(
        core.recorded_external_urls()
            .iter()
            .any(|u| u == "https://example.com/alpha"),
        "Shift on final hint key must open URL externally"
    );

    // 6. Enter via ';' and press Alt+s -> copies second URL to clipboard.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: false,
    });
    let fx_copy = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
        is_input_focused: false,
    });
    assert!(!core.hint_mode().active);
    assert!(
        fx_copy.clipboard_writes.iter().any(|p| matches!(
            p,
            scry_runtime::ClipboardPayload::Text(t) if t == "https://example.com/beta"
        )),
        "Alt on final hint key must copy canonical URL to clipboard"
    );

    // 7. Non-matching character cancels HintMode immediately.
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char(";", DomainKeyCode::Other),
        is_input_focused: false,
    });
    assert!(core.hint_mode().active);
    let _ = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
        is_input_focused: false,
    });
    assert!(!core.hint_mode().active);
}

#[test]
fn test_system_tray_settings_hide_restore_quit_notifications_and_privacy() {
    use scry_core::{
        DesktopNotificationMode, DomainKeyCode, DomainNamedKey, ExternalOpenRequest,
        KeyPressInput, QuickSwitcherKind, ShellCommand, ShellTabKind, TabBadge, TabModifyOp,
    };
    use scry_runtime::{
        IpcRpcRequest, PluginOutcome, QuickSwitcherAction, SettingsControlSpec, SettingsEvent,
        ShellAction, ShellBoot, ShellCore, ShellProfile, ShellSettingsMessage, ViewLifecycleStep,
    };

    let sandbox = TestSandbox::new("system_tray_core");
    let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
    let router = RuntimeRouter::new().with_plugin(NotesPlugin::new());
    let (mut core, _) = ShellCore::boot(ShellBoot::new(profile, router));
    let win1 = core.workspace().focused_id().expect("initial window");

    // 1. Declarative System Tray card exists in Settings ("privacy") with all 3 toggles + Wayland note.
    let spec = core.settings().global_section_spec("privacy", core.router());
    let tray_card = spec
        .cards
        .iter()
        .find(|c| c.id.as_deref() == Some("scry_settings_system_tray_card"))
        .expect("scry_settings_system_tray_card present");
    let mut toggle_ids = Vec::new();
    let mut min_desc = String::new();
    for ctrl in &tray_card.controls {
        if let SettingsControlSpec::Toggle {
            id: Some(id_str),
            description,
            ..
        } = ctrl
        {
            toggle_ids.push(id_str.clone());
            if id_str == "scry_settings_minimize_to_tray" {
                min_desc = description.clone().unwrap_or_default();
            }
        }
    }
    assert_eq!(
        toggle_ids,
        vec![
            "scry_settings_tray_icon_enabled",
            "scry_settings_close_to_tray",
            "scry_settings_minimize_to_tray",
        ]
    );
    assert!(
        min_desc.contains("Wayland") && min_desc.contains("Sway"),
        "Minimize to System Tray description must note Wayland/Sway limitation: {min_desc}"
    );

    // Toggle coupling invariants via ShellSettingsMessage.
    assert!(!core.settings().tray_icon_enabled);
    assert!(!core.settings().close_to_tray);
    assert!(!core.settings().minimize_to_tray);

    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ToggleCloseToTray(true),
        false,
    )));
    assert!(core.settings().tray_icon_enabled);
    assert!(core.settings().close_to_tray);

    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ToggleMinimizeToTray(true),
        false,
    )));
    assert!(core.settings().tray_icon_enabled);
    assert!(core.settings().minimize_to_tray);

    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::ToggleTrayIcon(false),
        false,
    )));
    assert!(!core.settings().tray_icon_enabled);
    assert!(!core.settings().close_to_tray);
    assert!(!core.settings().minimize_to_tray);

    // 2. Enable HighlightsAndWatched notifications, open a normal watched tab and a PrivateTab.
    let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetDesktopNotifications(
            DesktopNotificationMode::HighlightsAndWatched,
        ),
        false,
    )));
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: Some(win1),
        url: Some("note:watched-normal".to_string()),
    });
    let normal_tab = core
        .workspace()
        .window(win1)
        .and_then(|w| w.active_tab_id())
        .expect("normal tab");
    let _ = core.dispatch(ShellAction::ToggleWatchTab(normal_tab));

    // Create a PrivateTab in the same window and set a badge on it; verify it never leaks into tray tooltip.
    let priv_add = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::AddBlankTab {
            parent_id: None,
            force_private: true,
            select: false,
        },
    );
    let priv_tab = priv_add.affected_tab.expect("private tab");
    let _ = core.workspace_mut().modify_tab(
        win1,
        TabModifyOp::SetBadge {
            tab_id: priv_tab,
            badge: TabBadge {
                primary_count: 99,
                highlight_count: 7,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        },
    );
    assert_eq!(
        core.tray_tooltip_summary(),
        "scry",
        "PrivateTab badges must NEVER appear in tray tooltip summary"
    );

    // Focus the OS window on the watched normal tab -> notifications suppressed while focused.
    let _ = core.dispatch(ShellAction::SetOsWindowFocused {
        window_id: win1,
        focused: true,
    });
    assert!(!core.is_hidden_in_tray());
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            normal_tab,
            TabBadge {
                primary_count: 1,
                highlight_count: 0,
                highlight_label: None,
                alert_label: None,
            },
        ),
    );
    assert!(
        core.recorded_notifications().is_empty(),
        "Active watched tab in focused OS window must suppress notifications"
    );

    // 3. HideToTray via QuickSwitcher "Hide to System Tray":
    //    sets hidden_in_tray, clears OS focus, emits hide_to_tray, keeps PrivateTab alive.
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::Open,
    });
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::SetQuery("Hide to System Tray".to_string()),
    });
    assert!(
        core.quick_switcher()
            .items
            .first()
            .is_some_and(|i| i.kind == QuickSwitcherKind::HideToTray),
        "QuickSwitcher must match 'Hide to System Tray'"
    );
    let fx_hide = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: true,
    });
    assert!(fx_hide.hide_to_tray);
    assert!(core.is_hidden_in_tray());
    assert!(
        core.workspace()
            .window(win1)
            .is_some_and(|w| w.tab_tree().nodes.contains_key(&priv_tab)),
        "PrivateTab must stay alive in RAM while hidden in tray"
    );

    // While hidden in tray, even the previously active WatchedTab must emit a desktop notification
    // AND update tray_tooltip_summary (excluding PrivateTab's 99 unread).
    let _ = core.apply_plugin_outcome(
        Some("notes"),
        PluginOutcome::none().with_badge(
            normal_tab,
            TabBadge {
                primary_count: 3,
                highlight_count: 1,
                highlight_label: Some("(You)".to_string()),
                alert_label: None,
            },
        ),
    );
    assert_eq!(
        core.recorded_notifications().len(),
        1,
        "HideToTray must clear OS window focus so active WatchedTab alerts fire while hidden"
    );
    assert_eq!(core.recorded_notifications()[0].tab_id, normal_tab);
    assert_eq!(core.tray_tooltip_summary(), "scry — 3 unread (1 (You))");

    // 4. Single-instance IPC open while hidden: background=true stays hidden; foreground restores!
    let fx_bg = core.dispatch(ShellAction::ExternalOpen(ExternalOpenRequest {
        urls: vec!["note:bg-while-hidden".to_string()],
        background: true,
        ..ExternalOpenRequest::default()
    }));
    assert!(!fx_bg.restore_from_tray);
    assert!(core.is_hidden_in_tray());

    let fx_ipc_restore = core.dispatch(ShellAction::ExternalOpen(ExternalOpenRequest::default()));
    assert!(fx_ipc_restore.restore_from_tray);
    assert!(!core.is_hidden_in_tray());
    assert!(fx_ipc_restore.focused_window.is_some());

    // Hide again, then verify IpcRpcRequest::OpenUrls (foreground) also restores from tray.
    let _ = core.dispatch(ShellAction::HideToTray);
    assert!(core.is_hidden_in_tray());
    let (_resp, fx_rpc) = core.handle_ipc_rpc(IpcRpcRequest::OpenUrls {
        urls: vec!["note:rpc-restore".to_string()],
        container_title: None,
        background: false,
    });
    assert!(fx_rpc.restore_from_tray);
    assert!(!core.is_hidden_in_tray());

    // 5. QuitApplication via Ctrl+Shift+q keybind: purges PrivateTab, saves session, sets quit_application.
    let fx_quit = core.dispatch(ShellAction::KeyPressed {
        window_id: Some(win1),
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(fx_quit.quit_application);
    assert!(fx_quit.session_saved);
    assert!(
        fx_quit
            .view_events
            .iter()
            .any(|ev| matches!(ev, ViewLifecycleStep::PurgeAllPrivate)),
        "QuitApplication must emit ViewLifecycleStep::PurgeAllPrivate"
    );
    assert!(
        !core.workspace().has_any_private_context(),
        "QuitApplication must purge all private tabs and windows"
    );

    // Also verify QuickSwitcher "Quit" command resolves to ShellCommand::QuitApplication.
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::Open,
    });
    let _ = core.dispatch(ShellAction::QuickSwitcher {
        window_id: Some(win1),
        action: QuickSwitcherAction::SetQuery("Quit".to_string()),
    });
    assert!(
        core.quick_switcher().items.iter().any(|i| matches!(
            i.kind,
            QuickSwitcherKind::Command {
                command: ShellCommand::QuitApplication
            }
        )),
        "QuickSwitcher must expose Quit Application command"
    );
    let _ = ShellTabKind::<scry_runtime::PluginRoute>::Blank;
}

}
