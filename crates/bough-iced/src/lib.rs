pub mod collapsible;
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
pub mod selectable_text;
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
pub use collapsible::{
    CollapsibleContainer, DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL, DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
    collapsible_toggle_button, compute_collapsible_metrics,
};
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
    AspectFittedImage, BuiltCardMedia, CardMedia, CardMediaKind, ExternalMediaPlayer, GifAnimation,
    GifFrame, MAX_SYNC_RGBA_PIXELS, MIN_SIDE_BY_SIDE_TEXT_WIDTH, MediaCache, SharedPrivateBytes,
    aspect_fitted_image, compute_aspect_fitted_size, compute_fitted_expanded_image_dims,
    compute_thumbnail_pixel_dims, fallback_transparent_handle, handle_pixel_dimensions,
    load_image_handle_from_bytes, load_image_handle_from_path, min_side_by_side_text_width,
    open_native_media_player, resolve_effective_intrinsic_size, rgba_image_handle_capped,
    should_push_down_expanded_media, stream_media_id, try_load_image_handle_from_path,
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
    scroll_by_offset_op, scroll_expanded_media_into_view, scroll_into_view,
    scroll_into_view_with_inset,
};
pub use search_bar::{
    BOTTOM_SEARCH_INPUT_ID, SearchBar, SearchBarMessage, SearchStatus, TabSearchState,
    bottom_search_input_id,
};
pub use selectable_text::{
    BodyClickedToken, BodyHighlight, BodyHighlighterSettings, BodyInteractionOutcome,
    BodyLineHighlighter, BodyTextParser, ContentGeneration, HydratedBodyEntry, HydratedBodyPool,
    ReadOnlyEditorGuard, SelectableBodyEvent, UrlLineHighlighter, build_selectable_body,
    build_unhydrated_body_fallback, compute_body_highlighter_fingerprint, default_url_highlighter,
    format_body_highlight, read_only_body_key_binding, scan_url_spans, url_at_char_col,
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

    #[tokio::test]
    async fn test_custom_plugin_card_media_expand_push_down_and_scroll_stabilization() {
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::{Layout, Shell};
        use iced::widget::operation::scrollable::AbsoluteOffset;
        use iced::{Point, Rectangle};
        use std::borrow::Cow;

        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        // 1. Thumbnail pixel dims scale small thumbnails UP to max_box without artificial 1.0 clamping
        assert_eq!(
            compute_thumbnail_pixel_dims(Some(80), Some(60), Some(240), Some(180), 125.0),
            (125.0, 94.0)
        );
        assert_eq!(
            compute_thumbnail_pixel_dims(Some(250), Some(100), None, None, 125.0),
            (125.0, 50.0)
        );

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct MediaFeedRoute;

        #[derive(Debug, Clone)]
        enum MediaFeedMsg {
            Stream(TabId, VirtualStreamMessage<()>),
            SetWidthMode(CardWidthMode),
        }

        #[derive(Debug, Clone)]
        struct MediaFeedEntry {
            key: u64,
            title: String,
            body: String,
            thumb_key: MediaKey,
            full_key: MediaKey,
            tn_dims: (u32, u32),
            orig_dims: (u32, u32),
        }

        struct MediaFeedPlugin {
            entries: Vec<MediaFeedEntry>,
            width_mode: CardWidthMode,
            fallback: VirtualStreamController<()>,
        }

        impl ViewPlugin for MediaFeedPlugin {
            type Route = MediaFeedRoute;
            type Settings = ();
            type Message = MediaFeedMsg;
            type TabState = VirtualStreamController<()>;

            fn id(&self) -> &'static str {
                "mediafeed"
            }

            fn name(&self) -> &'static str {
                "Media Feed"
            }

            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("mediafeed://all".to_string()),
                    default_title: "Media Feed".to_string(),
                    icon: "🖼".to_string(),
                    display_type: "Feed".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
                (input == "mediafeed://all").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Media Feed".to_string(),
                            route: MediaFeedRoute,
                            focus: true,
                        },
                        Task::none(),
                    )
                })
            }

            fn on_event(
                &mut self,
                _ctx: PluginUpdateContext,
                mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                if let PluginEvent::SessionTreeLoaded(tabs) = event {
                    for (tid, _, _, is_priv) in tabs {
                        let _ = state.tab_or_default(tid, is_priv);
                    }
                }
                PluginOutcome::none()
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match msg {
                    MediaFeedMsg::SetWidthMode(mode) => {
                        self.width_mode = mode;
                        PluginOutcome::none()
                    }
                    MediaFeedMsg::Stream(tid, smsg) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        let est = vec![180.0; self.entries.len()];
                        let (_, task) = ctrl.update(
                            smsg,
                            "mediafeed_scroller",
                            &est,
                            12.0,
                            16.0,
                            |idx, _| iced::widget::Id::from(format!("mf_card_{idx}")),
                            move |m| MediaFeedMsg::Stream(tid, m),
                        );
                        PluginOutcome::from_task(task)
                    }
                }
            }

            fn view<'a>(
                &'a self,
                tab_id: TabId,
                _route: &Self::Route,
                snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, Self::Message> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let vp_h = ctrl.stream.viewport_height.max(240.0);
                let max_exp_h = (vp_h * 0.82).max(200.0);

                let mut cfg = VirtualStreamConfig::new("mediafeed_scroller");
                cfg.width_mode = self.width_mode;
                cfg.max_card_width = 680.0;

                ctrl.view_cards(
                    self.entries.len(),
                    Some(ctrl.focused_idx()),
                    cfg,
                    |idx| {
                        let e = &self.entries[idx];
                        let is_exp = ctrl.stream.is_root_media_expanded(e.key);
                        let media_spec = CardMedia::<Self::Message>::for_item(e.key)
                            .thumbnail(e.thumb_key.clone())
                            .full_media(e.full_key.clone())
                            .thumbnail_dims(Some(e.tn_dims))
                            .natural_dims(Some(e.orig_dims))
                            .expanded(is_exp)
                            .layout_bounds(652.0, max_exp_h)
                            .resolve_spec(snap.media);
                        (
                            e.key,
                            UniversalCardSpec {
                                header_items: vec![HeaderItemSpec {
                                    label: Cow::Borrowed(&e.title),
                                    font_size: 13.0,
                                    horizontal_padding: 0.0,
                                }],
                                media: media_spec,
                                body_text: Some(Cow::Borrowed(&e.body)),
                                ..UniversalCardSpec::default()
                            },
                        )
                    },
                    |idx, width_len, outer_w| {
                        let e = &self.entries[idx];
                        let is_exp = ctrl.stream.is_root_media_expanded(e.key);
                        let inner_w = (outer_w - 28.0).max(160.0);
                        let built_media = CardMedia::for_item(e.key)
                            .thumbnail(e.thumb_key.clone())
                            .full_media(e.full_key.clone())
                            .thumbnail_dims(Some(e.tn_dims))
                            .natural_dims(Some(e.orig_dims))
                            .expanded(is_exp)
                            .layout_bounds(inner_w, max_exp_h)
                            .on_toggle(MediaFeedMsg::Stream(
                                tab_id,
                                VirtualStreamMessage::ToggleMedia {
                                    index: idx,
                                    item_key: e.key,
                                    sub_key: None,
                                },
                            ))
                            .build(snap.media, &p);

                        let card = UniversalCard::new(idx, &p)
                            .id(format!("mf_card_{idx}"))
                            .width(width_len)
                            .focused(idx == ctrl.focused_idx())
                            .push_header_item(
                                iced::widget::text(e.title.clone())
                                    .size(13)
                                    .color(p.accent)
                                    .boxed(),
                            )
                            .card_media(built_media)
                            .body(
                                iced::widget::text(e.body.clone())
                                    .size(13)
                                    .color(p.text_primary)
                                    .boxed(),
                            )
                            .into_element();
                        (e.key, card)
                    },
                    move |m| MediaFeedMsg::Stream(tab_id, m),
                )
            }
        }

        let encode_png = |w: u32, h: u32, rgba_px: [u8; 4]| -> Vec<u8> {
            let mut img = image::RgbaImage::new(w, h);
            for p in img.pixels_mut() {
                *p = image::Rgba(rgba_px);
            }
            let mut buf = Vec::new();
            let _ = image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png);
            buf
        };

        let tmp = std::env::temp_dir().join(format!(
            "bough-iced-card-media-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(3)
        ));
        let mut entries = Vec::new();
        for i in 0..12usize {
            let key = (i as u64) + 1000;
            let (tn_dims, orig_dims) = if i == 0 {
                ((80, 125), (200, 420)) // Narrow portrait -> stays side-by-side
            } else if i == 1 {
                ((125, 63), (1200, 650)) // Wide landscape -> pushes body text underneath!
            } else {
                ((125, 90), (640, 480))
            };
            let body = if i <= 1 {
                "Detailed gallery caption describing composition and lighting across lines.".repeat(2)
            } else {
                format!("Short item #{i}")
            };
            entries.push(MediaFeedEntry {
                key,
                title: format!("Photo #{i}"),
                body,
                thumb_key: MediaKey::ephemeral(format!("mf_thumb_{i}")),
                full_key: MediaKey::ephemeral(format!("mf_full_{i}")),
                tn_dims,
                orig_dims,
            });
        }

        let profile = ShellProfile::sandboxed("bough-media-test", "Media Test", true, &tmp);
        let router = ViewRouter::new()
            .with_plugin(MediaFeedPlugin {
                entries: entries.clone(),
                width_mode: CardWidthMode::Expand,
                fallback: VirtualStreamController::new(),
            })
            .with_initial_typed_tab::<MediaFeedPlugin>("mediafeed", None, &MediaFeedRoute);
        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));

        for (i, e) in entries.iter().enumerate() {
            shell
                .media_cache()
                .store_private_bytes(&e.thumb_key, encode_png(e.tn_dims.0, e.tn_dims.1, [80, 120, 200, 255]));
            let full_w = e.orig_dims.0.min(600);
            let full_h = e.orig_dims.1.min(400);
            let color = if i == 1 { [220, 90, 60, 255] } else { [60, 190, 110, 255] };
            shell
                .media_cache()
                .store_private_bytes(&e.full_key, encode_png(full_w, full_h, color));
        }

        let win_size = Size::new(960.0, 640.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();

        let pump_frame = |shell: &mut BrowserShell, tree: &mut Tree| {
            let msgs = {
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, &renderer, &limits);
                let sz = tree.size;
                let mut bus = Bus::new();
                let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                root.update(
                    tree,
                    &iced::Event::Window(iced::window::Event::RedrawRequested(
                        std::time::Instant::now(),
                    )),
                    Layout::new(sz),
                    iced::mouse::Cursor::Unavailable,
                    &renderer,
                    &mut ui_shell,
                    &vp,
                );
                drop(ui_shell);
                bus.into_iter().collect::<Vec<_>>()
            };
            for m in msgs {
                let _ = shell.update(m);
            }
        };

        let query_card_bounds = |shell: &mut BrowserShell, tree: &mut Tree, id: &'static str| -> WidgetPlacement {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = find_bounds(id);
            root.operate(
                tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
                other => panic!("expected placement for {id}, got {other:?}"),
            }
        };

        // 2. Verify CardWidthMode::Expand vs Fixed vs Tight through BrowserShell
        pump_frame(&mut shell, &mut ui_tree);
        let expand_b2 = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_2");
        assert!(expand_b2.card_screen_bounds.width > 900.0);

        let _ = shell.send_plugin_message::<MediaFeedPlugin>(
            "mediafeed",
            MediaFeedMsg::SetWidthMode(CardWidthMode::Fixed),
        );
        let fixed_b2 = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_2");
        assert!((fixed_b2.card_screen_bounds.width - 680.0).abs() <= 2.0);

        let _ = shell.send_plugin_message::<MediaFeedPlugin>(
            "mediafeed",
            MediaFeedMsg::SetWidthMode(CardWidthMode::Tight),
        );
        let tight_b2 = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_2");
        assert!(
            tight_b2.card_screen_bounds.width < 450.0,
            "Short Tight card with thumbnail must shrink below 450px, got {}",
            tight_b2.card_screen_bounds.width
        );

        let _ = shell.send_plugin_message::<MediaFeedPlugin>(
            "mediafeed",
            MediaFeedMsg::SetWidthMode(CardWidthMode::Expand),
        );
        pump_frame(&mut shell, &mut ui_tree);

        // 3. Narrow portrait image (card 0): side-by-side when expanded; Wide landscape image (card 1): pushed down!
        let active_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap_or(0);
        let card0_collapsed = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_0");
        let card1_collapsed = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_1");

        // Expand card 0 (narrow 200x420): stays side-by-side (height ~ header + 420 + padding < 490px)
        let _ = shell.send_plugin_message::<MediaFeedPlugin>(
            "mediafeed",
            MediaFeedMsg::Stream(
                active_tid,
                VirtualStreamMessage::ToggleMedia {
                    index: 0,
                    item_key: entries[0].key,
                    sub_key: None,
                },
            ),
        );
        let card0_expanded = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_0");
        assert!(card0_expanded.card_screen_bounds.height > card0_collapsed.card_screen_bounds.height + 200.0);
        assert!(card0_expanded.card_screen_bounds.height < 495.0);

        // Collapse card 0 back so card 1 sits near bottom of viewport (~y=190) before expanding card 1
        let _ = shell.send_plugin_message::<MediaFeedPlugin>(
            "mediafeed",
            MediaFeedMsg::Stream(
                active_tid,
                VirtualStreamMessage::ToggleMedia {
                    index: 0,
                    item_key: entries[0].key,
                    sub_key: None,
                },
            ),
        );
        pump_frame(&mut shell, &mut ui_tree);

        // Click card 1's media widget via real mouse left-press!
        let media1_id = stream_media_id(entries[1].key);
        let media1_before = {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = find_expanded_media_bounds(media1_id.clone(), Some(iced::widget::Id::from("mf_card_1")));
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
                other => panic!("expected media_1 bounds, got {other:?}"),
            }
        };
        let click_pt = Point::new(
            media1_before.media_screen_bounds.x + 20.0,
            media1_before.media_screen_bounds.y + 20.0,
        );
        {
            let msgs = {
                let mut root = shell.view();
                ui_tree.diff(&mut root);
                root.layout(&mut ui_tree, &renderer, &limits);
                let sz = ui_tree.size;
                let mut bus = Bus::new();
                let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                root.update(
                    &mut ui_tree,
                    &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                    Layout::new(sz),
                    iced::mouse::Cursor::Available(click_pt),
                    &renderer,
                    &mut ui_shell,
                    &vp,
                );
                root.update(
                    &mut ui_tree,
                    &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
                    Layout::new(sz),
                    iced::mouse::Cursor::Available(click_pt),
                    &renderer,
                    &mut ui_shell,
                    &vp,
                );
                drop(ui_shell);
                bus.into_iter().collect::<Vec<_>>()
            };
            for m in msgs {
                let _ = shell.update(m);
            }
        }

        // Card 1 (1200x650 fitted into ~900x524 -> 900x488) pushes body text underneath!
        let card1_expanded = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_1");
        assert!(
            card1_expanded.card_screen_bounds.height > card1_collapsed.card_screen_bounds.height + 380.0,
            "Wide expanded media must push body underneath and grow card height: collapsed={} expanded={}",
            card1_collapsed.card_screen_bounds.height,
            card1_expanded.card_screen_bounds.height
        );

        // 4. Post-expand stabilization: RedrawRequested fires PostLayoutCheck, and ExpandedMediaBoundsResolved scrolls down!
        pump_frame(&mut shell, &mut ui_tree);
        let media1_after_expand = {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = find_expanded_media_bounds(media1_id.clone(), Some(iced::widget::Id::from("mf_card_1")));
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
                other => panic!("expected expanded media_1 bounds, got {other:?}"),
            }
        };
        // Scroll scroller down by 350px first so card 1's top is scrolled ABOVE viewport (y < 0), then collapse card 1!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op("mediafeed_scroller", AbsoluteOffset { x: 0.0, y: 350.0 });
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
        }
        pump_frame(&mut shell, &mut ui_tree);
        let card1_scrolled_past = query_card_bounds(&mut shell, &mut ui_tree, "mf_card_1");
        assert!(
            card1_scrolled_past.card_screen_bounds.y < 0.0,
            "Card 1 top should be scrolled above viewport before collapse, got y={}",
            card1_scrolled_past.card_screen_bounds.y
        );
        let _ = media1_after_expand;

        // Collapse card 1 and resolve post-collapse media stabilization -> must scroll UP (negative delta) back to +12px!
        let _ = shell.send_plugin_message::<MediaFeedPlugin>(
            "mediafeed",
            MediaFeedMsg::Stream(
                active_tid,
                VirtualStreamMessage::ToggleMedia {
                    index: 1,
                    item_key: entries[1].key,
                    sub_key: None,
                },
            ),
        );
        pump_frame(&mut shell, &mut ui_tree);
        let collapsed_placement = {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = find_expanded_media_bounds(media1_id, Some(iced::widget::Id::from("mf_card_1")));
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(p) => p,
                _ => None,
            }
        };
        let scroll_y_before_fix = shell
            .plugin_tabs::<MediaFeedPlugin>("mediafeed")
            .and_then(|s| s.get(active_tid))
            .map(|c| c.stream.scroll_y)
            .unwrap_or(0.0);
        let _ = shell.send_plugin_message::<MediaFeedPlugin>(
            "mediafeed",
            MediaFeedMsg::Stream(
                active_tid,
                VirtualStreamMessage::ExpandedMediaBoundsResolved {
                    placement: collapsed_placement,
                    is_expanded: false,
                    is_selected: false,
                },
            ),
        );
        let scroll_y_after_fix = shell
            .plugin_tabs::<MediaFeedPlugin>("mediafeed")
            .and_then(|s| s.get(active_tid))
            .map(|c| c.stream.scroll_y)
            .unwrap_or(0.0);
        assert!(
            scroll_y_after_fix < scroll_y_before_fix - 100.0,
            "Post-collapse media stabilization must pull scroll_y up so collapsed card returns to view: before={scroll_y_before_fix} after={scroll_y_after_fix}"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn test_custom_plugin_collapsible_container_clipping_dead_space_and_scroll_stabilization() {
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::{Layout, Shell};
        use iced::widget::operation::scrollable::AbsoluteOffset;
        use iced::{Point, Rectangle};
        use std::borrow::Cow;

        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct LongFeedRoute;

        #[derive(Debug, Clone)]
        enum LongFeedMsg {
            Stream(TabId, VirtualStreamMessage<()>),
            HiddenBottomClicked,
        }

        struct LongFeedPlugin {
            bodies: Vec<(u64, String)>,
            hidden_clicks: usize,
            fallback: VirtualStreamController<()>,
        }

        const COLLAPSED_CAP: f32 = 110.0;

        impl ViewPlugin for LongFeedPlugin {
            type Route = LongFeedRoute;
            type Settings = ();
            type Message = LongFeedMsg;
            type TabState = VirtualStreamController<()>;

            fn id(&self) -> &'static str {
                "longfeed"
            }

            fn name(&self) -> &'static str {
                "Long Feed"
            }

            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("longfeed://all".to_string()),
                    default_title: "Long Feed".to_string(),
                    icon: "📜".to_string(),
                    display_type: "Feed".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
                (input == "longfeed://all").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Long Feed".to_string(),
                            route: LongFeedRoute,
                            focus: true,
                        },
                        Task::none(),
                    )
                })
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match msg {
                    LongFeedMsg::HiddenBottomClicked => {
                        self.hidden_clicks += 1;
                        PluginOutcome::none()
                    }
                    LongFeedMsg::Stream(tid, smsg) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        let est = vec![160.0; self.bodies.len()];
                        let (_, task) = ctrl.update(
                            smsg,
                            "longfeed_scroller",
                            &est,
                            12.0,
                            16.0,
                            |idx, _| iced::widget::Id::from(format!("lf_card_{idx}")),
                            move |m| LongFeedMsg::Stream(tid, m),
                        );
                        PluginOutcome::from_task(task)
                    }
                }
            }

            fn view<'a>(
                &'a self,
                tab_id: TabId,
                _route: &Self::Route,
                snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, Self::Message> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let mut cfg = VirtualStreamConfig::new("longfeed_scroller");
                cfg.width_mode = CardWidthMode::Expand;

                ctrl.view_cards(
                    self.bodies.len(),
                    Some(ctrl.focused_idx()),
                    cfg,
                    |idx| {
                        let (key, ref body) = self.bodies[idx];
                        let is_exp = ctrl.stream.is_root_body_expanded(key);
                        (
                            key,
                            UniversalCardSpec {
                                header_items: vec![HeaderItemSpec {
                                    label: Cow::Owned(format!("Article #{idx}")),
                                    font_size: 13.0,
                                    horizontal_padding: 0.0,
                                }],
                                body_text: Some(Cow::Borrowed(body)),
                                body_max_collapsed_height: Some(COLLAPSED_CAP),
                                is_body_expanded: is_exp,
                                ..UniversalCardSpec::default()
                            },
                        )
                    },
                    |idx, width_len, _outer_w| {
                        let (key, ref body) = self.bodies[idx];
                        let is_exp = ctrl.stream.is_root_body_expanded(key);
                        let body_el: Element<'_, Self::Message> = if idx == 0 {
                            iced::widget::column![
                                iced::widget::text(body.clone()).size(13).color(p.text_primary),
                                iced::widget::container(
                                    iced::widget::button(
                                        iced::widget::text("Hidden Bottom Action").size(12)
                                    )
                                    .padding([4, 8])
                                    .on_press(LongFeedMsg::HiddenBottomClicked)
                                )
                                .id("lf_hidden_btn_0")
                            ]
                            .spacing(6)
                            .boxed()
                        } else {
                            iced::widget::text(body.clone())
                                .size(13)
                                .color(p.text_primary)
                                .boxed()
                        };

                        let card = UniversalCard::new(idx, &p)
                            .id(format!("lf_card_{idx}"))
                            .width(width_len)
                            .focused(idx == ctrl.focused_idx())
                            .push_header_item(
                                iced::widget::text(format!("Article #{idx}"))
                                    .size(13)
                                    .color(p.accent)
                                    .boxed(),
                            )
                            .collapsible_body_with_id(
                                format!("lf_collapsible_{idx}"),
                                body_el,
                                COLLAPSED_CAP,
                                is_exp,
                                LongFeedMsg::Stream(
                                    tab_id,
                                    VirtualStreamMessage::ToggleBody {
                                        index: idx,
                                        item_key: key,
                                        sub_key: None,
                                    },
                                ),
                            )
                            .into_element();
                        (key, card)
                    },
                    move |m| LongFeedMsg::Stream(tab_id, m),
                )
            }
        }

        let tall_body = (1..=28)
            .map(|line_no| format!("Line {line_no:02}: Detailed technical design paragraph for collapsible body verification."))
            .collect::<Vec<_>>()
            .join("\n");
        let mut bodies = vec![
            (2000, tall_body.clone()),
            (2001, "Short two-line summary\nFits well under 110px cap.".to_string()),
        ];
        for i in 2..14u64 {
            bodies.push((2000 + i, format!("Filler entry #{i}\nExtra line for scrollable stream height.\nThird line.")));
        }

        let tmp = std::env::temp_dir().join(format!(
            "bough-iced-collapsible-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(4)
        ));
        let profile = ShellProfile::sandboxed("bough-collapse-test", "Collapse Test", true, &tmp);
        let router = ViewRouter::new()
            .with_plugin(LongFeedPlugin {
                bodies: bodies.clone(),
                hidden_clicks: 0,
                fallback: VirtualStreamController::new(),
            })
            .with_initial_typed_tab::<LongFeedPlugin>("longfeed", None, &LongFeedRoute);
        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));

        let win_size = Size::new(900.0, 620.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();

        let click_at = |shell: &mut BrowserShell, tree: &mut Tree, pt: Point| {
            let msgs = {
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, &renderer, &limits);
                let sz = tree.size;
                let mut bus = Bus::new();
                let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                for ev in [
                    iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
                ] {
                    root.update(
                        tree,
                        &ev,
                        Layout::new(sz),
                        iced::mouse::Cursor::Available(pt),
                        &renderer,
                        &mut ui_shell,
                        &vp,
                    );
                }
                drop(ui_shell);
                bus.into_iter().collect::<Vec<_>>()
            };
            for m in msgs {
                let _ = shell.update(m);
            }
        };

        let query_bounds = |shell: &mut BrowserShell, tree: &mut Tree, id: &'static str| -> WidgetPlacement {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = find_bounds(id);
            root.operate(
                tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
                other => panic!("expected placement for {id}, got {other:?}"),
            }
        };

        // 1. Short card 1 has zero toggle button overhead; Tall card 0 clips to COLLAPSED_CAP + toggle button
        let card0_collapsed = query_bounds(&mut shell, &mut ui_tree, "lf_card_0");
        let card1_short = query_bounds(&mut shell, &mut ui_tree, "lf_card_1");
        assert!(
            card1_short.card_screen_bounds.height < 95.0,
            "Short body <= max_height must not add toggle button height: got {}",
            card1_short.card_screen_bounds.height
        );
        assert!(
            card0_collapsed.card_screen_bounds.height > 155.0
                && card0_collapsed.card_screen_bounds.height < 210.0,
            "Collapsed tall card must clip cleanly near ~182px: got {}",
            card0_collapsed.card_screen_bounds.height
        );

        // Verify UniversalCardSpec matches CollapsibleContainer collapsed height closely
        let spec_collapsed = UniversalCardSpec {
            header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("Article #0"),
                font_size: 13.0,
                horizontal_padding: 0.0,
            }],
            body_text: Some(Cow::Borrowed(&tall_body)),
            body_max_collapsed_height: Some(COLLAPSED_CAP),
            is_body_expanded: false,
            ..UniversalCardSpec::default()
        };
        let (_, _, est_collapsed_h) = compute_universal_card_geometry(
            &spec_collapsed,
            CardWidthMode::Expand,
            0.0,
            900.0,
            620.0,
            32.0,
            true,
        );
        assert!(
            (card0_collapsed.card_screen_bounds.height - est_collapsed_h).abs() <= 6.0,
            "Collapsed card height {} vs spec {}",
            card0_collapsed.card_screen_bounds.height,
            est_collapsed_h
        );

        // 2. Zero clickable dead space: hidden bottom button lies outside clipped bounds and cannot be clicked!
        let hidden_btn_collapsed = query_bounds(&mut shell, &mut ui_tree, "lf_hidden_btn_0");
        click_at(
            &mut shell,
            &mut ui_tree,
            Point::new(
                hidden_btn_collapsed.card_screen_bounds.x + 20.0,
                hidden_btn_collapsed.card_screen_bounds.y + 10.0,
            ),
        );
        assert_eq!(
            shell.plugin::<LongFeedPlugin>("longfeed").map(|p| p.hidden_clicks),
            Some(0),
            "Clipped overflow area must never accept clicks when collapsed"
        );

        // 3. Click "Show Full" toggle button at bottom of lf_collapsible_0 -> expands card 0!
        let col0_bounds = query_bounds(&mut shell, &mut ui_tree, "lf_collapsible_0");
        click_at(
            &mut shell,
            &mut ui_tree,
            Point::new(
                col0_bounds.card_screen_bounds.x + 24.0,
                col0_bounds.card_screen_bounds.y + col0_bounds.card_screen_bounds.height - 8.0,
            ),
        );
        let card0_expanded = query_bounds(&mut shell, &mut ui_tree, "lf_card_0");
        assert!(
            card0_expanded.card_screen_bounds.height > 520.0,
            "Clicking Show Full must expand card 0 to full height: got {}",
            card0_expanded.card_screen_bounds.height
        );

        // Now that card 0 is expanded, the bottom button IS clickable!
        let hidden_btn_expanded = query_bounds(&mut shell, &mut ui_tree, "lf_hidden_btn_0");
        click_at(
            &mut shell,
            &mut ui_tree,
            Point::new(
                hidden_btn_expanded.card_screen_bounds.x + 20.0,
                hidden_btn_expanded.card_screen_bounds.y + 10.0,
            ),
        );
        assert_eq!(
            shell.plugin::<LongFeedPlugin>("longfeed").map(|p| p.hidden_clicks),
            Some(1)
        );

        // 4. Scroll down 360px so card 0's top is scrolled above viewport, then collapse card 0 -> stabilizes scroll!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op("longfeed_scroller", AbsoluteOffset { x: 0.0, y: 360.0 });
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut ui_tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(sz),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut ui_shell,
                &vp,
            );
            drop(ui_shell);
            drop(root);
            for m in bus {
                let _ = shell.update(m);
            }
        }
        let active_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap_or(0);
        let card0_scrolled = query_bounds(&mut shell, &mut ui_tree, "lf_card_0");
        assert!(card0_scrolled.card_screen_bounds.y < 0.0);

        let _ = shell.send_plugin_message::<LongFeedPlugin>(
            "longfeed",
            LongFeedMsg::Stream(
                active_tid,
                VirtualStreamMessage::ToggleBody {
                    index: 0,
                    item_key: 2000,
                    sub_key: None,
                },
            ),
        );
        let collapsed_after_scroll = query_bounds(&mut shell, &mut ui_tree, "lf_card_0");
        let scroll_before = shell
            .plugin_tabs::<LongFeedPlugin>("longfeed")
            .and_then(|s| s.get(active_tid))
            .map(|c| c.stream.scroll_y)
            .unwrap_or(0.0);
        let _ = shell.send_plugin_message::<LongFeedPlugin>(
            "longfeed",
            LongFeedMsg::Stream(
                active_tid,
                VirtualStreamMessage::BoundsResolved {
                    placement: Some(collapsed_after_scroll),
                    mode: ScrollAlignmentMode::CollapsedCard,
                    clear_realign: false,
                },
            ),
        );
        let scroll_after = shell
            .plugin_tabs::<LongFeedPlugin>("longfeed")
            .and_then(|s| s.get(active_tid))
            .map(|c| c.stream.scroll_y)
            .unwrap_or(0.0);
        assert!(
            scroll_after < scroll_before - 200.0,
            "Collapsing tall body whose top is above viewport must pull scroll_y up: before={scroll_before} after={scroll_after}"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn test_custom_plugin_window_hydrated_selectable_body_highlighting_links_and_scroll_passthrough() {
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::{Layout, Shell};
        use iced::widget::operation::scrollable::AbsoluteOffset;
        use iced::{Color, Point, Rectangle};
        use std::borrow::Cow;
        use std::ops::Range;
        use std::sync::Arc;

        let Some(mut renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        // Custom highlighter coloring #hashtags in AccentGreen and http(s):// URLs in Accent
        struct TagAndUrlHighlighter;
        impl BodyLineHighlighter for TagAndUrlHighlighter {
            fn highlight_line(&self, line: &str) -> Vec<(Range<usize>, BodyHighlight)> {
                let mut spans = Vec::new();
                for (range, _) in scan_url_spans(line) {
                    spans.push((range, BodyHighlight::Accent));
                }
                let mut offset = 0usize;
                while offset < line.len() {
                    let rem = &line[offset..];
                    let Some(rel) = rem.find('#') else {
                        break;
                    };
                    let start = offset + rel;
                    let after = &line[start + 1..];
                    let tag_len: usize = after
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .map(char::len_utf8)
                        .sum();
                    if tag_len > 0 {
                        let end = start + 1 + tag_len;
                        if !spans.iter().any(|(r, _)| r.start < end && start < r.end) {
                            spans.push((start..end, BodyHighlight::AccentGreen));
                        }
                        offset = end;
                    } else {
                        offset = start + 1;
                    }
                }
                spans.sort_by_key(|(r, _)| r.start);
                spans
            }

            fn token_at_col(&self, line: &str, char_col: usize) -> Option<BodyClickedToken> {
                if let Some(url) = url_at_char_col(line, char_col) {
                    return Some(BodyClickedToken::Url(url));
                }
                let (byte_idx, ch) = line.char_indices().nth(char_col)?;
                if ch.is_whitespace() {
                    return None;
                }
                let before = &line[..byte_idx];
                let start = before
                    .rfind(char::is_whitespace)
                    .and_then(|i| before[i..].chars().next().map(|c| i + c.len_utf8()))
                    .unwrap_or(0);
                let after = &line[byte_idx..];
                let end = after
                    .find(char::is_whitespace)
                    .map(|i| byte_idx + i)
                    .unwrap_or(line.len());
                let word = &line[start..end];
                if word.starts_with('#') && word.len() > 1 {
                    Some(BodyClickedToken::Custom {
                        kind: "tag".to_string(),
                        value: word.to_string(),
                    })
                } else {
                    None
                }
            }
        }

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct ResearchRoute;

        #[derive(Debug, Clone)]
        enum ResearchMsg {
            Stream(TabId, VirtualStreamMessage<()>),
            ReplaceFirstCardBody(TabId, String),
        }

        struct ResearchPlugin {
            items: Vec<(u64, String)>,
            highlighter: Arc<dyn BodyLineHighlighter>,
            clicked_urls: Vec<String>,
            clicked_tags: Vec<String>,
            fallback: VirtualStreamController<()>,
        }

        impl ViewPlugin for ResearchPlugin {
            type Route = ResearchRoute;
            type Settings = ();
            type Message = ResearchMsg;
            type TabState = VirtualStreamController<()>;

            fn id(&self) -> &'static str {
                "research"
            }

            fn name(&self) -> &'static str {
                "Research Stream"
            }

            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("research://stream".to_string()),
                    default_title: "Research Stream".to_string(),
                    icon: "🔬".to_string(),
                    display_type: "Stream".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
                (input == "research://stream").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Research Stream".to_string(),
                            route: ResearchRoute,
                            focus: true,
                        },
                        Task::none(),
                    )
                })
            }

            fn on_event(
                &mut self,
                _ctx: PluginUpdateContext,
                mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                if let PluginEvent::SessionTreeLoaded(tabs) = event {
                    let items_ref = &self.items;
                    for (tid, _, _, is_priv) in tabs {
                        let ctrl = state.tab_or_default(tid, is_priv);
                        ctrl.set_highlighter(Arc::clone(&self.highlighter));
                        ctrl.hydrate_bodies(items_ref.len(), |idx| {
                            items_ref
                                .get(idx)
                                .map(|(k, b)| (*k, Cow::Borrowed(b.as_str())))
                        });
                    }
                }
                PluginOutcome::none()
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match msg {
                    ResearchMsg::ReplaceFirstCardBody(tid, new_body) => {
                        if let Some(first) = self.items.first_mut() {
                            first.1 = new_body.clone();
                            let key = first.0;
                            if let Some(ctrl) = state.tab_mut(tid) {
                                ctrl.body_pool.replace_entry(key, None, &new_body);
                            }
                        }
                        PluginOutcome::none()
                    }
                    ResearchMsg::Stream(tid, smsg) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        ctrl.set_highlighter(Arc::clone(&self.highlighter));
                        let est = vec![96.0; self.items.len()];
                        let items_ref = &self.items;
                        let (outcome, task) = ctrl.update_with_bodies(
                            smsg,
                            "research_scroller",
                            &est,
                            12.0,
                            16.0,
                            |idx, _| iced::widget::Id::from(format!("rs_card_{idx}")),
                            |_idx, item_key, _sub| stream_media_id(item_key),
                            |idx| {
                                items_ref
                                    .get(idx)
                                    .map(|(k, b)| (*k, Cow::Borrowed(b.as_str())))
                            },
                            move |m| ResearchMsg::Stream(tid, m),
                        );
                        match outcome {
                            VirtualStreamOutcome::LinkClicked(url) => {
                                self.clicked_urls.push(url);
                            }
                            VirtualStreamOutcome::TokenClicked {
                                token: BodyClickedToken::Custom { value, .. },
                                ..
                            } => {
                                self.clicked_tags.push(value);
                            }
                            _ => {}
                        }
                        PluginOutcome::from_task(task)
                    }
                }
            }

            fn view<'a>(
                &'a self,
                tab_id: TabId,
                _route: &Self::Route,
                snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, Self::Message> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let mut cfg = VirtualStreamConfig::new("research_scroller");
                cfg.width_mode = CardWidthMode::Expand;

                ctrl.view_cards(
                    self.items.len(),
                    Some(ctrl.focused_idx()),
                    cfg,
                    |idx| {
                        let (key, ref body) = self.items[idx];
                        (
                            key,
                            UniversalCardSpec {
                                header_items: vec![HeaderItemSpec {
                                    label: Cow::Owned(format!("Entry #{idx}")),
                                    font_size: 13.0,
                                    horizontal_padding: 0.0,
                                }],
                                body_text: Some(Cow::Borrowed(body)),
                                ..UniversalCardSpec::default()
                            },
                        )
                    },
                    |idx, width_len, _outer_w| {
                        let (key, ref body) = self.items[idx];
                        let body_el = iced::widget::container(ctrl.selectable_body(
                            idx,
                            key,
                            None,
                            body,
                            &p,
                            1.0,
                            13.0,
                            move |m| ResearchMsg::Stream(tab_id, m),
                        ))
                        .id(format!("rs_body_{idx}"))
                        .boxed();

                        let card = UniversalCard::new(idx, &p)
                            .id(format!("rs_card_{idx}"))
                            .width(width_len)
                            .focused(idx == ctrl.focused_idx())
                            .push_header_item(
                                iced::widget::text(format!("Entry #{idx}"))
                                    .size(13)
                                    .color(p.text_muted)
                                    .boxed(),
                            )
                            .body(body_el)
                            .into_element();
                        (key, card)
                    },
                    move |m| ResearchMsg::Stream(tab_id, m),
                )
            }
        }

        let mut items = Vec::with_capacity(160);
        items.push((
            5000,
            "#rust Visit https://example.org/docs for full specification details.".to_string(),
        ));
        for i in 1..160u64 {
            items.push((
                5000 + i,
                format!("Research note #{i} with reference https://example.org/item/{i}"),
            ));
        }

        let tmp = std::env::temp_dir().join(format!(
            "bough-iced-selectable-body-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(5)
        ));
        let profile = ShellProfile::sandboxed("bough-body-test", "Body Test", true, &tmp);
        let router = ViewRouter::new()
            .with_plugin(ResearchPlugin {
                items: items.clone(),
                highlighter: Arc::new(TagAndUrlHighlighter),
                clicked_urls: Vec::new(),
                clicked_tags: Vec::new(),
                fallback: VirtualStreamController::new(),
            })
            .with_initial_typed_tab::<ResearchPlugin>("research", None, &ResearchRoute);
        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));
        let active_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap_or(0);

        // 1. Window hydration strictly bounds hydrated Content buffers (< 80 out of 160 items!)
        {
            let ctrl = shell
                .plugin_tabs::<ResearchPlugin>("research")
                .and_then(|s| s.get(active_tid))
                .expect("hydrated tab state");
            assert!(
                ctrl.body_pool.len() < 80,
                "Virtualized 160-item stream must only hydrate mounted window buffers, got {}",
                ctrl.body_pool.len()
            );
            assert!(ctrl.body_pool.contains(5000, None));
            assert!(
                !ctrl.body_pool.contains(5130, None),
                "Distant offscreen item #130 must not be hydrated initially"
            );
        }

        let win_size = Size::new(900.0, 600.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();

        // 2. Render & screenshot card 0: verify both AccentGreen (#rust) and Accent (https://...) pixels are drawn!
        let count_color_pixels_in_rect =
            |rgba: &[u8], img_w: u32, rect: Rectangle, target: Color, tol: i16| -> usize {
                let [tr, tg, tb, _] = target.into_rgba8();
                let x0 = (rect.x.max(0.0) as u32).min(img_w);
                let x1 = ((rect.x + rect.width).ceil().max(0.0) as u32).min(img_w);
                let img_h = (rgba.len() / 4) as u32 / img_w.max(1);
                let y0 = (rect.y.max(0.0) as u32).min(img_h);
                let y1 = ((rect.y + rect.height).ceil().max(0.0) as u32).min(img_h);
                let mut count = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let idx = ((y * img_w + x) * 4) as usize;
                        let px = &rgba[idx..idx + 4];
                        if (px[0] as i16 - tr as i16).abs() <= tol
                            && (px[1] as i16 - tg as i16).abs() <= tol
                            && (px[2] as i16 - tb as i16).abs() <= tol
                        {
                            count += 1;
                        }
                    }
                }
                count
            };

        let body0_bounds = {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            root.draw(
                &ui_tree,
                &mut renderer,
                &iced::Theme::Dark,
                &iced::advanced::renderer::Style {
                    text_color: DARK_PALETTE.text_primary,
                },
                Layout::new(sz),
                iced::mouse::Cursor::Unavailable,
                &vp,
            );
            let mut op = find_bounds("rs_body_0");
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p.card_screen_bounds,
                other => panic!("expected rs_body_0 bounds, got {other:?}"),
            }
        };
        let shot1 = renderer.screenshot(
            Size::new(win_size.width as u32, 140),
            1.0,
            DARK_PALETTE.bg_base,
        );
        let green_px_before = count_color_pixels_in_rect(
            &shot1,
            win_size.width as u32,
            body0_bounds,
            DARK_PALETTE.accent_green,
            35,
        );
        let accent_px_before = count_color_pixels_in_rect(
            &shot1,
            win_size.width as u32,
            body0_bounds,
            DARK_PALETTE.accent,
            35,
        );
        assert!(
            green_px_before >= 8,
            "Custom #rust highlighter must draw AccentGreen glyphs, got {green_px_before} px"
        );
        assert!(
            accent_px_before >= 15,
            "Default/custom URL highlighter must draw Accent glyphs, got {accent_px_before} px"
        );

        // 3. Single-click #rust (near start of line) -> emits Custom token click; single-click URL -> emits LinkClicked!
        let click_point = |shell: &mut BrowserShell, tree: &mut Tree, pt: Point| {
            let msgs = {
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, &renderer, &limits);
                let sz = tree.size;
                let mut bus = Bus::new();
                let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                for ev in [
                    iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
                ] {
                    root.update(
                        tree,
                        &ev,
                        Layout::new(sz),
                        iced::mouse::Cursor::Available(pt),
                        &renderer,
                        &mut ui_shell,
                        &vp,
                    );
                }
                drop(ui_shell);
                bus.into_iter().collect::<Vec<_>>()
            };
            for m in msgs {
                let _ = shell.update(m);
            }
        };

        // Click on "#rust" (~12px from left edge of rs_body_0)
        click_point(
            &mut shell,
            &mut ui_tree,
            Point::new(body0_bounds.x + 12.0, body0_bounds.y + 8.0),
        );
        assert_eq!(
            shell.plugin::<ResearchPlugin>("research").map(|p| p.clicked_tags.clone()),
            Some(vec!["#rust".to_string()])
        );

        // Click on "https://example.org/docs" (~130px from left edge of rs_body_0)
        click_point(
            &mut shell,
            &mut ui_tree,
            Point::new(body0_bounds.x + 130.0, body0_bounds.y + 8.0),
        );
        assert_eq!(
            shell.plugin::<ResearchPlugin>("research").map(|p| p.clicked_urls.clone()),
            Some(vec!["https://example.org/docs".to_string()])
        );

        // Verify clicking SelectableBody NEVER registers it as a focused input target!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut count_op = iced::advanced::widget::operation::focusable::count();
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut count_op),
            );
            let count = match count_op.finish() {
                iced::advanced::widget::operation::Outcome::Some(c) => c,
                other => panic!("expected focusable::Count, got {other:?}"),
            };
            assert_eq!(
                count.focused, None,
                "Read-only SelectableBody must never register as a focused input target"
            );
        }

        // 4. Drag-select across URL (starting inside URL and dragging right!) -> selects text, does NOT fire LinkClicked, and Ctrl+C copies!
        let url_clicks_before_drag = shell
            .plugin::<ResearchPlugin>("research")
            .map(|p| p.clicked_urls.len())
            .unwrap_or(0);
        let start_pt = Point::new(body0_bounds.x + 95.0, body0_bounds.y + 8.0);
        let end_pt = Point::new(body0_bounds.x + 220.0, body0_bounds.y + 8.0);
        for (ev, cur_pt) in [
            (
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                start_pt,
            ),
            (
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: end_pt }),
                end_pt,
            ),
            (
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
                end_pt,
            ),
        ] {
            let msgs = {
                let mut root = shell.view();
                ui_tree.diff(&mut root);
                root.layout(&mut ui_tree, &renderer, &limits);
                let sz = ui_tree.size;
                let mut bus = Bus::new();
                let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                root.update(
                    &mut ui_tree,
                    &ev,
                    Layout::new(sz),
                    iced::mouse::Cursor::Available(cur_pt),
                    &renderer,
                    &mut ui_shell,
                    &vp,
                );
                drop(ui_shell);
                bus.into_iter().collect::<Vec<_>>()
            };
            for m in msgs {
                let _ = shell.update(m);
            }
        }
        assert_eq!(
            shell.plugin::<ResearchPlugin>("research").map(|p| p.clicked_urls.len()),
            Some(url_clicks_before_drag),
            "Drag-selecting across a URL must not trigger LinkClicked"
        );
        let selected_str = shell
            .plugin_tabs::<ResearchPlugin>("research")
            .and_then(|s| s.get(active_tid))
            .and_then(|c| c.body_pool.get(5000, None))
            .and_then(|e| e.content.selection())
            .unwrap_or_default();
        assert!(
            !selected_str.is_empty(),
            "Drag-selecting across SelectableBody must populate selection, got empty"
        );

        // Press Ctrl+C -> writes selected_str into clipboard!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            let copy_ev = iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character("c".into()),
                modified_key: iced::keyboard::Key::Character("c".into()),
                physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyC),
                location: iced::keyboard::Location::Standard,
                modifiers: iced::keyboard::Modifiers::CTRL,
                text: None,
                repeat: false,
            });
            root.update(
                &mut ui_tree,
                &copy_ev,
                Layout::new(sz),
                iced::mouse::Cursor::Available(end_pt),
                &renderer,
                &mut ui_shell,
                &vp,
            );
            assert_eq!(
                ui_shell.clipboard_mut().write,
                Some(iced::clipboard::Content::Text(selected_str))
            );
        }

        // 5. ContentGeneration slot reuse: replace card 0 text with plain non-highlighted text -> zero stale green pixels!
        let _ = shell.send_plugin_message::<ResearchPlugin>(
            "research",
            ResearchMsg::ReplaceFirstCardBody(
                active_tid,
                "Plain monochrome replacement paragraph with zero tags or links.".to_string(),
            ),
        );
        {
            iced::advanced::Renderer::reset(&mut renderer, vp);
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            root.draw(
                &ui_tree,
                &mut renderer,
                &iced::Theme::Dark,
                &iced::advanced::renderer::Style {
                    text_color: DARK_PALETTE.text_primary,
                },
                Layout::new(sz),
                iced::mouse::Cursor::Unavailable,
                &vp,
            );
        }
        let shot2 = renderer.screenshot(
            Size::new(win_size.width as u32, 140),
            1.0,
            DARK_PALETTE.bg_base,
        );
        let green_px_after = count_color_pixels_in_rect(
            &shot2,
            win_size.width as u32,
            body0_bounds,
            DARK_PALETTE.accent_green,
            35,
        );
        assert_eq!(
            green_px_after, 0,
            "Fresh ContentGeneration on buffer replacement must reset line parser and clear stale AccentGreen pixels"
        );

        // 6. Action::Scroll pass-through + window pruning when scrolling to bottom of 160-item stream!
        let _ = shell.send_plugin_message::<ResearchPlugin>(
            "research",
            ResearchMsg::Stream(
                active_tid,
                VirtualStreamMessage::BodyEvent {
                    index: 0,
                    item_key: 5000,
                    sub_key: None,
                    event: SelectableBodyEvent::EditorAction(
                        iced::widget::text_editor::Action::Scroll { lines: 5 },
                    ),
                },
            ),
        );
        let scroll_after_wheel = shell
            .plugin_tabs::<ResearchPlugin>("research")
            .and_then(|s| s.get(active_tid))
            .map(|c| c.stream.scroll_y)
            .unwrap_or(0.0);
        assert!(
            (scroll_after_wheel - 120.0).abs() < 0.5,
            "Action::Scroll(5 lines) must forward +120px scroll delta to enclosing stream, got {scroll_after_wheel}"
        );

        // Scroll scroller down to bottom of 160-item stream -> hydrates tail item (5159) & prunes top item (5000)!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op("research_scroller", AbsoluteOffset { x: 0.0, y: 14_000.0 });
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut ui_tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(sz),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut ui_shell,
                &vp,
            );
            drop(ui_shell);
            drop(root);
            for m in bus {
                let _ = shell.update(m);
            }
        }
        {
            let ctrl = shell
                .plugin_tabs::<ResearchPlugin>("research")
                .and_then(|s| s.get(active_tid))
                .expect("tab state after scroll");
            assert!(
                ctrl.body_pool.contains(5159, None),
                "Tail item #159 must be hydrated after scrolling to bottom"
            );
            assert!(
                !ctrl.body_pool.contains(5000, None),
                "Offscreen top item #0 must be pruned after scrolling to bottom (focused_idx clamped to bottom)"
            );
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
