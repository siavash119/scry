pub mod default_views;
pub mod input_capture;
pub mod ipc;
pub mod page_layout;
pub mod plugin;
pub mod profile;
pub mod router;
pub mod search_bar;
pub mod settings_view;
pub mod shell;
pub mod sidebar;
pub mod theme;
pub mod toolbar;

pub use bough_core::*;
pub use default_views::{
    DefaultViewMessage, build_container_mode_bar, view_blank_tab, view_container_overview,
    view_container_overview_with_bar, view_container_unified_feed, view_dormant_plugin_tab,
    view_unclaimed_url_tab,
};
pub use input_capture::{FocusKeyboardCapturer, capture_focused_keyboard, key_press_input_from_iced};
pub use ipc::{ipc_listener_subscription, send_external_open_if_running};
pub use page_layout::PageLayout;
pub use plugin::{
    AppWindowState, AuxWindowAction, AuxiliaryWindowSpec, CrossUrlMode, CrossUrlRequest,
    OpenPluginContainer, OpenPluginTab, PluginHeaderAction, PluginOutcome, PluginRoute,
    PluginRouteMeta, PluginSettingsSection, PluginUpdateContext, PluginViewContext,
    RouteInPlaceUpdate, SYSTEM_PLUGIN_ID, SettingsStatus, ViewPlugin,
};
pub use profile::{
    PluginContext, ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking,
    pick_directory, pick_open_file, pick_open_settings_file, pick_save_file,
    pick_save_settings_file,
};
pub use router::{
    DynPluginMessage, RouterHeaderAction, RouterMessage, ViewRouter, collect_view_descendants,
};
pub use search_bar::{
    BOTTOM_SEARCH_INPUT_ID, SearchBar, SearchBarMessage, SearchStatus, TabSearchState,
};
pub use settings_view::{
    PendingSettingsReset, PluginSettingsSummary, SETTINGS_STATUS_FOOTER_HEIGHT,
    SETTINGS_TOP_NAV_BREAKPOINT, SettingsBackupStatus, SettingsBackupUiState, SettingsViewContext,
    ShellSettingsMessage, ordered_settings_sections, settings_detail_pane_size, view_settings_tab,
};
pub use shell::{ActiveAuxWindow, BrowserShell, ShellMessage};
pub use sidebar::{
    DropPosition, DropTarget, SIDEBAR_URL_INPUT_ID, Sidebar, SidebarActionSpec, SidebarHeaderButton,
    SidebarMessage, SidebarViewParams, TAB_RENAME_INPUT_ID, TabBlinkState, is_tab_title_cut_off,
    truncate_tab_title,
};
pub use theme::{
    AppPalette, CustomColorsExt, DARK_PALETTE, LIGHT_PALETTE, checkbox_style, color_to_hex,
    contrast_text_on_highlight, hex_to_color, palette_to_iced_theme, resolve_palette,
    text_editor_style, text_input_style, text_selection_color, validated_text_input_style,
};
pub use toolbar::{
    FILTER_POSTS_INPUT_ID, Toolbar, toolbar_button, toolbar_button_style, toolbar_container,
    toolbar_disabled_button_style, toolbar_pill, toolbar_refresh_button, toolbar_search_input,
    toolbar_toggle_button, toolbar_toggle_button_style,
};

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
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

    #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct DummyNoteRoute {
        slug: String,
    }

    #[derive(Debug, Clone)]
    enum DummyMsg {
        OpenLink(String),
    }

    struct DummyNotesPlugin;
    impl ViewPlugin for DummyNotesPlugin {
        type Route = DummyNoteRoute;
        type Settings = ();
        type Message = DummyMsg;

        fn id(&self) -> &'static str {
            "notes"
        }

        fn name(&self) -> &'static str {
            "Notes"
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("note://{}", route.slug)),
                default_title: format!("Note: {}", route.slug),
                icon: "📝".to_string(),
                display_type: "Note".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
            let slug = input.strip_prefix("note://")?;
            let route = DummyNoteRoute {
                slug: slug.to_string(),
            };
            Some((
                NavAction::FocusOrOpen {
                    title: format!("Note: {}", slug),
                    route,
                    focus: true,
                },
                Task::none(),
            ))
        }

        fn update(
            &mut self,
            ctx: PluginUpdateContext,
            msg: Self::Message,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            match msg {
                DummyMsg::OpenLink(slug) => PluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::ReplaceActive {
                        route: DummyNoteRoute { slug: slug.clone() },
                        title: format!("Note: {}", slug),
                    },
                ),
            }
        }

        fn view<'a>(
            &'a self,
            _tab_id: TabId,
            route: &Self::Route,
            ctx: PluginViewContext<'a>,
        ) -> Element<'a, Self::Message> {
            iced::widget::text(format!("Note: {}", route.slug))
                .color(ctx.palette.text_primary)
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
    fn test_browser_shell_view_router_navigation_search_settings_and_theme_override() {
        let tmp = std::env::temp_dir().join(format!(
            "bough-iced-unit-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let profile = ShellProfile::sandboxed("bough-test", "Bough Test", false, &tmp);
        let router = ViewRouter::new()
            .with_plugin(DummyNotesPlugin)
            .with_initial_typed_tab::<DummyNotesPlugin>(
                "notes",
                None,
                &DummyNoteRoute {
                    slug: "welcome".to_string(),
                },
            );

        let (mut shell, _) = BrowserShell::new(profile, router);
        let active_id = shell.tab_tree.active_tab_id.unwrap_or(0);
        assert!(!shell.tab_tree.can_go_back(active_id));

        // Navigate in place via ReplaceActive
        let _ = shell.send_plugin_message::<DummyNotesPlugin>(
            "notes",
            DummyMsg::OpenLink("architecture".to_string()),
        );
        assert_eq!(
            shell
                .tab_tree
                .get_active_tab()
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://architecture".to_string())
        );
        assert!(shell.tab_tree.can_go_back(active_id));

        // Step back & forward
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::NavigateBack));
        assert_eq!(
            shell
                .tab_tree
                .get_active_tab()
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://welcome".to_string())
        );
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

        // PluginThemeOverride re-themes entire window by default, and keep_sidebar_global_theme locks sidebar
        let _ = shell.update(ShellMessage::SettingsUi(
            ShellSettingsMessage::SetPluginThemeOverride {
                plugin_id: "notes".to_string(),
                theme: Some("yotsuba_b".to_string()),
            },
        ));
        let yotsuba_b_pal = resolve_palette("yotsuba_b", None);
        assert_eq!(shell.content_palette_for_tree(&shell.tab_tree), yotsuba_b_pal);
        assert_eq!(shell.sidebar_palette_for_tree(&shell.tab_tree), yotsuba_b_pal);

        let _ = shell.update(ShellMessage::SettingsUi(
            ShellSettingsMessage::ToggleKeepSidebarGlobal(true),
        ));
        assert_eq!(shell.content_palette_for_tree(&shell.tab_tree), yotsuba_b_pal);
        assert_eq!(shell.sidebar_palette_for_tree(&shell.tab_tree), DARK_PALETTE);

        // OpenSettings opens the standalone singleton SettingsWindow without creating or replacing tabs
        let count_before_settings = shell.tab_tree.nodes.len();
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
        assert!(shell.is_settings_window_open);
        let settings_wid = shell.settings_window_id.expect("settings window id");
        assert_eq!(shell.tab_tree.nodes.len(), count_before_settings);
        assert_eq!(shell.sidebar_url_input, "note://architecture");
        assert_eq!(
            shell.window_title(settings_wid),
            format!("{} — Settings", shell.profile.app_name)
        );
        // SettingsWindow always uses Global Shell Theme even when active plugin has PluginThemeOverride
        assert_eq!(
            shell.theme(settings_wid).seed().background,
            DARK_PALETTE.bg_base
        );

        let _ = shell.open_settings(Some("plugins"));
        assert_eq!(shell.settings_window_id, Some(settings_wid));
        assert_eq!(shell.settings_window_section, "plugins");
        assert_eq!(shell.tab_tree.nodes.len(), count_before_settings);
        drop(shell.view_window(settings_wid));

        // Entering bough://settings/<section> in URL bar still opens an inline SettingsTab with independent section
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "bough://settings/privacy".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        assert_eq!(shell.sidebar_url_input, "bough://settings/privacy");
        assert_eq!(shell.settings_window_section, "plugins");

        // Unclaimed external URL from CLI opens safe bough://unclaimed tab when no explicit fallback browser is set
        let _ = shell.handle_external_open(ExternalOpenRequest {
            urls: vec!["https://example.org/unclaimed".to_string()],
            ..Default::default()
        });
        assert!(shell.external_urls_launched.is_empty());
        assert_eq!(
            shell
                .tab_tree
                .get_active_tab()
                .and_then(|t| match &t.kind {
                    ShellTabKind::View(r) => r.unclaimed_url().map(str::to_string),
                    _ => None,
                }),
            Some("https://example.org/unclaimed".to_string())
        );

        // Build full view tree to verify widget construction never panics
        let _elem = shell.view();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
