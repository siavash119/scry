//! Toolkit-independent Tree Style Tab browser model (`TabTree<R>`), per-tab `RouteHistory<R>`,
//! `TabBadge` rollups, private-browsing history isolation, session persistence, and generic
//! keybinding compilation.

pub mod keybind;
pub mod palette;
pub mod tab;

pub use keybind::{
    CompiledKeybinds, DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput, KeybindAction,
    KeybindChord, ShellCommand, compile_action_map, default_shell_keybinds,
    extract_candidate_chords, is_editing_chord_blocked_in_input, parse_action_with_compiled,
};
pub use palette::CustomColors;
pub use tab::{
    ClosedTabEntry, ClosedWindowEntry, FlatTabItem, MAX_CLOSED_TABS, MAX_CLOSED_WINDOWS,
    MAX_ROUTE_HISTORY, NavAction, NavOutcome, RouteHistory, RouteHistoryEntry, RouteMeta,
    ShellTabKind, TabBadge, TabId, TabNode, TabSubtree, TabTree, WindowTreeSnapshot,
    sanitize_tab_title,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::path::Path;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    enum TestRoute {
        Note(String),
        Bookmark(u64),
    }

    impl RouteMeta for TestRoute {
        fn default_icon(&self) -> &'static str {
            match self {
                Self::Note(_) => "📝",
                Self::Bookmark(_) => "🔖",
            }
        }

        fn display_type(&self) -> &'static str {
            match self {
                Self::Note(_) => "Note",
                Self::Bookmark(_) => "Bookmark",
            }
        }
    }

    #[test]
    fn test_bough_core_has_zero_iced_dependencies() {
        fn check_dir(dir: &Path) {
            let entries = std::fs::read_dir(dir).expect("read src dir");
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    check_dir(&path);
                } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                    let src = std::fs::read_to_string(&path).expect("read rs file");
                    let prod = src.split("#[cfg(test)]").next().unwrap_or(&src);
                    assert!(
                        !prod.contains("iced::") && !prod.contains("use iced"),
                        "bough-core file {:?} must never depend on iced",
                        path
                    );
                }
            }
        }

        check_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path());
    }

    #[test]
    fn test_route_history_back_and_forward_lifecycle() {
        let mut tree = TabTree::<TestRoute>::new();
        let tab_id = tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        assert!(!tree.can_go_back(tab_id));
        assert!(!tree.can_go_forward(tab_id));

        // Navigating in-place from Blank -> Note("intro") records Blank in back_stack
        let out1 = tree.apply_nav_action(
            Some(tab_id),
            NavAction::OpenNew {
                title: "Intro Note".to_string(),
                route: TestRoute::Note("intro".to_string()),
            },
            PartialEq::eq,
        );
        assert_eq!(out1.tab_id, tab_id);
        assert!(out1.replaced_in_place);
        assert!(tree.can_go_back(tab_id));
        assert!(!tree.can_go_forward(tab_id));

        // Navigating in-place to Note("design") pushes Note("intro") onto back_stack
        let out2 = tree.apply_nav_action(
            Some(tab_id),
            NavAction::ReplaceActive {
                title: "Design Doc".to_string(),
                route: TestRoute::Note("design".to_string()),
            },
            PartialEq::eq,
        );
        assert_eq!(out2.tab_id, tab_id);
        assert_eq!(tree.get_node(tab_id).unwrap().title, "Design Doc");

        // Step Back -> Intro Note
        let back1 = tree.go_back(tab_id).expect("go back to Intro Note");
        assert_eq!(back1.title, "Intro Note");
        assert_eq!(
            back1.kind,
            ShellTabKind::View(TestRoute::Note("intro".to_string()))
        );
        assert!(tree.can_go_back(tab_id));
        assert!(tree.can_go_forward(tab_id));

        // Step Back again -> New Tab (Blank)
        let back2 = tree.go_back(tab_id).expect("go back to Blank");
        assert_eq!(back2.kind, ShellTabKind::Blank);
        assert!(!tree.can_go_back(tab_id));
        assert!(tree.can_go_forward(tab_id));

        // Step Forward -> Intro Note
        let fwd1 = tree.go_forward(tab_id).expect("go forward to Intro Note");
        assert_eq!(
            fwd1.kind,
            ShellTabKind::View(TestRoute::Note("intro".to_string()))
        );

        // Navigating to Bookmark(42) from middle of history clears forward_stack
        tree.navigate_tab_in_place(
            tab_id,
            "Bookmark 42".to_string(),
            ShellTabKind::View(TestRoute::Bookmark(42)),
        );
        assert!(tree.can_go_back(tab_id));
        assert!(!tree.can_go_forward(tab_id));
    }

    #[test]
    fn test_badge_ancestor_rollup_and_alert_pills() {
        let mut tree = TabTree::<TestRoute>::new();
        let folder = tree.add_container(None, "Workspace".to_string());
        let child_a = tree.add_tab(
            Some(folder),
            "Inbox".to_string(),
            ShellTabKind::View(TestRoute::Note("inbox".to_string())),
        );
        let child_b = tree.add_tab(
            Some(folder),
            "Alerts".to_string(),
            ShellTabKind::View(TestRoute::Bookmark(7)),
        );

        tree.set_tab_badge(
            child_a,
            TabBadge {
                primary_count: 4,
                highlight_count: 1,
                highlight_label: Some("@me".to_string()),
                alert_label: None,
            },
        );
        tree.set_tab_badge(
            child_b,
            TabBadge {
                primary_count: 3,
                highlight_count: 2,
                highlight_label: Some("@me".to_string()),
                alert_label: Some("ERR".to_string()),
            },
        );

        tree.set_collapsed(folder, true);
        let flat = tree.flatten_visible();
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].id, folder);
        assert_eq!(flat[0].total_primary_count, 7);
        assert_eq!(flat[0].total_highlight_count, 3);
        assert_eq!(
            flat[0].effective_highlight_label.as_deref(),
            Some("@me")
        );
    }

    #[test]
    fn test_private_sanitization_and_clean_session_roundtrip() {
        let mut tree = TabTree::<TestRoute>::new();
        let pub_tab = tree.add_tab(
            None,
            "Public Note".to_string(),
            ShellTabKind::View(TestRoute::Note("public".to_string())),
        );
        tree.navigate_tab_in_place(
            pub_tab,
            "Public Note v2".to_string(),
            ShellTabKind::View(TestRoute::Note("public-v2".to_string())),
        );
        let priv_tab = tree.add_private_tab(
            None,
            "Secret Note".to_string(),
            ShellTabKind::View(TestRoute::Note("secret".to_string())),
        );
        assert!(tree.get_node(priv_tab).unwrap().is_private);

        // Close private tab -> goes to private_closed_tabs, never persisted
        let sub = tree.extract_subtree(priv_tab).unwrap();
        tree.push_closed_tab(sub);
        assert_eq!(tree.private_closed_tabs.len(), 1);

        let dir = std::env::temp_dir().join(format!(
            "bough_core_test_{}_{}",
            std::process::id(),
            pub_tab
        ));
        let session_file = dir.join("session.json");
        tree.save_session_to(&session_file).expect("save session");

        let restored =
            TabTree::<TestRoute>::load_session_from(&session_file).expect("load session");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(restored.nodes.len(), 1);
        assert!(restored.private_closed_tabs.is_empty());
        assert!(restored.can_go_back(pub_tab));
    }

    #[test]
    fn test_shell_keybind_compilation_and_input_blocking() {
        let compiled = CompiledKeybinds::<ShellCommand>::default();
        let back_input =
            KeyPressInput::named(DomainNamedKey::ArrowLeft, DomainKeyCode::ArrowLeft).with_alt();
        assert_eq!(
            parse_action_with_compiled(&back_input, false, &compiled),
            Some(ShellCommand::NavigateBack)
        );
        // Arrow keys must be blocked when a text input holds focus
        assert_eq!(
            parse_action_with_compiled(&back_input, true, &compiled),
            None
        );

        let url_input = KeyPressInput::char("l", DomainKeyCode::KeyL).with_ctrl();
        assert_eq!(
            parse_action_with_compiled(&url_input, true, &compiled),
            Some(ShellCommand::FocusUrlInput)
        );
    }

    #[test]
    fn test_tree_drag_drop_ancestor_promotion_and_closed_history() {
        let mut tree = TabTree::<TestRoute>::new();
        let t1 = tree.add_tab(
            None,
            "Root A".to_string(),
            ShellTabKind::View(TestRoute::Note("a".to_string())),
        );
        let t2 = tree.add_tab(
            Some(t1),
            "Child B".to_string(),
            ShellTabKind::View(TestRoute::Note("b".to_string())),
        );
        let t3 = tree.add_tab(
            None,
            "Root C".to_string(),
            ShellTabKind::View(TestRoute::Bookmark(3)),
        );

        // Dropping parent t1 into its own child t2 promotes t2 to root and nests t1 inside t2
        assert!(tree.drop_into(t1, t2));
        assert_eq!(tree.get_node(t2).unwrap().parent_id, None);
        assert_eq!(tree.get_node(t2).unwrap().children, vec![t1]);
        assert_eq!(tree.get_node(t1).unwrap().parent_id, Some(t2));

        // Indent t3 under preceding root sibling t2, then outdent back to root
        assert!(tree.increase_indent(t3));
        assert_eq!(tree.get_node(t3).unwrap().parent_id, Some(t2));
        assert!(tree.decrease_indent(t3));
        assert_eq!(tree.get_node(t3).unwrap().parent_id, None);

        // Extract and record t2 subtree in closed_tabs, then reopen
        let sub = tree.extract_subtree(t2).expect("extract subtree");
        assert_eq!(sub.descendant_count(), 1);
        tree.push_closed_tab(sub);
        assert_eq!(tree.closed_tabs.len(), 1);
        let reopened = tree.reopen_last_closed_tab().expect("reopen subtree");
        assert_eq!(reopened, t2);
        assert_eq!(tree.get_node(t1).unwrap().parent_id, Some(t2));
    }

    #[test]
    fn test_focus_or_open_respects_privacy_and_replaces_blank_tab() {
        let mut tree = TabTree::<TestRoute>::new();
        let pub_note = tree.add_tab(
            None,
            "Shared Note".to_string(),
            ShellTabKind::View(TestRoute::Note("shared".to_string())),
        );
        let blank_tab = tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        assert_eq!(tree.nodes.len(), 2);

        // FocusOrOpen from a regular Blank tab removes the Blank tab and focuses pub_note
        let out = tree.apply_nav_action(
            Some(blank_tab),
            NavAction::FocusOrOpen {
                title: "Shared Note".to_string(),
                route: TestRoute::Note("shared".to_string()),
                focus: true,
            },
            PartialEq::eq,
        );
        assert!(out.was_existing);
        assert_eq!(out.tab_id, pub_note);
        assert_eq!(tree.nodes.len(), 1);

        // FocusOrOpen from a Private Blank tab does NOT reuse the regular tab
        let priv_blank = tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        let priv_out = tree.apply_nav_action(
            Some(priv_blank),
            NavAction::FocusOrOpen {
                title: "Shared Note".to_string(),
                route: TestRoute::Note("shared".to_string()),
                focus: true,
            },
            PartialEq::eq,
        );
        assert!(!priv_out.was_existing);
        assert_eq!(priv_out.tab_id, priv_blank);
        assert!(tree.get_node(priv_blank).unwrap().is_private);
    }
}
