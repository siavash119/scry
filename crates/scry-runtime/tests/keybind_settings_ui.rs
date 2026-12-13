use scry_core::{
    DomainKeyCode, KeyPressInput, KeySequenceState, PluginKeybindSpec, PluginTabStore,
    STREAM_ACTION_NEXT, STREAM_ACTION_TOGGLE_POST_NESTING, SequenceMatchOutcome, TestSandbox,
};
use scry_runtime::{
    KeybindDraftKey, KeybindScopeFilter, PluginContext, PluginCore, PluginOutcome,
    PluginRouteMeta, PluginStateRef, PluginTask, PluginUpdateContext, RuntimeRouter,
    SettingsControlSpec, SettingsController, SettingsEvent, SettingsTone, ShellProfile,
    ShellSettingsMessage,
};

struct MockPlugin {
    id: &'static str,
    name: &'static str,
    short_name: Option<&'static str>,
    specs: Vec<PluginKeybindSpec>,
}

impl PluginCore for MockPlugin {
    type Route = String;
    type Settings = ();
    type Message = ();
    type TabState = ();

    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn short_display_name(&self) -> &str {
        self.short_name.unwrap_or(self.name)
    }

    fn init(
        &mut self,
        _ctx: &PluginContext,
        _settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        PluginTask::none()
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        self.specs.clone()
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(format!("{}://{route}", self.id)),
            default_title: route.clone(),
            icon: "🔌".to_string(),
            display_type: self.name.to_string(),
        }
    }

    fn parse_url(
        &mut self,
        _input: &str,
        _active: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(scry_core::NavAction<Self::Route>, PluginTask<Self::Message>)> {
        None
    }

    fn update(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }
}

fn build_test_router() -> RuntimeRouter {
    RuntimeRouter::new()
        .with_plugin(MockPlugin {
            id: "chan",
            name: "Chan",
            short_name: Some("4chan"),
            specs: vec![
                PluginKeybindSpec::tab(
                    "toggle_gallery",
                    "Toggle Gallery Mode",
                    ["v"],
                    Some("VIEW & DISPLAY"),
                ),
                PluginKeybindSpec::panel(
                    "quick_reply",
                    "qr_toggle_sage",
                    "Toggle Sage",
                    ["Alt+g"],
                    true,
                    Some("QUICK REPLY PANEL"),
                ),
            ],
        })
        .with_plugin(MockPlugin {
            id: "x",
            name: "X",
            short_name: None,
            specs: vec![PluginKeybindSpec::tab(
                "toggle_thread_mode",
                "Toggle Thread Mode",
                ["v"],
                Some("Conversation Thread"),
            )],
        })
}

#[test]
fn test_shared_stream_and_composer_card_always_shown_including_standalone_scry_chan() {
    let sandbox = TestSandbox::new("kb_standalone_shared_visible");
    let standalone_profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, sandbox.path());
    let ctrl = SettingsController::load(standalone_profile);
    let router = RuntimeRouter::new().with_plugin(MockPlugin {
        id: "chan",
        name: "Chan",
        short_name: Some("4chan"),
        specs: vec![PluginKeybindSpec::tab(
            "toggle_gallery",
            "Toggle Gallery Mode",
            ["v"],
            Some("Board & Thread"),
        )],
    });

    assert!(ctrl.profile().is_standalone);
    assert!(ctrl.shell_settings().stream_keybinds.is_empty());

    let spec = ctrl.global_section_spec("keybindings", &router);
    let shared_card = spec
        .cards
        .iter()
        .find(|c| c.title == "Shared Stream & Composer")
        .expect("Shared Stream & Composer card must always render even in standalone scry-chan");
    assert_eq!(
        shared_card.subtitle.as_deref(),
        Some("Shared across Unified Feed and participating plugins")
    );
    assert!(
        !spec.cards.iter().any(|c| c.title == "Unified Feed"),
        "Legacy 'Unified Feed' card title must be replaced by 'Shared Stream & Composer'"
    );
}

#[test]
fn test_search_modified_only_scope_pills_and_title_case_section_headers() {
    let mut ctrl = SettingsController::in_memory();
    let mut router = build_test_router();

    let full_spec = ctrl.global_section_spec("keybindings", &router);

    // 1. Shell groups 38 ShellCommands under 4 Title-Case SectionHeaders
    let shell_card = full_spec
        .cards
        .iter()
        .find(|c| c.title == "Shell")
        .expect("Shell card");
    let shell_headers: Vec<&str> = shell_card
        .controls
        .iter()
        .filter_map(|c| match c {
            SettingsControlSpec::SectionHeader { title } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        shell_headers,
        vec![
            "Navigation & History",
            "Tabs & Windows",
            "Tree Structure",
            "Search & Appearance",
        ]
    );
    let shell_row_count = shell_card
        .controls
        .iter()
        .filter(|c| matches!(c, SettingsControlSpec::KeybindCaptureRow { .. }))
        .count();
    assert_eq!(shell_row_count, scry_core::ShellCommand::ALL.len());

    // 2. ALL-CAPS plugin categories normalize to Title Case SectionHeaders (never InfoCallouts!)
    let chan_card = full_spec
        .cards
        .iter()
        .find(|c| c.title == "Chan")
        .expect("Chan card");
    let chan_headers: Vec<&str> = chan_card
        .controls
        .iter()
        .filter_map(|c| match c {
            SettingsControlSpec::SectionHeader { title } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(chan_headers, vec!["View & Display", "Quick Reply Panel"]);
    assert!(
        !chan_card
            .controls
            .iter()
            .any(|c| matches!(c, SettingsControlSpec::InfoCallout { .. })),
        "Plugin categories must use SectionHeader, not InfoCallout"
    );

    // 3. Scope filter pills in Card #0: All, Shared Stream & Composer, Shell, Chan, X
    let scope_labels: Vec<String> = full_spec.cards[0]
        .controls
        .iter()
        .find_map(|c| match c {
            SettingsControlSpec::SegmentedChoices { options, .. } => {
                Some(options.iter().map(|o| o.label.clone()).collect())
            }
            _ => None,
        })
        .expect("Scope filter SegmentedChoices in Card #0");
    assert_eq!(
        scope_labels,
        vec![
            "All",
            "Shared Stream & Composer",
            "Shell",
            "Chan",
            "X",
        ]
    );

    // Select Scope = Shared -> only Card #0 + Shared Stream & Composer card
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::Shared),
            false,
        ),
        &mut router,
    );
    let shared_only_spec = ctrl.global_section_spec("keybindings", &router);
    let card_titles: Vec<&str> = shared_only_spec
        .cards
        .iter()
        .map(|c| c.title.as_str())
        .collect();
    assert_eq!(
        card_titles,
        vec!["Keyboard Shortcuts", "Shared Stream & Composer"]
    );

    // Reset scope to All, modify one shortcut, enable Modified Only -> only modified shortcut row renders!
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::All),
            false,
        ),
        &mut router,
    );
    ctrl.set_stream_keybind(STREAM_ACTION_NEXT, "Ctrl+j");
    let _ = ctrl.handle(
        SettingsEvent::ui(ShellSettingsMessage::ToggleKeybindModifiedOnly(true), false),
        &mut router,
    );
    let mod_spec = ctrl.global_section_spec("keybindings", &router);
    let mod_rows: Vec<&str> = mod_spec
        .iter_controls()
        .filter_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow { label, .. } => Some(label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(mod_rows, vec!["Next Item"]);

    // Search by category title ("Tree Structure") with Modified Only off -> matches all Tree Structure shell commands
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::ToggleKeybindModifiedOnly(false),
            false,
        ),
        &mut router,
    );
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::SetKeybindSearchQuery("tree structure".to_string()),
            false,
        ),
        &mut router,
    );
    let cat_search_spec = ctrl.global_section_spec("keybindings", &router);
    let cat_rows: Vec<&str> = cat_search_spec
        .iter_controls()
        .filter_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow { label, .. } => Some(label.as_str()),
            _ => None,
        })
        .collect();
    assert!(cat_rows.contains(&"Indent Tab (Make Child)"));
    assert!(!cat_rows.contains(&"New Tab"));
}

#[test]
fn test_staged_direct_type_draft_never_wipes_other_rows_mid_keystroke_and_commits_or_reverts_cleanly()
{
    let mut ctrl = SettingsController::in_memory();
    let mut router = build_test_router();
    let target = KeybindDraftKey::Stream(STREAM_ACTION_NEXT.to_string());

    // 1. User types "c" on the way to "Ctrl+m" into `stream_next`:
    //    `toggle_post_nesting` ("c") MUST remain 100% intact!
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: "c".to_string(),
            },
            false,
        ),
        &mut router,
    );
    assert!(
        ctrl.shell_settings().stream_keybinds.is_empty(),
        "Typing mid-draft must NOT mutate ShellSettings"
    );
    let mut seq = KeySequenceState::default();
    assert_eq!(
        ctrl.compiled_stream_keybinds().match_input(
            "__unified_feed__",
            &KeyPressInput::char("c", DomainKeyCode::KeyC),
            false,
            &mut seq,
        ),
        SequenceMatchOutcome::Matched(STREAM_ACTION_TOGGLE_POST_NESTING.to_string()),
        "Typing 'c' mid-draft on stream_next must NOT strip 'c' from toggle_post_nesting!"
    );

    // 2. Partial invalid syntax "Ctrl+" marks row is_invalid + has_dirty_draft without mutating settings
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: "Ctrl+".to_string(),
            },
            false,
        ),
        &mut router,
    );
    let spec_mid = ctrl.global_section_spec("keybindings", &router);
    let row_mid = spec_mid
        .iter_controls()
        .find_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow {
                label,
                csv_value,
                has_dirty_draft,
                is_invalid,
                ..
            } if label == "Next Item" => Some((csv_value.clone(), *has_dirty_draft, *is_invalid)),
            _ => None,
        })
        .expect("Next Item row");
    assert_eq!(row_mid, ("Ctrl+".to_string(), true, true));

    // 3. Finish typing "Ctrl+m, Ctrl+m" and commit via CommitKeybindDraft -> deduplicates to ["Ctrl+m"]
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: "Ctrl+m, Ctrl+m".to_string(),
            },
            false,
        ),
        &mut router,
    );
    let _ = ctrl.handle(
        SettingsEvent::ui(ShellSettingsMessage::CommitKeybindDraft(target.clone()), false),
        &mut router,
    );
    assert_eq!(
        ctrl.shell_settings().stream_keybinds.get(STREAM_ACTION_NEXT),
        Some(&vec!["Ctrl+m".to_string()])
    );
    // "c" on toggle_post_nesting is STILL untouched!
    assert!(
        !ctrl
            .shell_settings()
            .stream_keybinds
            .contains_key(STREAM_ACTION_TOGGLE_POST_NESTING)
    );

    // 4. Invalid syntax on blur (`BlurKeybindDraft`) discards draft and reverts to "Ctrl+m"
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: "Ctrl+NotValidKey".to_string(),
            },
            false,
        ),
        &mut router,
    );
    let _ = ctrl.handle(
        SettingsEvent::ui(ShellSettingsMessage::BlurKeybindDraft(target.clone()), false),
        &mut router,
    );
    let spec_reverted = ctrl.global_section_spec("keybindings", &router);
    let reverted_csv = spec_reverted
        .iter_controls()
        .find_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow {
                label,
                csv_value,
                has_dirty_draft,
                is_invalid,
                ..
            } if label == "Next Item" => Some((csv_value.clone(), *has_dirty_draft, *is_invalid)),
            _ => None,
        })
        .expect("Next Item row");
    assert_eq!(reverted_csv, ("Ctrl+m".to_string(), false, false));

    // 5. CancelKeybindDraft (Escape / Cancel button) discards even a valid uncommitted draft!
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: "Alt+n".to_string(),
            },
            false,
        ),
        &mut router,
    );
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::CancelKeybindDraft(target.clone()),
            false,
        ),
        &mut router,
    );
    assert_eq!(
        ctrl.shell_settings().stream_keybinds.get(STREAM_ACTION_NEXT),
        Some(&vec!["Ctrl+m".to_string()])
    );

    // 6. Empty string "" committed on blur sets Unbound (`vec![]`) and keeps `is_modified: true` + `on_reset: Some`!
    let _ = ctrl.handle(
        SettingsEvent::ui(
            ShellSettingsMessage::UpdateKeybindDraft {
                target: target.clone(),
                raw_csv: "   ".to_string(),
            },
            false,
        ),
        &mut router,
    );
    let _ = ctrl.handle(
        SettingsEvent::ui(ShellSettingsMessage::BlurKeybindDraft(target), false),
        &mut router,
    );
    assert_eq!(
        ctrl.shell_settings().stream_keybinds.get(STREAM_ACTION_NEXT),
        Some(&Vec::<String>::new())
    );
    let spec_unbound = ctrl.global_section_spec("keybindings", &router);
    let unbound_row = spec_unbound
        .iter_controls()
        .find_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow {
                label,
                csv_value,
                is_modified,
                on_reset,
                ..
            } if label == "Next Item" => {
                Some((csv_value.clone(), *is_modified, on_reset.is_some()))
            }
            _ => None,
        })
        .expect("Next Item unbound row");
    assert_eq!(unbound_row, (String::new(), true, true));
}

#[test]
fn test_cross_scope_overlap_badges_have_compact_labels_tooltips_and_zero_top_warning_callout() {
    let mut ctrl = SettingsController::in_memory();
    let mut router = build_test_router();

    // Default `v` on BOTH `chan` ("Toggle Gallery Mode") and `x` ("Toggle Thread Mode") is NOT a collision!
    let default_spec = ctrl.global_section_spec("keybindings", &router);
    let any_default_collision = default_spec.iter_controls().any(|c| {
        matches!(
            c,
            SettingsControlSpec::KeybindCaptureRow {
                collision_badge: Some(_),
                ..
            }
        )
    });
    assert!(
        !any_default_collision,
        "Disjoint plugins sharing 'v' must have zero false-positive overlap badges"
    );

    // Bind `chan` "toggle_gallery" to "Ctrl+t" (overlaps Shell "New Tab") and `x` "toggle_thread_mode" to "j" (overlaps Shared "Next Item")
    ctrl.set_plugin_keybind("chan", "toggle_gallery", "Ctrl+t", &mut router);
    ctrl.set_plugin_keybind("x", "toggle_thread_mode", "j", &mut router);

    let overlap_spec = ctrl.global_section_spec("keybindings", &router);

    // Card #0 must NOT contain any Warning InfoCallout!
    assert!(
        !overlap_spec.cards[0].controls.iter().any(|c| matches!(
            c,
            SettingsControlSpec::InfoCallout {
                tone: SettingsTone::Warning,
                ..
            }
        )),
        "Card #0 must never inject page-shifting warning callouts for keybind overlaps"
    );

    let find_badge = |target_label: &str| {
        overlap_spec.iter_controls().find_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow {
                label,
                collision_badge: Some(b),
                ..
            } if label == target_label => Some(b.clone()),
            _ => None,
        })
    };

    let chan_badge = find_badge("Toggle Gallery Mode").expect("chan overlap badge");
    assert_eq!(chan_badge.tone, SettingsTone::Warning);
    assert_eq!(chan_badge.label, "Shell");
    assert_eq!(chan_badge.icon, Some(scry_core::IconId::TriangleExclamation));
    assert!(
        chan_badge
            .tooltip
            .as_deref()
            .is_some_and(|t| t.contains("Shell") && t.contains("New Tab")),
        "Tooltip must explain full overlap detail: {:?}",
        chan_badge.tooltip
    );

    let shell_badge = find_badge("New Tab").expect("shell overlap badge");
    assert_eq!(shell_badge.icon, Some(scry_core::IconId::TriangleExclamation));
    assert!(
        shell_badge
            .tooltip
            .as_deref()
            .is_some_and(|t| t.contains("Chan") && t.contains("Toggle Gallery Mode"))
    );

    let x_badge = find_badge("Toggle Thread Mode").expect("x overlap badge");
    assert_eq!(x_badge.label, "Shared");
    assert_eq!(x_badge.icon, Some(scry_core::IconId::TriangleExclamation));
    assert!(
        x_badge
            .tooltip
            .as_deref()
            .is_some_and(|t| t.contains("Shared Stream & Composer") && t.contains("Next Item"))
    );
}

#[test]
fn test_cross_plugin_panel_keybind_overlap_badges_emitted_while_tab_only_pairs_stay_clean() {
    let mut ctrl = SettingsController::in_memory();
    let mut router = build_test_router().with_plugin(MockPlugin {
        id: "notes",
        name: "Workspace Notes",
        short_name: Some("Notes"),
        specs: vec![PluginKeybindSpec::panel(
            "quick_note",
            "toggle_scratchpad",
            "Toggle Quick Note Scratchpad",
            ["Alt+n"],
            true,
            Some("Quick Note Panel"),
        )],
    });

    // 1. Disjoint plugins sharing Tab-scoped 'v' have 0 overlap badges
    let clean_spec = ctrl.global_section_spec("keybindings", &router);
    assert!(!clean_spec.iter_controls().any(|c| matches!(
        c,
        SettingsControlSpec::KeybindCaptureRow {
            collision_badge: Some(_),
            ..
        }
    )));

    // 2. Bind Notes Panel("quick_note") to "Alt+g" (conflicts with Chan Panel("quick_reply") "qr_toggle_sage")
    //    AND bind Notes Panel("quick_note") second sequence to "v" (conflicts with Chan Tab "toggle_gallery" & X Tab "toggle_thread_mode")!
    ctrl.set_plugin_keybind("notes", "toggle_scratchpad", "Alt+g, v", &mut router);

    let spec = ctrl.global_section_spec("keybindings", &router);
    let find_badge = |target_label: &str| {
        spec.iter_controls().find_map(|c| match c {
            SettingsControlSpec::KeybindCaptureRow {
                label,
                collision_badge: Some(b),
                ..
            } if label == target_label => Some(b.clone()),
            _ => None,
        })
    };

    // Panel("quick_note") vs Panel("quick_reply") -> badge with short plugin name ("⚠ 4chan")!
    let notes_badge = find_badge("Toggle Quick Note Scratchpad").expect("notes panel overlap badge");
    assert_eq!(notes_badge.tone, SettingsTone::Warning);
    assert_eq!(notes_badge.label, "4chan");
    assert_eq!(notes_badge.icon, Some(scry_core::IconId::TriangleExclamation));
    assert!(
        notes_badge.tooltip.as_deref().is_some_and(|t| {
            t.contains("Chan")
                && (t.contains("Toggle Gallery Mode") || t.contains("Toggle Sage"))
        }),
        "Unexpected notes overlap tooltip: {:?}",
        notes_badge.tooltip
    );

    // Chan Panel("quick_reply") "Toggle Sage" receives "⚠ Notes" (from short_display_name(), not hardcoded!)
    let sage_badge = find_badge("Toggle Sage").expect("chan panel overlap badge");
    assert_eq!(sage_badge.label, "Notes");
    assert_eq!(sage_badge.icon, Some(scry_core::IconId::TriangleExclamation));

    // X Tab "Toggle Thread Mode" receives "Notes" because open Panel("quick_note") can coexist over X tabs!
    let x_tab_badge = find_badge("Toggle Thread Mode").expect("x tab vs notes panel overlap badge");
    assert_eq!(x_tab_badge.label, "Notes");
    assert_eq!(x_tab_badge.icon, Some(scry_core::IconId::TriangleExclamation));
}

#[test]
fn test_canonical_chord_normalization_marks_matching_factory_defaults_unmodified() {
    let mut ctrl = SettingsController::in_memory();
    let mut router = build_test_router();

    let commit_draft = |ctrl: &mut SettingsController,
                        router: &mut RuntimeRouter,
                        target: KeybindDraftKey,
                        raw_csv: &str| {
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::UpdateKeybindDraft {
                    target: target.clone(),
                    raw_csv: raw_csv.to_string(),
                },
                false,
            ),
            router,
        );
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::CommitKeybindDraft(target), false),
            router,
        );
    };

    // 1. "Shift+g, End" -> canonical "G, End", matching STREAM_ACTION_BOTTOM factory default ["G", "End"]!
    commit_draft(
        &mut ctrl,
        &mut router,
        KeybindDraftKey::Stream(scry_core::STREAM_ACTION_BOTTOM.to_string()),
        "Shift+g, End",
    );
    // 2. "ctrl+t" -> canonical "Ctrl+t", matching ShellCommand::NewTab factory default ["Ctrl+t"]!
    commit_draft(
        &mut ctrl,
        &mut router,
        KeybindDraftKey::Shell("new_tab".to_string()),
        "ctrl+t",
    );
    // 3. "Down" -> canonical "ArrowDown", matching STREAM_ACTION_SCROLL_DOWN factory default ["ArrowDown"]!
    commit_draft(
        &mut ctrl,
        &mut router,
        KeybindDraftKey::Stream(scry_core::STREAM_ACTION_SCROLL_DOWN.to_string()),
        "Down",
    );

    assert_eq!(
        ctrl.shell_settings()
            .stream_keybinds
            .get(scry_core::STREAM_ACTION_BOTTOM),
        Some(&vec!["G".to_string(), "End".to_string()]),
        "'Shift+g, End' must canonicalize to ['G', 'End']"
    );
    assert_eq!(
        ctrl.shell_settings().shell_keybinds.get("new_tab"),
        Some(&vec!["Ctrl+t".to_string()]),
        "'ctrl+t' must canonicalize to ['Ctrl+t']"
    );
    assert_eq!(
        ctrl.shell_settings()
            .stream_keybinds
            .get(scry_core::STREAM_ACTION_SCROLL_DOWN),
        Some(&vec!["ArrowDown".to_string()]),
        "'Down' must canonicalize to ['ArrowDown']"
    );

    let spec = ctrl.global_section_spec("keybindings", &router);
    for (target_label, expected_csv) in [
        ("Jump to Bottom", "G, End"),
        ("New Tab", "Ctrl+t"),
        ("Scroll View Down", "ArrowDown"),
    ] {
        let (csv_val, is_mod, has_rst) = spec
            .iter_controls()
            .find_map(|c| match c {
                SettingsControlSpec::KeybindCaptureRow {
                    label,
                    csv_value,
                    is_modified,
                    on_reset,
                    ..
                } if label == target_label => {
                    Some((csv_value.clone(), *is_modified, on_reset.is_some()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing row '{target_label}'"));
        assert_eq!(csv_val, expected_csv);
        assert!(
            !is_mod && !has_rst,
            "Row '{target_label}' should report is_modified == false after canonical normalization"
        );
    }
}
