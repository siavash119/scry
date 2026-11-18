pub mod default_views;
pub mod dockable_panel;
pub mod input_capture;
pub mod ipc;
pub mod media;
pub mod page_layout;
pub mod plugin;
pub mod profile;
pub mod router;
pub mod scroll_ops;
pub mod search_bar;
pub mod settings_controller;
pub mod settings_form;
pub mod settings_view;
pub mod shell;
pub mod sidebar;
pub mod theme;
pub mod toolbar;
pub mod universal_card;
pub mod virtual_stream;
pub mod workspace;

pub use bough_core::*;
pub use default_views::{
    DefaultViewMessage, build_container_mode_bar, estimate_unified_feed_item_heights,
    estimate_unified_feed_item_heights_with_search, unified_feed_card_id, unified_feed_open_btn_id,
    unified_feed_scroller_id, view_blank_tab, view_container_overview,
    view_container_overview_with_bar, view_container_unified_feed, view_dormant_plugin_tab,
    view_unclaimed_url_tab,
};
pub use dockable_panel::{
    DOCKABLE_AUTO_DETACH_MARGIN, DOCKABLE_COLLAPSED_HEIGHT, DockableDragOutcome,
    DockablePanelAction, DockablePanelContent, DockablePanelId, DockablePanelState,
    FloatingPanelOverlay, view_detached_panel, view_docked_panel,
};
pub use input_capture::{
    FocusKeyboardCapturer, FocusSelectAllRecorder, capture_focused_keyboard, focus_and_select_all,
    focus_and_select_all_operation, key_press_input_from_iced,
};
pub use ipc::{ipc_listener_subscription, send_external_open_if_running};
pub use media::{
    AspectFittedImage, ExternalMediaPlayer, GifAnimation, GifFrame, MAX_SYNC_RGBA_PIXELS,
    MediaCache, SharedPrivateBytes, aspect_fitted_image, compute_aspect_fitted_size,
    compute_fitted_expanded_image_dims, compute_thumbnail_pixel_dims, fallback_transparent_handle,
    handle_pixel_dimensions, load_image_handle_from_bytes, load_image_handle_from_path,
    open_native_media_player, resolve_effective_intrinsic_size, rgba_image_handle_capped,
    should_push_down_expanded_media, try_load_image_handle_from_path,
};
pub use page_layout::PageLayout;
pub use plugin::{
    CrossUrlMode, CrossUrlRequest, LivePluginTab, OpenPanelInfo, PluginEvent, PluginHeaderAction,
    PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginPanelAction, PluginRoute,
    PluginRouteMeta, PluginSettingsSection, PluginSnapshot, PluginStateRef, PluginTopology,
    PluginUpdateContext, PluginViewContext, RouteInPlaceUpdate, SYSTEM_PLUGIN_ID, SettingsStatus,
    ViewPlugin,
};
pub use profile::{
    PluginContext, ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking,
    pick_directory, pick_open_file, pick_open_settings_file, pick_save_file,
    pick_save_settings_file,
};
pub use router::{
    DynPluginMessage, RouterHeaderAction, RouterMessage, ViewRouter, collect_view_descendants,
};
pub use scroll_ops::{
    DEFAULT_SCROLL_INSET, ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement,
    compute_collapse_scroll_delta, compute_expanded_media_scroll_delta,
    compute_expanded_media_scroll_delta_with_inset, compute_placement_scroll_delta,
    compute_placement_scroll_delta_with_inset, find_bounds, find_expanded_media_bounds,
    scroll_expanded_media_into_view, scroll_into_view, scroll_into_view_with_inset,
};
pub use search_bar::{
    BOTTOM_SEARCH_INPUT_ID, SearchBar, SearchBarMessage, SearchStatus, TabSearchState,
    bottom_search_input_id,
};
pub use settings_controller::{
    ProfilePathKind, SettingsController, SettingsEvent, SettingsOutcome, SettingsSurface,
};
pub use settings_form::{
    SETTINGS_ROW_STACK_BREAKPOINT, SettingsPathRowSpec, settings_card, settings_danger_button,
    settings_path_row, settings_reset_chip, settings_row, settings_segmented_buttons,
    settings_stepper, settings_toggle_row,
};
pub use settings_view::{
    PendingSettingsReset, PluginSettingsSummary, SETTINGS_DETAIL_PANE_ID,
    SETTINGS_STATUS_FOOTER_HEIGHT, SETTINGS_STATUS_FOOTER_ID, SETTINGS_TOP_NAV_BREAKPOINT,
    SettingsBackupStatus, ordered_settings_sections, settings_detail_pane_size,
};
pub use shell::{BrowserShell, ShellMessage};
pub use sidebar::{
    DropPosition, DropTarget, SIDEBAR_URL_INPUT_ID, Sidebar, SidebarActionSpec,
    SidebarHeaderButton, SidebarMessage, SidebarViewParams, TAB_RENAME_INPUT_ID, TabBlinkState,
    is_tab_title_cut_off, sidebar_url_input_id, tab_rename_input_id, truncate_tab_title,
};
pub use theme::{
    AppPalette, CustomColorsExt, DARK_PALETTE, LIGHT_PALETTE, checkbox_style, color_to_hex,
    contrast_text_on_color, contrast_text_on_highlight, hex_to_color, palette_to_iced_theme,
    resolve_palette, text_editor_style, text_input_style, text_selection_color,
    validated_text_input_style,
};
pub use toolbar::{
    FILTER_POSTS_INPUT_ID, Toolbar, filter_posts_input_id, toolbar_button, toolbar_button_style,
    toolbar_container, toolbar_disabled_button_style, toolbar_pill, toolbar_refresh_button,
    toolbar_search_input, toolbar_search_input_with_id, toolbar_toggle_button,
    toolbar_toggle_button_style,
};
pub use universal_card::{
    CardMediaSpec, HeaderItemSpec, UniversalCard, UniversalCardSpec, WrappedPillsSpec,
    compute_universal_card_geometry, compute_universal_card_width, measure_exact_text_height,
    measure_exact_text_size, universal_card_action_button, universal_card_pill,
};
pub use virtual_stream::{
    BOTTOM_SPACER_KEY, KeyedVirtualColumn, MIDDLE_SPACER_KEY, MeasuredLayoutCache, PLACEHOLDER_KEY,
    TOP_SPACER_KEY, VirtualStreamConfig, VirtualStreamController, VirtualStreamMessage,
    VirtualStreamOutcome, compute_stream_geometry_key,
};
pub use workspace::{ShellWorkspace, WindowChrome};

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
        ToggleScratch,
    }

    #[derive(Debug, Default)]
    struct DummyNotesPlugin {
        panel_closed_count: usize,
    }

    impl ViewPlugin for DummyNotesPlugin {
        type Route = DummyNoteRoute;
        type Settings = ();
        type Message = DummyMsg;
        type TabState = String;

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
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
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
                DummyMsg::ToggleScratch => PluginOutcome::none().with_panel_action(
                    PluginPanelAction::Toggle {
                        panel_key: "scratch".to_string(),
                    },
                ),
            }
        }

        fn on_event(
            &mut self,
            _ctx: PluginUpdateContext,
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
            event: PluginEvent<Self::Route>,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            if let PluginEvent::PanelClosed { panel_key, .. } = event
                && panel_key == "scratch"
            {
                self.panel_closed_count += 1;
            }
            PluginOutcome::none()
        }

        fn view<'a>(
            &'a self,
            _tab_id: TabId,
            route: &Self::Route,
            _snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
            ctx: PluginViewContext<'a>,
        ) -> Element<'a, Self::Message> {
            iced::widget::text(format!("Note: {}", route.slug))
                .color(ctx.palette.text_primary)
                .boxed()
        }

        fn is_panel_active(
            &self,
            panel_key: &str,
            _target_tab: Option<TabId>,
            _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
        ) -> bool {
            panel_key == "scratch"
        }

        fn view_panel<'a>(
            &'a self,
            panel_key: &str,
            _target_tab: Option<TabId>,
            _snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
            _window_size: iced::Size,
            _is_detached: bool,
            palette: AppPalette,
        ) -> Option<DockablePanelContent<'a, Self::Message>> {
            if panel_key == "scratch" {
                Some(DockablePanelContent::new(
                    "Scratchpad",
                    iced::widget::text("Scratch body")
                        .color(palette.text_primary)
                        .boxed(),
                ))
            } else {
                None
            }
        }

        fn search_status(
            &self,
            _tab_id: TabId,
            query: &str,
            _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
        ) -> SearchStatus {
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
            .with_plugin(DummyNotesPlugin::default())
            .with_initial_typed_tab::<DummyNotesPlugin>(
                "notes",
                None,
                &DummyNoteRoute {
                    slug: "welcome".to_string(),
                },
            );

        let (mut shell, _) = BrowserShell::new(profile, router);
        let active_id = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .unwrap_or(0);
        assert!(
            !shell
                .focused_tree()
                .is_some_and(|t| t.can_go_back(active_id))
        );

        // Navigate in place via ReplaceActive
        let _ = shell.send_plugin_message::<DummyNotesPlugin>(
            "notes",
            DummyMsg::OpenLink("architecture".to_string()),
        );
        assert_eq!(
            shell
                .focused_tree()
                .and_then(|t| t.get_active_tab())
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://architecture".to_string())
        );
        assert!(
            shell
                .focused_tree()
                .is_some_and(|t| t.can_go_back(active_id))
        );

        // Step back & forward
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::NavigateBack));
        assert_eq!(
            shell
                .focused_tree()
                .and_then(|t| t.get_active_tab())
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://welcome".to_string())
        );
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NavigateForward));
        assert_eq!(
            shell
                .focused_tree()
                .and_then(|t| t.get_active_tab())
                .and_then(|t| t.kind.canonical_uri()),
            Some("note://architecture".to_string())
        );

        // DockablePanel Toggle, rendering, and Escape CloseOverlay
        let _ = shell.send_plugin_message::<DummyNotesPlugin>("notes", DummyMsg::ToggleScratch);
        assert!(
            shell
                .dockable_panel("notes", "scratch")
                .is_some_and(|st| st.is_open && !st.is_detached)
        );
        drop(shell.view());
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseOverlay));
        assert!(
            shell
                .dockable_panel("notes", "scratch")
                .is_some_and(|st| !st.is_open)
        );
        assert_eq!(
            shell
                .plugin::<DummyNotesPlugin>("notes")
                .map(|p| p.panel_closed_count),
            Some(1)
        );

        // Search bar query & status
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSearch));
        assert!(shell.is_search_open());
        let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
            "rust".to_string(),
        )));

        // PluginThemeOverride re-themes entire window by default, and keep_sidebar_global_theme locks sidebar
        let _ = shell.apply_settings(|s, _| {
            s.set_plugin_theme_override("notes", Some("yotsuba_b".to_string()))
        });
        let yotsuba_b_pal = resolve_palette("yotsuba_b", None);
        let tree_ref = shell.focused_tree().expect("focused tree");
        assert_eq!(shell.content_palette_for_tree(tree_ref), yotsuba_b_pal);
        assert_eq!(shell.sidebar_palette_for_tree(tree_ref), yotsuba_b_pal);

        shell.settings_mut().set_keep_sidebar_global(true);
        let tree_ref = shell.focused_tree().expect("focused tree");
        assert_eq!(shell.content_palette_for_tree(tree_ref), yotsuba_b_pal);
        assert_eq!(shell.sidebar_palette_for_tree(tree_ref), DARK_PALETTE);

        // OpenSettings opens the standalone singleton SettingsWindow without creating or replacing tabs
        let count_before_settings = shell.focused_tree().map(|t| t.nodes.len()).unwrap_or(0);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
        assert!(shell.is_settings_window_open());
        let settings_wid = shell.settings_window_id().expect("settings window id");
        assert_eq!(
            shell.focused_tree().map(|t| t.nodes.len()).unwrap_or(0),
            count_before_settings
        );
        assert_eq!(shell.active_url_input(), "note://architecture");
        assert_eq!(
            shell.window_title(settings_wid),
            format!("{} — Settings", shell.profile().app_name)
        );
        assert_eq!(
            shell.theme(settings_wid).seed().background,
            DARK_PALETTE.bg_base
        );

        let _ = shell.open_settings(Some("backup"));
        assert_eq!(shell.settings_window_id(), Some(settings_wid));
        assert_eq!(shell.settings_window_section(), "backup");
        drop(shell.view_window(settings_wid));

        // Verify Q11 backup path row actions (set_backup_path_draft, open_backup_folder, reset_backup_path)
        let custom_backup = tmp.join("backups").join("custom-bundle.json");
        shell
            .settings_mut()
            .set_backup_path_draft(custom_backup.to_string_lossy().into_owned());
        shell.settings_mut().open_backup_folder();
        assert_eq!(
            shell.opened_profile_folders().last(),
            Some(&tmp.join("backups"))
        );
        shell.settings_mut().reset_backup_path();
        assert_eq!(
            shell.settings().backup_path_draft(),
            shell
                .profile()
                .default_settings_backup_path()
                .to_string_lossy()
                .as_ref()
        );

        let _ = shell.open_settings(Some("plugins"));
        assert_eq!(shell.settings_window_section(), "plugins");

        // Entering bough://settings/<section> in URL bar still opens an inline SettingsTab with independent section
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "bough://settings/privacy".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        assert_eq!(shell.active_url_input(), "bough://settings/privacy");
        assert_eq!(shell.settings_window_section(), "plugins");

        // Unclaimed external URL from CLI opens safe bough://unclaimed tab when no explicit fallback browser is set
        let _ = shell.handle_external_open(ExternalOpenRequest {
            urls: vec!["https://example.org/unclaimed".to_string()],
            ..Default::default()
        });
        assert!(shell.external_urls_launched().is_empty());
        assert_eq!(
            shell
                .focused_tree()
                .and_then(|t| t.get_active_tab())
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

    #[tokio::test]
    async fn test_universal_card_width_modes_virtual_stream_culling_and_two_phase_stabilization() {
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::{Layout, Shell};
        use iced::{Length, Point, Rectangle};
        use std::borrow::Cow;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        // 1. cosmic_text exact text measurement wraps taller on narrower width
        let sample = " Cross-plugin virtualized card stream with exact cosmic_text shaping ".repeat(6);
        let wide_sz = measure_exact_text_size(&sample, 13.0, 800.0);
        let narrow_sz = measure_exact_text_size(&sample, 13.0, 260.0);
        assert!(narrow_sz.height > wide_sz.height);
        assert!((measure_exact_text_height(&sample, 13.0, 260.0) - narrow_sz.height).abs() < 0.01);

        // 2. UniversalCard + UniversalCardSpec width modes (Tight, Fixed, Expand) & body_id split-padding
        let short_spec = UniversalCardSpec {
            header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("📝 Notes"),
                font_size: 11.0,
                horizontal_padding: 12.0,
            }],
            right_header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("Open →"),
                font_size: 12.0,
                horizontal_padding: 16.0,
            }],
            body_text: Some(Cow::Borrowed("Short note")),
            ..UniversalCardSpec::default()
        };
        let (tight_len, tight_w, tight_est_h) = compute_universal_card_geometry(
            &short_spec,
            CardWidthMode::Tight,
            760.0,
            960.0,
            700.0,
            32.0,
            true,
        );
        let (_, fixed_w, _) = compute_universal_card_geometry(
            &short_spec,
            CardWidthMode::Fixed,
            640.0,
            960.0,
            700.0,
            32.0,
            true,
        );
        let (expand_len, expand_w, _) = compute_universal_card_geometry(
            &short_spec,
            CardWidthMode::Expand,
            640.0,
            960.0,
            700.0,
            32.0,
            true,
        );
        assert!(matches!(tight_len, Length::Fixed(_)));
        assert!(tight_w < 500.0, "Tight short card should shrink below 500px, got {tight_w}");
        assert!((fixed_w - 640.0).abs() < 0.5);
        assert_eq!(expand_len, Length::Fill);
        assert!((expand_w - 928.0).abs() < 0.5);

        let mut card_el: Element<'_, ()> = UniversalCard::new(0, &DARK_PALETTE)
            .id("root_card_0")
            .body_id("root_body_0")
            .width(tight_len)
            .focused(true)
            .matched(true)
            .push_header_item(universal_card_pill("📝 Notes", &DARK_PALETTE))
            .push_right_header_item(universal_card_action_button("Open →", None, &DARK_PALETTE))
            .body(
                iced::widget::text("Short note")
                    .size(13)
                    .color(DARK_PALETTE.text_primary)
                    .boxed(),
            )
            .into_element();
        let mut card_tree = Tree::empty();
        card_tree.diff(&mut card_el);
        card_el.layout(
            &mut card_tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(928.0, 1000.0)),
        );
        assert!(
            (card_tree.size.width - tight_w).abs() <= 2.0,
            "Tight layout width {} vs spec {}",
            card_tree.size.width,
            tight_w
        );
        assert!(
            (card_tree.size.height - tight_est_h).abs() <= 6.0,
            "Tight layout height {} vs spec {}",
            card_tree.size.height,
            tight_est_h
        );

        // 3. VirtualStreamController with 320 UniversalCards: two-slice mounting & two-phase stabilization
        let mut ctrl = VirtualStreamController::<()>::new();
        ctrl.stream.focused_idx = 290;
        let win_size = Size::new(960.0, 700.0);

        let build_stream = |ctrl: &VirtualStreamController<()>| -> Element<'static, VirtualStreamMessage<()>> {
            let mut cfg = VirtualStreamConfig::new("test_stream_scroller");
            cfg.width_mode = CardWidthMode::Expand;
            ctrl.view_cards(
                320,
                Some(ctrl.stream.focused_idx),
                cfg,
                |idx| {
                    let body = if idx % 3 == 0 {
                        "Multi-line body summary with extra words that wrap cleanly across standard viewports. ".repeat(3)
                    } else {
                        format!("Feed item #{idx} concise summary.")
                    };
                    (
                        idx as u64 + 1,
                        UniversalCardSpec {
                            header_items: vec![HeaderItemSpec {
                                label: Cow::Owned(format!("🍀 Item #{idx}")),
                                font_size: 13.0,
                                horizontal_padding: 0.0,
                            }],
                            right_header_items: vec![HeaderItemSpec {
                                label: Cow::Borrowed("Open →"),
                                font_size: 12.0,
                                horizontal_padding: 16.0,
                            }],
                            body_text: Some(Cow::Owned(body)),
                            ..UniversalCardSpec::default()
                        },
                    )
                },
                |idx, width_len, _outer_w| {
                    let body = if idx % 3 == 0 {
                        "Multi-line body summary with extra words that wrap cleanly across standard viewports. ".repeat(3)
                    } else {
                        format!("Feed item #{idx} concise summary.")
                    };
                    let el = UniversalCard::new(idx, &DARK_PALETTE)
                        .id(format!("stream_card_{idx}"))
                        .width(width_len)
                        .focused(idx == ctrl.stream.focused_idx)
                        .push_header_item(
                            iced::widget::text(format!("🍀 Item #{idx}"))
                                .size(13)
                                .color(DARK_PALETTE.accent)
                                .boxed(),
                        )
                        .push_right_header_item(universal_card_action_button(
                            "Open →",
                            None,
                            &DARK_PALETTE,
                        ))
                        .body(
                            iced::widget::text(body)
                                .size(13)
                                .color(DARK_PALETTE.text_primary)
                                .boxed(),
                        )
                        .into_element();
                    (idx as u64 + 1, el)
                },
                |m| m,
            )
        };

        let mut stream_tree = Tree::empty();
        {
            let mut root = build_stream(&ctrl);
            stream_tree.diff(&mut root);
            root.layout(
                &mut stream_tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, win_size),
            );

            let check_mounted = |root: &mut Element<'_, VirtualStreamMessage<()>>,
                                 tree: &mut Tree,
                                 card_id: &'static str|
             -> Option<WidgetPlacement> {
                let mut op = find_bounds(card_id);
                let vp = Rectangle::with_size(win_size);
                root.operate(
                    tree,
                    Layout::new(tree.size),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                match op.finish() {
                    iced::advanced::widget::operation::Outcome::Some(p) => p,
                    _ => None,
                }
            };

            assert!(check_mounted(&mut root, &mut stream_tree, "stream_card_0").is_some());
            assert!(
                check_mounted(&mut root, &mut stream_tree, "stream_card_150").is_none(),
                "Distant unviewed middle card #150 must be virtualized into middle_spacer"
            );
            assert!(
                check_mounted(&mut root, &mut stream_tree, "stream_card_290").is_some(),
                "Focused offscreen card #290 must be mounted in second slice so find_bounds succeeds"
            );
        }

        // 4. Custom Element stream + offscreen CursorMoved / RedrawRequested culling & tree reuse
        struct EventProbeWidget {
            probe_hits: Arc<AtomicUsize>,
            diff_inits: Arc<AtomicUsize>,
        }
        impl iced::advanced::widget::Meta for EventProbeWidget {}
        impl iced::advanced::Widget<VirtualStreamMessage<()>, iced::Theme, iced::Renderer>
            for EventProbeWidget
        {
            fn tag(&self) -> iced::advanced::widget::tree::Tag {
                iced::advanced::widget::tree::Tag::of::<u64>()
            }
            fn state(&self) -> iced::advanced::widget::tree::State {
                self.diff_inits.fetch_add(1, Ordering::Relaxed);
                iced::advanced::widget::tree::State::new(1u64)
            }
            fn size(&self) -> Size<Length> {
                Size::new(Length::Fill, Length::Fixed(90.0))
            }
            fn layout(
                &mut self,
                tree: &mut Tree,
                _renderer: &iced::Renderer,
                limits: &layout::Limits,
            ) {
                tree.size = limits.resolve(Length::Fill, Length::Fixed(90.0), Size::ZERO);
            }
            fn update(
                &mut self,
                _tree: &mut Tree,
                event: &iced::Event,
                _layout: Layout,
                _cursor: iced::mouse::Cursor,
                _renderer: &iced::Renderer,
                _shell: &mut Shell<'_, VirtualStreamMessage<()>>,
                _viewport: &Rectangle,
            ) {
                if matches!(
                    event,
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
                        | iced::Event::Window(iced::window::Event::RedrawRequested(_))
                ) {
                    self.probe_hits.fetch_add(1, Ordering::Relaxed);
                }
            }
            fn draw(
                &self,
                _tree: &Tree,
                _renderer: &mut iced::Renderer,
                _theme: &iced::Theme,
                _style: &iced::advanced::renderer::Style,
                _layout: Layout,
                _cursor: iced::mouse::Cursor,
                _viewport: &Rectangle,
            ) {
            }
        }

        let probe_hits = Arc::new(AtomicUsize::new(0));
        let diff_inits = Arc::new(AtomicUsize::new(0));
        let mut custom_ctrl = VirtualStreamController::<()>::new();
        let mut custom_tree = Tree::empty();
        {
            let hits = Arc::clone(&probe_hits);
            let inits = Arc::clone(&diff_inits);
            let mut custom_el = custom_ctrl.view_custom(
                200,
                Some(0),
                VirtualStreamConfig::new("custom_scroller"),
                |idx, _| (idx as u64 + 100, 90.0),
                move |idx| {
                    let w = EventProbeWidget {
                        probe_hits: Arc::clone(&hits),
                        diff_inits: Arc::clone(&inits),
                    };
                    (idx as u64 + 100, w.boxed())
                },
                |m| m,
            );
            custom_tree.diff(&mut custom_el);
            let initial_inits = diff_inits.load(Ordering::Relaxed);
            assert!(initial_inits <= 64, "Only mounted slice trees should initialize: {initial_inits}");

            // Second diff with same keys reuses cached child trees (0 new state allocations!)
            custom_tree.diff(&mut custom_el);
            assert_eq!(diff_inits.load(Ordering::Relaxed), initial_inits);

            // Layout inside 960x500 viewport: ~5 cards intersect [0..500], overscan cards (>500px) are culled!
            let small_win = Size::new(960.0, 500.0);
            custom_el.layout(
                &mut custom_tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, small_win),
            );
            let tree_size = custom_tree.size;
            let headless_win = iced::window::Headless;
            let mut out_bus = Bus::new();
            let mut shell = Shell::new(&headless_win, Waker::noop(), &mut out_bus);
            let vp = Rectangle::with_size(small_win);
            custom_el.update(
                &mut custom_tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: Point::new(100.0, 100.0),
                }),
                Layout::new(tree_size),
                iced::mouse::Cursor::Available(Point::new(100.0, 100.0)),
                &renderer,
                &mut shell,
                &vp,
            );
            let cursor_hits = probe_hits.swap(0, Ordering::Relaxed);
            assert!(
                cursor_hits > 0 && cursor_hits < initial_inits,
                "Offscreen mounted items must be culled on CursorMoved: hits={cursor_hits} vs mounted={initial_inits}"
            );

            custom_el.update(
                &mut custom_tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(tree_size),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut shell,
                &vp,
            );
            let redraw_hits = probe_hits.load(Ordering::Relaxed);
            assert!(
                redraw_hits > 0 && redraw_hits < initial_inits,
                "Offscreen mounted items must be culled on RedrawRequested: hits={redraw_hits} vs mounted={initial_inits}"
            );
        }

        // 5. Verify two-phase scroll stabilization via BoundsResolved -> Scrolled -> Phase-2 task
        let _jump_task = custom_ctrl.jump_to_index(
            180,
            200,
            true,
            "custom_scroller",
            |idx, _| iced::widget::Id::from(format!("custom_card_{idx}")),
            |m| m,
        );
        assert_eq!(custom_ctrl.focused_idx(), 180);
        assert!(custom_ctrl.stream.pending_scroll_realign.is_some());
        assert!(custom_ctrl.stream.suppress_next_scroll_focus_clamp);

        let est_heights = vec![90.0; 200];
        let (_, _scroll_task) = custom_ctrl.update(
            VirtualStreamMessage::BoundsResolved {
                placement: Some(WidgetPlacement {
                    card_screen_bounds: Rectangle::new(Point::new(16.0, 9500.0), Size::new(900.0, 90.0)),
                    viewport_screen_bounds: Rectangle::new(Point::new(0.0, 48.0), Size::new(960.0, 500.0)),
                }),
                mode: ScrollAlignmentMode::AlignEdge { align_top: true },
                clear_realign: false,
            },
            "custom_scroller",
            &est_heights,
            12.0,
            16.0,
            |idx, _| iced::widget::Id::from(format!("custom_card_{idx}")),
            |m| m,
        );
        // Phase 1 moved scroll_y toward target while keeping pending_scroll_realign armed for Phase 2!
        assert!(custom_ctrl.stream.scroll_y > 9000.0);
        assert!(custom_ctrl.stream.pending_scroll_realign.is_some());
    }
}
