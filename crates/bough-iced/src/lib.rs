pub mod default_views;
pub mod host;
pub mod input_capture;
pub mod page_layout;
pub mod router;
pub mod search_bar;
pub mod shell;
pub mod sidebar;
pub mod theme;
pub mod toolbar;

pub use bough_core::*;
pub use default_views::{view_blank_tab, view_container_overview, DefaultViewMessage};
pub use host::{AppWindowState, BrowserHost, HostOutcome};
pub use input_capture::{capture_focused_keyboard, key_press_input_from_iced, FocusKeyboardCapturer};
pub use page_layout::PageLayout;
pub use router::{PluginRoute, RouterHeaderAction, RouterMessage, ViewPlugin, ViewRouter};
pub use search_bar::{
    SearchBar, SearchBarMessage, SearchStatus, TabSearchState, BOTTOM_SEARCH_INPUT_ID,
};
pub use shell::{BrowserShell, ShellMessage};
pub use sidebar::{
    is_tab_title_cut_off, truncate_tab_title, DropPosition, DropTarget, Sidebar, SidebarActionSpec,
    SidebarHeaderButton, SidebarMessage, SidebarViewParams, TabBlinkState, SIDEBAR_URL_INPUT_ID,
    TAB_RENAME_INPUT_ID,
};
pub use theme::{
    checkbox_style, color_to_hex, hex_to_color, resolve_palette, text_editor_style,
    text_input_style, text_selection_color, AppPalette, CustomColorsExt, DARK_PALETTE,
    LIGHT_PALETTE,
};
pub use toolbar::{
    toolbar_button, toolbar_button_style, toolbar_container, toolbar_disabled_button_style,
    toolbar_pill, toolbar_refresh_button, toolbar_search_input, toolbar_toggle_button,
    toolbar_toggle_button_style, Toolbar, FILTER_POSTS_INPUT_ID,
};

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use iced::advanced::Widget as _;
    use iced::{Element, Size, Task, Widget};

    #[test]
    fn test_bough_iced_ui_labels_contain_no_keybind_reminders_and_no_unwraps() {
        let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let forbidden_ui = ["(Ctrl+", "(Alt+", "(Shift+", "[Ctrl+", "[Alt+"];

        for entry in std::fs::read_dir(&src_dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            let prod_part = content.split("#[cfg(test)]").next().unwrap_or(&content);
            for pat in forbidden_ui {
                assert!(
                    !prod_part.contains(pat),
                    "Forbidden keybind reminder '{}' found in {}",
                    pat,
                    path.display()
                );
            }
            assert!(
                !prod_part.contains(".unwrap()"),
                "Production .unwrap() found in {}",
                path.display()
            );
            assert!(
                !prod_part.contains(".expect("),
                "Production .expect( found in {}",
                path.display()
            );
        }
    }

    #[tokio::test]
    async fn test_toolbar_wraps_without_squeezing_or_overflowing_on_narrow_window() {
        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        let build = || -> Element<'static, &'static str> {
            Toolbar::new(&DARK_PALETTE)
                .push_button("← Back", "back")
                .title("Workspace Document #42")
                .push_pill("142 lines")
                .push_pill("38 links")
                .push_toggle_button("✏ Edit", false, "edit")
                .push_button("📸 Export", "export")
                .push_toggle_button("All Sections", true, "all")
                .push_toggle_button("🔖 Pinned", false, "pinned")
                .search("Filter", "", |_| "filter")
                .refresh(false, "refresh")
                .view()
        };

        let mut wide_elem = build();
        let mut wide_tree = Tree::empty();
        wide_tree.diff(&mut wide_elem);
        let wide_limits = layout::Limits::new(Size::ZERO, Size::new(1600.0, 1000.0));
        wide_elem.layout(&mut wide_tree, &renderer, &wide_limits);
        assert!(wide_tree.size.height <= 60.0);

        let mut narrow_elem = build();
        let mut narrow_tree = Tree::empty();
        narrow_tree.diff(&mut narrow_elem);
        let narrow_limits = layout::Limits::new(Size::ZERO, Size::new(520.0, 1000.0));
        narrow_elem.layout(&mut narrow_tree, &renderer, &narrow_limits);
        assert!(narrow_tree.size.height > wide_tree.size.height);
    }

    #[derive(Debug, Clone)]
    enum DummyMsg {
        OpenLink(String, String),
    }

    struct DummyNotesPlugin;
    impl ViewPlugin for DummyNotesPlugin {
        type Message = DummyMsg;

        fn id(&self) -> &'static str {
            "notes"
        }

        fn parse_url(
            &mut self,
            input: &str,
            _is_private: bool,
        ) -> Option<(PluginRoute, Task<Self::Message>)> {
            let slug = input.strip_prefix("note://")?;
            Some((
                PluginRoute {
                    plugin_id: "notes".to_string(),
                    uri: format!("note://{}", slug),
                    title: format!("Note: {}", slug),
                    icon: "📝".to_string(),
                },
                Task::none(),
            ))
        }

        fn update(
            &mut self,
            active_tab: Option<TabId>,
            _is_private: bool,
            msg: Self::Message,
        ) -> HostOutcome<PluginRoute, Self::Message> {
            match msg {
                DummyMsg::OpenLink(slug, title) => HostOutcome::none().with_nav(
                    active_tab,
                    NavAction::ReplaceActive {
                        route: PluginRoute {
                            plugin_id: "notes".to_string(),
                            uri: format!("note://{}", slug),
                            title,
                            icon: "📝".to_string(),
                        },
                        title: format!("Note: {}", slug),
                    },
                ),
            }
        }

        fn view<'a>(
            &'a self,
            _tab_id: TabId,
            route: &'a PluginRoute,
            _is_private: bool,
            _search: Option<&'a TabSearchState>,
            palette: &'a AppPalette,
        ) -> Element<'a, Self::Message> {
            iced::widget::text(route.title.clone())
                .color(palette.text_primary)
                .boxed()
        }

        fn search_status(&self, _tab_id: TabId, query: &str) -> SearchStatus {
            if query.eq_ignore_ascii_case("rust") {
                SearchStatus {
                    match_count: 3,
                    current_match_idx: Some(0),
                }
            } else {
                SearchStatus::default()
            }
        }
    }

    #[test]
    fn test_browser_shell_view_router_navigation_search_and_history() {
        let router = ViewRouter::new("Bough Test")
            .with_plugin(DummyNotesPlugin)
            .with_initial_tab(
                None,
                PluginRoute {
                    plugin_id: "notes".to_string(),
                    uri: "note://welcome".to_string(),
                    title: "Note: welcome".to_string(),
                    icon: "📝".to_string(),
                },
            );
        let (mut shell, _) = BrowserShell::new(router);
        let active_id = shell.tab_tree.active_tab_id.unwrap_or(0);
        assert!(!shell.tab_tree.can_go_back(active_id));

        // Navigate in place via ReplaceActive
        let _ = shell.update(ShellMessage::View(RouterMessage {
            plugin_id: "notes".to_string(),
            payload: Box::new(DummyMsg::OpenLink(
                "architecture".to_string(),
                "Note: architecture".to_string(),
            )),
        }));
        assert_eq!(
            shell
                .tab_tree
                .get_active_tab()
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://architecture".to_string())
        );
        assert!(shell.tab_tree.can_go_back(active_id));

        // Step back via SidebarMessage::NavigateBack
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::NavigateBack));
        assert_eq!(
            shell
                .tab_tree
                .get_active_tab()
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://welcome".to_string())
        );
        assert!(shell.tab_tree.can_go_forward(active_id));

        // Step forward via ShellCommand::NavigateForward
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NavigateForward));
        assert_eq!(
            shell
                .tab_tree
                .get_active_tab()
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://architecture".to_string())
        );

        // Search bar query & status
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSearch));
        assert!(shell.is_search_open);
        let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
            "rust".to_string(),
        )));
        assert_eq!(
            shell.host.search_status(active_id, "rust"),
            SearchStatus {
                match_count: 3,
                current_match_idx: Some(0),
            }
        );

        // Build full view tree to verify widget construction never panics
        let _elem = shell.view();
    }
}
