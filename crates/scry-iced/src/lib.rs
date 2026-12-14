pub mod archive_explorer;
pub mod archive_toolbar;
pub mod auth_recovery;
pub mod catalog;
pub mod collapsible;
pub mod default_views;
pub mod dockable_panel;
pub(crate) mod expanded_media;
pub mod icons;
pub mod input_capture;
pub mod ipc;
pub mod keybind_help;
pub mod media;
pub mod media_grid;
pub mod media_lightbox;
pub mod page_layout;
pub mod plugin;
pub mod profile;
pub mod open_tabs_search;
pub mod quick_switcher;
pub mod rich_text;
pub mod router;
pub mod screenshot;
pub mod scroll_ops;
pub mod search_bar;
pub mod selectable_text;
pub mod settings_controller;
pub mod settings_form;
pub mod settings_view;
pub mod shell;
pub mod sidebar;
pub mod tab_view_cache;
pub mod theme;
pub mod toolbar;
pub mod universal_card;
pub mod virtual_stream;
pub mod workspace;

pub use scry_core::*;
pub use scry_runtime::{
    self, ALL_PLUGINS_COOKIE_SCOPE, ActiveKeybindRecording, ActiveSurface, AgentArchiveEntry,
    ArchiveExplorerAction, ArchiveExplorerState, AuthRecoveryRequest,
    AuthRecoveryResolution, BYPASS_MEDIA_CONCURRENCY_CEILING, BrowserCookieImportReport,
    BrowserKind, DEFAULT_BACKGROUND_QUOTA_FLOOR, DEFAULT_KEYBIND_RECORD_TIMEOUT,
    EndpointBucketConfig, EndpointInflightHandle, EndpointMediaPermit, EndpointRateLimitConfig,
    EndpointRateLimiter, ExternalLaunchRecord, HostCapabilities, HostEffects, LogicalPanelId,
    LogicalPanelState, LogicalPanelUiAction, MediaLightboxAction, MediaLightboxItem,
    MediaLightboxRequest, MediaLightboxState, MediaLightboxZoom, PanelFrame, PendingArchiveDelete,
    QuickSwitcherAction, QuickSwitcherState, RateLimitWindowState, RecordingTarget,
    RequestPriority, RuntimeWindowChrome, SettingsWindowFrame, SharedCookieStore, ShellAction,
    ShellBoot, ShellCore, ShellFocusRequest, ShellFrame, WindowFrame,
    import_cookies_from_browser_dirs, import_cookies_from_browser_dirs_with_secret_provider,
    import_from_local_browsers, parse_rate_limit_headers, seed_sandbox_chromium_profile,
    seed_sandbox_gecko_profile,
};
pub use archive_explorer::view_archive_explorer;
pub use archive_toolbar::view_archive_toolbar_controls;
pub use auth_recovery::{
    AuthRecoveryBanner, auth_recovery_banner_id, auth_recovery_custom_dir_btn_id,
    auth_recovery_import_cookies_btn_id, auth_recovery_open_browser_btn_id,
    auth_recovery_paste_cookies_btn_id, auth_recovery_retry_btn_id, auth_recovery_source_chip_id,
    auth_recovery_status_id, auth_recovery_unmatched_ua_id,
};
pub use collapsible::{
    CollapsibleContainer, DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL, DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
    collapsible_toggle_button, compute_collapsible_metrics,
};
pub use default_views::{
    DefaultViewMessage, UnifiedFeedViewContext, build_container_mode_bar,
    estimate_unified_feed_item_heights, estimate_unified_feed_item_heights_with_search,
    unified_feed_badge_id, unified_feed_card_id, unified_feed_open_btn_id,
    unified_feed_scroller_id, view_blank_tab, view_container_overview,
    view_container_overview_with_bar, view_container_overview_with_bar_and_scroll,
    view_container_unified_feed, view_dormant_plugin_tab, view_unclaimed_url_tab,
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
pub use ipc::{
    IpcListener, bind_ipc_listener, bind_ipc_listener_for_profile, ipc_listener_subscription,
    send_external_open_if_running, try_forward_for_profile, try_send_urls_to_running_instance,
};
pub use media::{
    AspectFittedImage, BuiltCardMedia, CardMedia, CardMediaKind, DecodedRgbaBuffer,
    ExternalMediaPlayer, GifAnimation, GifFrame, GifFrameRgba,
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, MAX_ATLAS_TILE_WIDTH, MAX_SYNC_RGBA_PIXELS,
    MIN_SIDE_BY_SIDE_TEXT_WIDTH, MediaCache, MediaCacheEpoch, MediaStore, RenderedImageTile,
    RgbaTile, SharedPrivateBytes, TiledPhysicalImage, TiledRgbaImage, aspect_fitted_image,
    cap_rgba_buffer, compute_aspect_fitted_size, compute_fitted_expanded_image_dims,
    compute_thumbnail_pixel_dims, fallback_transparent_handle, handle_pixel_dimensions,
    is_expanded_image_oversized, load_capped_rgba_from_bytes, load_image_handle_from_bytes,
    load_image_handle_from_path, min_side_by_side_text_width, open_native_media_player,
    resolve_effective_intrinsic_size, rgba_image_handle_capped, should_push_down_expanded_media,
    slice_rgba_into_sync_tiles, stream_media_hscroll_id, stream_media_id, stream_media_zoom_id,
    try_load_capped_rgba_from_path, try_load_image_handle_from_path,
};
pub use media_grid::{
    BuiltCardMediaGrid, CardMediaGrid, CardMediaGridTile, stream_media_tile_hscroll_id,
    stream_media_tile_id, stream_media_tile_zoom_id,
};
pub use media_lightbox::view_media_lightbox;
pub use page_layout::PageLayout;
pub use plugin::{
    ClipboardPayload, ClipboardReadData, ClipboardReadKind, ClipboardReadRequest, CorePluginOutcome,
    CorePluginSnapshot, CorePluginStateRef, CoreUpdateContext, CrossUrlMode, CrossUrlRequest,
    FileDialogKind, FileDialogRequest, FileDialogSpec, FocusCycleIntent, FocusTarget,
    LivePluginTab, OffscreenScreenshotRenderer, OpenPanelInfo, PluginBoxFuture, PluginCore,
    PluginEvent, PluginHeaderAction, PluginHeaderContext, PluginInputEvent, PluginInputRole,
    PluginOutcome, PluginPanelAction, PluginRoute, PluginRouteMeta, PluginScreenshotRequest,
    PluginSettingsSection, PluginSnapshot, PluginStateRef, PluginSubscriptions, PluginTask,
    PluginTimerSpec, PluginTopology, PluginUpdateContext, PluginView, PluginViewContext,
    PluginViewUpdateResult, PluginWakeupSpec, RegisteredPluginTypes, RenderedScreenshot,
    RouteInPlaceUpdate, SYSTEM_PLUGIN_ID, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot,
    SettingsBadgeSpec, SettingsButtonKind, SettingsButtonSpec, SettingsCardSpec,
    SettingsChoiceOption, SettingsControlSpec, SettingsInlineInput, SettingsInputField,
    SettingsPathRowData, SettingsSectionSpec, SettingsStatus, SettingsTone, StreamScrollerKind,
    ViewEvent, clipboard_payload_to_iced, modifiers_to_core, unimplemented_route_placeholder,
};
pub use profile::{
    DEFAULT_TOOLKIT_ID, PluginContext, ShellProfile, execute_file_dialog_spec, launch_external_url,
    open_local_folder, persist_file_nonblocking, pick_directory, pick_open_cookie_import_file,
    pick_open_file, pick_open_settings_file, pick_save_file, pick_save_settings_file,
};
pub use keybind_help::{
    keybind_help_input_id, render_keybind_cheat_sheet_png, view_keybind_help,
};
pub use quick_switcher::{quick_switcher_input_id, view_quick_switcher};
pub use rich_text::{
    build_iced_rich_text_spans, link_yielding_click_area, render_rich_text_spans,
    rich_code_text_color, rich_pinktext_color,
};
pub use router::{
    DynPluginMessage, IcedViewTable, IntoRegisteredPlugin, PairedPlugin, RegisteredPluginBundle,
    RouterHeaderAction, RouterMessage, ViewPlugin, ViewRouter, ViewRouterMut, ViewRouterRef,
    collect_view_descendants,
};
pub use screenshot::{
    render_element_to_png, render_element_to_png_with_mode, render_element_to_rendered_screenshot,
    render_unified_feed_screenshot, wrap_screenshot_card_column,
};
pub use scroll_ops::{
    AUTOSCROLL_HOLD_DRAG_PX, AUTOSCROLL_HOLD_DURATION, DEFAULT_SCROLL_INSET,
    ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement, autoscroll_scrollable,
    slim_vertical_scrollbar,
    compute_collapse_scroll_delta, compute_expanded_media_scroll_delta,
    compute_expanded_media_scroll_delta_with_inset, compute_placement_scroll_delta,
    compute_placement_scroll_delta_with_inset, compute_placement_scroll_delta_with_options,
    execute_scroll_intents, execute_scroll_intents_with_animation,
    execute_scroll_intents_with_scroll_prefs, find_bounds, find_expanded_media_bounds,
    scroll_animation, scroll_by_offset_op, scroll_expanded_media_into_view,
    scroll_expanded_media_into_view_animated, scroll_into_view, scroll_into_view_animated,
    scroll_into_view_with_inset, scroll_into_view_with_inset_animated,
    scroll_into_view_with_options,
};
pub use search_bar::{
    BOTTOM_SEARCH_INPUT_ID, SearchBar, SearchBarMessage, SearchStatus, TabSearchState,
    bottom_search_input_id,
};
pub use selectable_text::{
    BodyClickedToken, BodyHighlight, BodyHighlighterSettings, BodyInteractionOutcome,
    BodyLineHighlighter, BodyTextParser, ContentGeneration, HydratedBodyEntry, HydratedBodyPool,
    ReadOnlyEditorGuard, SelectableBodyEvent, SelectableBodyStyle, UrlLineHighlighter,
    build_selectable_body, build_unhydrated_body_fallback, compute_body_highlighter_fingerprint,
    default_typed_url_highlighter, default_url_highlighter, format_body_highlight,
    read_only_body_key_binding, scan_url_spans, url_at_char_col,
};
pub use settings_controller::{
    KeybindDraftKey, ProfilePathKind, SettingsAsyncFuture, SettingsController,
    SettingsControllerIcedExt, SettingsEvent, SettingsOutcome, SettingsPickerKind,
    SettingsPluginHost, SettingsSurface, ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE,
};
pub use settings_form::{
    KEYBIND_ROW_HEIGHT, KEYBIND_TRACK2_WIDTH, KEYBIND_TRACK3_GAP, KEYBIND_TRACK3_RECORD_WIDTH,
    KEYBIND_TRACK3_RESET_WIDTH, KEYBIND_TRACK3_WIDTH, SETTINGS_CARD_HEADER_HEIGHT,
    SETTINGS_ROW_STACK_BREAKPOINT, SettingsPathRowSpec, settings_card, settings_danger_button,
    settings_path_row, settings_reset_chip, settings_row, settings_segmented_buttons,
    settings_stepper, settings_toggle_row,
};
pub use settings_view::{
    PendingSettingsReset, PluginSettingsSummary, SETTINGS_DETAIL_PANE_ID,
    SETTINGS_STATUS_FOOTER_HEIGHT, SETTINGS_STATUS_FOOTER_ID, SETTINGS_TAB_SEARCH_ID,
    SETTINGS_TOP_NAV_BREAKPOINT, SETTINGS_WINDOW_SEARCH_ID, SettingsBackupStatus,
    ordered_settings_sections, settings_detail_pane_size, settings_image_scaling_button_id,
    settings_privacy_account_in_private_toggle_id, settings_privacy_clear_domain_button_id,
    settings_privacy_cookie_class_button_id, settings_privacy_import_card_id,
    settings_privacy_inspector_card_id, settings_privacy_local_browser_import_button_id,
    settings_privacy_paste_import_button_id, settings_privacy_policy_card_id,
    settings_privacy_unmatched_ua_warning_id, settings_search_input_id,
    settings_sidebar_tab_style_button_id, settings_smooth_keyboard_scrolling_id,
    settings_smooth_wheel_scrolling_id,
};
pub use shell::{BrowserShell, ShellMessage};
pub use sidebar::{
    DropPosition, DropTarget, SIDEBAR_NEW_CONTAINER_BTN_ID, SIDEBAR_NEW_PRIVATE_TAB_BTN_ID,
    SIDEBAR_NEW_TAB_BTN_ID, SIDEBAR_TAB_CONTEXT_MENU_ID, SIDEBAR_TABS_SCROLLABLE_ID,
    SIDEBAR_URL_INPUT_ID, Sidebar, SidebarActionSpec, SidebarHeaderButton, SidebarMessage,
    SidebarViewParams, TAB_RENAME_INPUT_ID, TabBlinkState, is_tab_title_cut_off,
    sidebar_tab_row_id, sidebar_tabs_scrollable_id, sidebar_url_input_id,
    tab_rename_input_id, truncate_tab_title,
};
pub use tab_view_cache::RwLockTabViewCache;
pub use theme::{
    AppPalette, CustomColorsExt, DARK_PALETTE, LIGHT_PALETTE, checkbox_style, color_to_hex,
    contrast_text_on_color, contrast_text_on_highlight, hex_to_color, palette_to_iced_theme,
    resolve_palette, text_editor_style, text_input_style, text_selection_color,
    validated_text_input_style,
};
pub use toolbar::{
    FILTER_POSTS_INPUT_ID, Toolbar, filter_posts_input_id, toolbar_button, toolbar_button_style,
    toolbar_container, toolbar_disabled_button_style, toolbar_pill, toolbar_refresh_button,
    toolbar_refresh_button_wave, toolbar_search_input, toolbar_search_input_with_id,
    toolbar_toggle_button, toolbar_toggle_button_fixed, toolbar_toggle_button_style,
};
pub use universal_card::{
    CardMediaSpec, CollapsedCardStubSpec, DEFAULT_COLLAPSED_STUB_EXPAND_LABEL,
    DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL, HeaderItemSpec, IcedMediaItem, IcedTextMeasurer,
    MIN_NESTED_CARD_WIDTH_PX, MULTI_MEDIA_ITEM_GAP, NESTED_CARD_RAIL_INDENT,
    NESTED_CARD_RAIL_INDENT_PX, NESTED_CARD_RAIL_OVERHEAD_PX, NESTED_CARD_RAIL_WIDTH,
    NestedCardWidthTree, UniversalCard, UniversalCardSpec, WrappedPillsSpec,
    card_padding_from_iced, card_padding_to_iced, child_nested_avail_width,
    compute_nested_card_outer_width, compute_universal_card_geometry, compute_universal_card_width,
    resolve_stream_card_width,
    measure_exact_text_height, measure_exact_text_size, nested_card_rail_color,
    nested_card_rail_overhead, resolve_nested_tree_outer_widths, universal_card_action_button,
    universal_card_clickable_pill, universal_card_nested_rail,
    universal_card_nested_rail_with_indent, universal_card_pill,
    universal_card_selection_checkbox,
};
pub use virtual_stream::{
    BOTTOM_SPACER_KEY, KeyedVirtualColumn, MIDDLE_SPACER_KEY, MeasuredLayoutCache, PLACEHOLDER_KEY,
    STREAM_SCROLL_EMIT_DEADBAND, StreamCardIdFn, StreamMediaIdFn, StreamScrollFilter,
    TOP_SPACER_KEY, VirtualGridSpec, VirtualSliceMountSpec, VirtualStreamConfig,
    VirtualStreamController, VirtualStreamMessage, VirtualStreamOutcome, VirtualStreamUpdateParams,
    compute_stream_geometry_key, compute_virtual_grid_plan, mount_virtual_stream_slice,
    push_virtual_plan_items, should_emit_stream_scroll, view_virtual_grid,
};
pub use workspace::{RuntimeWindowId, ShellWorkspace, WindowChrome};

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use iced::{Element, Size, Task, Widget};

    #[test]
    fn test_scry_iced_ui_labels_contain_no_keybind_reminders_and_no_unwraps() {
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
            Some("vello-cpu"),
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

    #[derive(Default)]
    struct DummyNotesView;

    impl PluginCore for DummyNotesPlugin {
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
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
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
                PluginTask::none(),
            ))
        }

        fn update(
            &mut self,
            ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            msg: Self::Message,
        ) -> CorePluginOutcome<Self::Route, Self::Message> {
            match msg {
                DummyMsg::OpenLink(slug) => CorePluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::ReplaceActive {
                        route: DummyNoteRoute { slug: slug.clone() },
                        title: format!("Note: {}", slug),
                    },
                ),
                DummyMsg::ToggleScratch => CorePluginOutcome::none().with_panel_action(
                    PluginPanelAction::Toggle {
                        panel_key: "scratch".to_string(),
                    },
                ),
            }
        }

        fn on_event(
            &mut self,
            _ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            event: PluginEvent<Self::Route>,
        ) -> CorePluginOutcome<Self::Route, Self::Message> {
            if let PluginEvent::PanelClosed { panel_key, .. } = event
                && panel_key == "scratch"
            {
                self.panel_closed_count += 1;
            }
            CorePluginOutcome::none()
        }

        fn is_panel_active(
            &self,
            panel_key: &str,
            _target_tab: Option<TabId>,
            _snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
        ) -> bool {
            panel_key == "scratch"
        }

        fn search_status(
            &self,
            _tab_id: TabId,
            query: &str,
            _snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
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

    impl PluginView<DummyNotesPlugin> for DummyNotesView {
        type ViewMessage = ();

        fn view<'a>(
            &'a self,
            _core: &'a DummyNotesPlugin,
            _tab_id: TabId,
            route: &DummyNoteRoute,
            _snap: PluginSnapshot<'a, DummyNoteRoute, String>,
            ctx: PluginViewContext<'a>,
        ) -> Element<'a, ViewEvent<DummyMsg>> {
            iced::widget::text(format!("Note: {}", route.slug))
                .color(ctx.palette.text_primary)
                .boxed()
        }

        fn view_panel<'a>(
            &'a self,
            _core: &'a DummyNotesPlugin,
            panel_key: &str,
            _target_tab: Option<TabId>,
            _snap: PluginSnapshot<'a, DummyNoteRoute, String>,
            _window_size: iced::Size,
            _is_detached: bool,
            palette: AppPalette,
        ) -> Option<DockablePanelContent<'a, ViewEvent<DummyMsg>>> {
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
    }

    #[test]
    fn test_browser_shell_view_router_navigation_search_settings_and_theme_override() {
        let tmp = std::env::temp_dir().join(format!(
            "scry-iced-unit-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let profile = ShellProfile::sandboxed("scry-test", "scry Test", false, &tmp);
        let router = ViewRouter::new()
            .with_plugin((DummyNotesPlugin::default(), DummyNotesView))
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

        // Entering scry://settings/<section> in URL bar still opens an inline SettingsTab with independent section
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "scry://settings/privacy".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        assert_eq!(shell.active_url_input(), "scry://settings/privacy");
        assert_eq!(shell.settings_window_section(), "plugins");

        // Unclaimed external URL from CLI opens safe scry://unclaimed tab when no explicit fallback browser is set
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
            Some("vello-cpu"),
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
        let card_id_fn = |idx: usize, _: Option<&()>| iced::widget::Id::from(format!("custom_card_{idx}"));
        let (_, _scroll_task) = custom_ctrl.update(
            VirtualStreamMessage::BoundsResolved {
                placement: Some(WidgetPlacement {
                    card_screen_bounds: Rectangle::new(Point::new(16.0, 9500.0), Size::new(900.0, 90.0)),
                    viewport_screen_bounds: Rectangle::new(Point::new(0.0, 48.0), Size::new(960.0, 500.0)),
                }),
                mode: ScrollAlignmentMode::AlignEdge { align_top: true },
                clear_realign: false,
            },
            VirtualStreamUpdateParams::new("custom_scroller", &est_heights, &card_id_fn),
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
            Some("vello-cpu"),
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
            pending_stream: std::sync::Mutex<Vec<(TabId, VirtualStreamMessage<()>)>>,
        }

        struct MediaFeedView {
            fallback: VirtualStreamController<()>,
        }

        impl PluginCore for MediaFeedPlugin {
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
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                (input == "mediafeed://all").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Media Feed".to_string(),
                            route: MediaFeedRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }

            fn on_event(
                &mut self,
                _ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                if let PluginEvent::SessionTreeLoaded(tabs) = event {
                    for (tid, _, _, is_priv) in tabs {
                        let _ = state.tab_or_default(tid, is_priv);
                    }
                }
                CorePluginOutcome::none()
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                match msg {
                    MediaFeedMsg::SetWidthMode(mode) => {
                        self.width_mode = mode;
                    }
                    MediaFeedMsg::Stream(tid, smsg) => {
                        self.pending_stream.lock().unwrap().push((tid, smsg));
                    }
                }
                CorePluginOutcome::none()
            }
        }

        impl PluginView<MediaFeedPlugin> for MediaFeedView {
            type ViewMessage = ();

            fn on_core_outcome(
                &mut self,
                core: &MediaFeedPlugin,
                _ctx: CoreUpdateContext,
                mut state: PluginStateRef<'_, MediaFeedRoute, VirtualStreamController<()>>,
                _scroll_intents: &[ScrollIntent],
            ) -> Task<ViewEvent<MediaFeedMsg>> {
                let pending: Vec<_> = std::mem::take(&mut *core.pending_stream.lock().unwrap());
                let mut tasks = Vec::new();
                let est = vec![180.0; core.entries.len()];
                let card_id_fn =
                    |idx: usize, _: Option<&()>| iced::widget::Id::from(format!("mf_card_{idx}"));
                for (tid, smsg) in pending {
                    let is_priv = state.is_tab_private(tid);
                    let ctrl = state.tab_or_default(tid, is_priv);
                    let (_, task) = ctrl.update(
                        smsg,
                        VirtualStreamUpdateParams::new("mediafeed_scroller", &est, &card_id_fn),
                        move |m| ViewEvent::Core(MediaFeedMsg::Stream(tid, m)),
                    );
                    tasks.push(task);
                }
                Task::batch(tasks)
            }

            fn view<'a>(
                &'a self,
                core: &'a MediaFeedPlugin,
                tab_id: TabId,
                _route: &MediaFeedRoute,
                snap: PluginSnapshot<'a, MediaFeedRoute, VirtualStreamController<()>>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<MediaFeedMsg>> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let vp_h = ctrl.stream.viewport_height.max(240.0);
                let max_exp_h = (vp_h * 0.82).max(200.0);

                let mut cfg = VirtualStreamConfig::new("mediafeed_scroller");
                cfg.width_mode = core.width_mode;
                cfg.max_card_width = 680.0;

                ctrl.view_cards(
                    core.entries.len(),
                    Some(ctrl.focused_idx()),
                    cfg,
                    |idx| {
                        let e = &core.entries[idx];
                        let is_exp = ctrl.stream.is_root_media_expanded(e.key);
                        let media_spec = CardMedia::<ViewEvent<MediaFeedMsg>>::for_item(e.key)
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
                                media_items: UniversalCardSpec::media_items_from_single(media_spec),
                                body_text: Some(Cow::Borrowed(&e.body)),
                                ..UniversalCardSpec::default()
                            },
                        )
                    },
                    |idx, width_len, outer_w| {
                        let e = &core.entries[idx];
                        let is_exp = ctrl.stream.is_root_media_expanded(e.key);
                        let inner_w = (outer_w - 28.0).max(160.0);
                        let built_media = CardMedia::for_item(e.key)
                            .thumbnail(e.thumb_key.clone())
                            .full_media(e.full_key.clone())
                            .thumbnail_dims(Some(e.tn_dims))
                            .natural_dims(Some(e.orig_dims))
                            .expanded(is_exp)
                            .layout_bounds(inner_w, max_exp_h)
                            .on_toggle(ViewEvent::Core(MediaFeedMsg::Stream(
                                tab_id,
                                VirtualStreamMessage::ToggleMedia {
                                    index: idx,
                                    item_key: e.key,
                                    sub_key: None,
                                },
                            )))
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
                    move |m| ViewEvent::Core(MediaFeedMsg::Stream(tab_id, m)),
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
            "scry-iced-card-media-{}",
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

        let profile = ShellProfile::sandboxed("scry-media-test", "Media Test", true, &tmp);
        let router = ViewRouter::new()
            .with_plugin((
                MediaFeedPlugin {
                    entries: entries.clone(),
                    width_mode: CardWidthMode::Expand,
                    pending_stream: std::sync::Mutex::new(Vec::new()),
                },
                MediaFeedView {
                    fallback: VirtualStreamController::new(),
                },
            ))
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
            Some("vello-cpu"),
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
            pending_stream: std::sync::Mutex<Vec<(TabId, VirtualStreamMessage<()>)>>,
        }

        struct LongFeedView {
            fallback: VirtualStreamController<()>,
        }

        const COLLAPSED_CAP: f32 = 110.0;

        impl PluginCore for LongFeedPlugin {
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
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                (input == "longfeed://all").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Long Feed".to_string(),
                            route: LongFeedRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                match msg {
                    LongFeedMsg::HiddenBottomClicked => {
                        self.hidden_clicks += 1;
                    }
                    LongFeedMsg::Stream(tid, smsg) => {
                        self.pending_stream.lock().unwrap().push((tid, smsg));
                    }
                }
                CorePluginOutcome::none()
            }
        }

        impl PluginView<LongFeedPlugin> for LongFeedView {
            type ViewMessage = ();

            fn on_core_outcome(
                &mut self,
                core: &LongFeedPlugin,
                _ctx: CoreUpdateContext,
                mut state: PluginStateRef<'_, LongFeedRoute, VirtualStreamController<()>>,
                _scroll_intents: &[ScrollIntent],
            ) -> Task<ViewEvent<LongFeedMsg>> {
                let pending: Vec<_> = std::mem::take(&mut *core.pending_stream.lock().unwrap());
                let mut tasks = Vec::new();
                let est = vec![160.0; core.bodies.len()];
                let card_id_fn =
                    |idx: usize, _: Option<&()>| iced::widget::Id::from(format!("lf_card_{idx}"));
                for (tid, smsg) in pending {
                    let is_priv = state.is_tab_private(tid);
                    let ctrl = state.tab_or_default(tid, is_priv);
                    let (_, task) = ctrl.update(
                        smsg,
                        VirtualStreamUpdateParams::new("longfeed_scroller", &est, &card_id_fn),
                        move |m| ViewEvent::Core(LongFeedMsg::Stream(tid, m)),
                    );
                    tasks.push(task);
                }
                Task::batch(tasks)
            }

            fn view<'a>(
                &'a self,
                core: &'a LongFeedPlugin,
                tab_id: TabId,
                _route: &LongFeedRoute,
                snap: PluginSnapshot<'a, LongFeedRoute, VirtualStreamController<()>>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<LongFeedMsg>> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let mut cfg = VirtualStreamConfig::new("longfeed_scroller");
                cfg.width_mode = CardWidthMode::Expand;

                ctrl.view_cards(
                    core.bodies.len(),
                    Some(ctrl.focused_idx()),
                    cfg,
                    |idx| {
                        let (key, ref body) = core.bodies[idx];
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
                        let (key, ref body) = core.bodies[idx];
                        let is_exp = ctrl.stream.is_root_body_expanded(key);
                        let body_el: Element<'_, ViewEvent<LongFeedMsg>> = if idx == 0 {
                            iced::widget::column![
                                iced::widget::text(body.clone()).size(13).color(p.text_primary),
                                iced::widget::container(
                                    iced::widget::button(
                                        iced::widget::text("Hidden Bottom Action").size(12)
                                    )
                                    .padding([4, 8])
                                    .on_press(ViewEvent::Core(LongFeedMsg::HiddenBottomClicked))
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
                                ViewEvent::Core(LongFeedMsg::Stream(
                                    tab_id,
                                    VirtualStreamMessage::ToggleBody {
                                        index: idx,
                                        item_key: key,
                                        sub_key: None,
                                    },
                                )),
                            )
                            .into_element();
                        (key, card)
                    },
                    move |m| ViewEvent::Core(LongFeedMsg::Stream(tab_id, m)),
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
            "scry-iced-collapsible-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(4)
        ));
        let profile = ShellProfile::sandboxed("scry-collapse-test", "Collapse Test", true, &tmp);
        let router = ViewRouter::new()
            .with_plugin((
                LongFeedPlugin {
                    bodies: bodies.clone(),
                    hidden_clicks: 0,
                    pending_stream: std::sync::Mutex::new(Vec::new()),
                },
                LongFeedView {
                    fallback: VirtualStreamController::new(),
                },
            ))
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
            Some("vello-cpu"),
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
                    Some(BodyClickedToken::Custom(word.to_string()))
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
            pending_iced_tasks: std::sync::Mutex<Vec<Task<ViewEvent<ResearchMsg>>>>,
        }

        struct ResearchView {
            fallback: VirtualStreamController<()>,
        }

        impl PluginCore for ResearchPlugin {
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
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                (input == "research://stream").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Research Stream".to_string(),
                            route: ResearchRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }

            fn on_event(
                &mut self,
                _ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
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
                CorePluginOutcome::none()
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                match msg {
                    ResearchMsg::ReplaceFirstCardBody(tid, new_body) => {
                        if let Some(first) = self.items.first_mut() {
                            first.1 = new_body.clone();
                            let key = first.0;
                            if let Some(ctrl) = state.tab_mut(tid) {
                                ctrl.body_pool.replace_entry(key, None, &new_body);
                            }
                        }
                        CorePluginOutcome::none()
                    }
                    ResearchMsg::Stream(tid, smsg) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        ctrl.set_highlighter(Arc::clone(&self.highlighter));
                        let est = vec![96.0; self.items.len()];
                        let items_ref = &self.items;
                        let card_id_fn =
                            |idx: usize, _: Option<&()>| iced::widget::Id::from(format!("rs_card_{idx}"));
                        let media_id_fn =
                            |_idx: usize, item_key: u64, _sub: Option<&()>| stream_media_id(item_key);
                        let (outcome, task) = ctrl.update_with_bodies(
                            smsg,
                            VirtualStreamUpdateParams::new("research_scroller", &est, &card_id_fn)
                                .with_media_id(&media_id_fn),
                            |idx| {
                                items_ref
                                    .get(idx)
                                    .map(|(k, b)| (*k, Cow::Borrowed(b.as_str())))
                            },
                            move |m| ViewEvent::Core(ResearchMsg::Stream(tid, m)),
                        );
                        match outcome {
                            VirtualStreamOutcome::LinkClicked(url) => {
                                self.clicked_urls.push(url);
                            }
                            VirtualStreamOutcome::TokenClicked {
                                token: BodyClickedToken::Custom(value),
                                ..
                            } => {
                                self.clicked_tags.push(value);
                            }
                            _ => {}
                        }
                        self.pending_iced_tasks.lock().unwrap().push(task);
                        CorePluginOutcome::none()
                    }
                }
            }
        }

        impl PluginView<ResearchPlugin> for ResearchView {
            type ViewMessage = ();

            fn on_core_outcome(
                &mut self,
                core: &ResearchPlugin,
                _ctx: CoreUpdateContext,
                _state: PluginStateRef<'_, ResearchRoute, VirtualStreamController<()>>,
                _scroll_intents: &[ScrollIntent],
            ) -> Task<ViewEvent<ResearchMsg>> {
                Task::batch(std::mem::take(&mut *core.pending_iced_tasks.lock().unwrap()))
            }

            fn view<'a>(
                &'a self,
                core: &'a ResearchPlugin,
                tab_id: TabId,
                _route: &ResearchRoute,
                snap: PluginSnapshot<'a, ResearchRoute, VirtualStreamController<()>>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<ResearchMsg>> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let mut cfg = VirtualStreamConfig::new("research_scroller");
                cfg.width_mode = CardWidthMode::Expand;

                ctrl.view_cards(
                    core.items.len(),
                    Some(ctrl.focused_idx()),
                    cfg,
                    |idx| {
                        let (key, ref body) = core.items[idx];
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
                        let (key, ref body) = core.items[idx];
                        let body_el = iced::widget::container(ctrl.selectable_body(
                            idx,
                            key,
                            None,
                            body,
                            SelectableBodyStyle::new(&p, 1.0, 13.0),
                            move |m| ViewEvent::Core(ResearchMsg::Stream(tab_id, m)),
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
                    move |m| ViewEvent::Core(ResearchMsg::Stream(tab_id, m)),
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
            "scry-iced-selectable-body-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(5)
        ));
        let profile = ShellProfile::sandboxed("scry-body-test", "Body Test", true, &tmp);
        let router = ViewRouter::new()
            .with_plugin((
                ResearchPlugin {
                    items: items.clone(),
                    highlighter: Arc::new(TagAndUrlHighlighter),
                    clicked_urls: Vec::new(),
                    clicked_tags: Vec::new(),
                    pending_iced_tasks: std::sync::Mutex::new(Vec::new()),
                },
                ResearchView {
                    fallback: VirtualStreamController::new(),
                },
            ))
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
                modifiers: iced::keyboard::Modifiers::COMMAND,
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

    #[tokio::test]
    async fn test_appearance_image_scaling_mode_selector_and_window_scale_factor_tracking() {
        use iced::Point;
        use iced::advanced::Shell;
        use iced::advanced::layout::Layout;
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::widget::operation::Outcome;
        use std::sync::{Arc, Mutex};

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct ProbeRoute;

        struct ProbePlugin {
            observed: Arc<Mutex<(f32, ImageScalingMode)>>,
        }

        struct ProbeView;

        impl PluginCore for ProbePlugin {
            type Route = ProbeRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                "probe"
            }
            fn name(&self) -> &'static str {
                "Probe"
            }
            fn parse_url(
                &mut self,
                raw: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                raw.trim().eq_ignore_ascii_case("probe://view").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Probe".to_string(),
                            route: ProbeRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }
            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("probe://view".to_string()),
                    default_title: "Probe".to_string(),
                    icon: "🔬".to_string(),
                    display_type: "Probe".to_string(),
                }
            }
            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                CorePluginOutcome::none()
            }
        }

        impl PluginView<ProbePlugin> for ProbeView {
            type ViewMessage = ();

            fn view<'a>(
                &'a self,
                core: &'a ProbePlugin,
                _tab_id: TabId,
                _route: &ProbeRoute,
                _snap: PluginSnapshot<'a, ProbeRoute, ()>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<()>> {
                if let Ok(mut g) = core.observed.lock() {
                    *g = (ctx.scale_factor, ctx.image_scaling_mode);
                }
                iced::widget::text(format!("sf={:.2}", ctx.scale_factor)).boxed()
            }
        }

        let renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
            .await
            .expect("tiny-skia renderer");

        let sandbox = TestSandbox::new("scry_iced_scaling_mode_and_hidpi");
        let observed = Arc::new(Mutex::new((0.0_f32, ImageScalingMode::DirectGpu)));
        let profile = ShellProfile::sandboxed("scry-scaling-test", "Scaling Test", false, &sandbox);
        let router = ViewRouter::new()
            .with_plugin((
                ProbePlugin {
                    observed: Arc::clone(&observed),
                },
                ProbeView,
            ))
            .with_initial_typed_tab::<ProbePlugin>("probe", None, &ProbeRoute);

        let (mut shell, _) = BrowserShell::new(profile.clone(), router);
        let win_id = shell.focused_window_id().expect("primary window id");
        let win_size = Size::new(1080.0, 860.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = iced::Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();

        // 1. Default headless scale_factor is 1.0 and ImageScalingMode is TiledCpu
        {
            let mut root = shell.view_window(win_id);
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
        }
        assert_eq!(
            *observed.lock().expect("lock observed"),
            (1.0, ImageScalingMode::TiledCpu)
        );
        assert_eq!(shell.window_scale_factor(win_id), 1.0);

        // 2. Window Opened (2.0x) and Rescaled (1.5x) update per-window scale_factor without leaking to a 2nd window
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewWindow));
        let win_id = shell.primary_window_id().expect("primary window id");
        let win2_id = shell.focused_window_id().expect("second window id");
        assert_ne!(win_id, win2_id);

        let _ = shell.update(ShellMessage::WindowOpened {
            window_id: win_id,
            position: None,
            scale_factor: 2.0,
        });
        assert_eq!(shell.window_scale_factor(win_id), 2.0);
        assert_eq!(shell.window_scale_factor(win2_id), 1.0);

        {
            let mut root = shell.view_window(win_id);
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
        }
        assert_eq!(
            *observed.lock().expect("lock observed"),
            (2.0, ImageScalingMode::TiledCpu)
        );

        let _ = shell.update(ShellMessage::WindowRescaled {
            window_id: win_id,
            scale_factor: 1.5,
        });
        assert_eq!(shell.window_scale_factor(win_id), 1.5);
        {
            let mut root = shell.view_window(win_id);
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
        }
        assert_eq!(
            *observed.lock().expect("lock observed"),
            (1.5, ImageScalingMode::TiledCpu)
        );

        // 3. Interactive selector in SettingsTab (`scry://settings/media`) switches to DirectGpu & persists
        let _ = shell.update(ShellMessage::WindowFocused(win_id));
        let _ = shell.open_settings_tab(Some("media"));
        let click_widget_in_window =
            |shell: &mut BrowserShell, tree: &mut Tree, target_win: iced::window::Id, btn_id: iced::widget::Id| {
                let pt = {
                    let mut root = shell.view_window(target_win);
                    tree.diff(&mut root);
                    root.layout(tree, &renderer, &limits);
                    let sz = tree.size;
                    let mut op = find_bounds(btn_id);
                    root.operate(
                        tree,
                        Layout::new(sz),
                        &vp,
                        &renderer,
                        &mut iced::advanced::widget::operation::black_box(&mut op),
                    );
                    let placement = match op.finish() {
                        Outcome::Some(Some(p)) => p,
                        other => panic!("expected button bounds in settings, got {other:?}"),
                    };
                    Point::new(
                        placement.card_screen_bounds.center_x(),
                        placement.card_screen_bounds.center_y(),
                    )
                };
                let msgs = {
                    let mut root = shell.view_window(target_win);
                    tree.diff(&mut root);
                    root.layout(tree, &renderer, &limits);
                    let sz = tree.size;
                    let mut bus = Bus::new();
                    let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                    root.update(
                        tree,
                        &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                        Layout::new(sz),
                        iced::mouse::Cursor::Available(pt),
                        &renderer,
                        &mut ui_shell,
                        &vp,
                    );
                    root.update(
                        tree,
                        &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
                        Layout::new(sz),
                        iced::mouse::Cursor::Available(pt),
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

        click_widget_in_window(
            &mut shell,
            &mut ui_tree,
            win_id,
            settings_image_scaling_button_id(ImageScalingMode::DirectGpu),
        );
        assert_eq!(shell.settings().image_scaling_mode, ImageScalingMode::DirectGpu);
        let reloaded = ShellSettings::load_from(&profile.shell_settings_path())
            .expect("reloaded shell.json after DirectGpu toggle");
        assert_eq!(reloaded.image_scaling_mode, ImageScalingMode::DirectGpu);

        // Close SettingsTab so ProbePlugin tab is active again -> observes DirectGpu live!
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseActiveTab));
        {
            let mut root = shell.view_window(win_id);
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
        }
        assert_eq!(
            *observed.lock().expect("lock observed"),
            (1.5, ImageScalingMode::DirectGpu)
        );

        // 4. Interactive selector in standalone SettingsWindow Media & Playback switches back to TiledCpu live!
        let _ = shell.open_settings(Some("media"));
        let settings_wid = shell.settings_window_id().expect("settings window id");
        let mut settings_tree = Tree::empty();
        click_widget_in_window(
            &mut shell,
            &mut settings_tree,
            settings_wid,
            settings_image_scaling_button_id(ImageScalingMode::TiledCpu),
        );
        assert_eq!(shell.settings().image_scaling_mode, ImageScalingMode::TiledCpu);
    }

    #[tokio::test]
    async fn test_crisp_expanded_image_scaling_tiled_cpu_hidpi_direct_gpu_and_private_purge() {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, ImageFormat, Rgba, RgbaImage};
        use std::borrow::Cow;
        use std::io::Cursor;

        let mut renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
            .await
            .expect("tiny-skia renderer");

        // Encode a 2400x1500 (3.6 MP > 7x MAX_SYNC_RGBA_PIXELS) image with 3px black / 3px white
        // vertical stripes -> at 800x500 (exact 1/3 downscale), ideal pixels alternate 0 and 255!
        let make_striped_png = |w: u32, h: u32, period_half: u32| -> Vec<u8> {
            let mut img = RgbaImage::new(w, h);
            for (x, _y, px) in img.enumerate_pixels_mut() {
                let v = if (x / period_half).is_multiple_of(2) { 255u8 } else { 0u8 };
                *px = Rgba([v, v, v, 255]);
            }
            let mut out = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                .expect("encode striped png");
            out
        };

        let make_solid_png = |w: u32, h: u32, rgba: [u8; 4]| -> Vec<u8> {
            let img = RgbaImage::from_pixel(w, h, Rgba(rgba));
            let mut out = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                .expect("encode solid png");
            out
        };

        let striped_3600 = make_striped_png(3600, 2400, 3);
        let solid_wide_3000 = make_solid_png(3000, 1200, [42, 136, 214, 255]);

        // 1. Compare legacy 512k-capped handle vs TiledCpu on a 1800x1200 expanded box (1/2 scale of 3600x2400 -> 2.16 MP > 4x 512k):
        //    3px source stripes map to 1.5px/2px sharp stripes in TiledCpu, whereas legacy 512k crushes 3600x2400
        //    down to ~876x584 (below Nyquist of 6px period!) and upscale-blurs to 1800x1200!
        let cache = MediaCache::new();
        let stripe_key = MediaKey::ephemeral("striped_3600.png");
        let wide_key = MediaKey::ephemeral("wide_3000.png");
        cache.store_private_bytes(&stripe_key, striped_3600);
        cache.store_private_bytes(&wide_key, solid_wide_3000);

        assert_eq!(cache.resolve_full_dimensions(&stripe_key), Some((3600, 2400)));

        let legacy_contrast = {
            let capped = cache.resolve_handle(&stripe_key);
            let mut el: Element<'_, ()> = AspectFittedImage::new(capped, 1800.0, Some(1200.0))
                .natural_size(Some((3600, 2400)))
                .boxed();
            let mut tree = Tree::new(&el);
            el.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, Size::new(1800.0, 1200.0)));
            let style = iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            };
            let viewport = iced::Rectangle::with_size(Size::new(1800.0, 1200.0));
            <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
            el.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &viewport,
            );
            let bytes = renderer.screenshot(Size::new(1800, 1200), 1.0, iced::Color::BLACK);
            let row_y = 600usize;
            let mut min_v = 255u8;
            let mut max_v = 0u8;
            for x in 200..600usize {
                let v = bytes[(row_y * 1800 + x) * 4];
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
            max_v.saturating_sub(min_v)
        };

        let tiled_contrast = {
            let fallback = cache.resolve_handle(&stripe_key);
            let mut el: Element<'_, ()> = AspectFittedImage::new(fallback, 1800.0, Some(1200.0))
                .natural_size(Some((3600, 2400)))
                .media_source(&cache, stripe_key.clone(), ImageScalingMode::TiledCpu, 1.0)
                .boxed();
            let mut tree = Tree::new(&el);
            el.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, Size::new(1800.0, 1200.0)));
            let style = iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            };
            let viewport = iced::Rectangle::with_size(Size::new(1800.0, 1200.0));
            <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
            el.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &viewport,
            );
            let bytes = renderer.screenshot(Size::new(1800, 1200), 1.0, iced::Color::BLACK);
            let row_y = 600usize;
            let mut min_v = 255u8;
            let mut max_v = 0u8;
            for x in 200..600usize {
                let v = bytes[(row_y * 1800 + x) * 4];
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
            max_v.saturating_sub(min_v)
        };

        assert!(
            tiled_contrast >= 200 && tiled_contrast > legacy_contrast + 120,
            "TiledCpu must preserve sharp high-frequency contrast vs legacy 512k blur: tiled={tiled_contrast}, legacy={legacy_contrast}"
        );

        // 2. HiDPI 2.0x scale_factor on 1200x480 logical box -> 2400x960 physical pixels (>2048px wide & >512k px),
        //    sliced into seamless sub-512k tiles with zero seam artifacts across x=2048 and row boundaries!
        let tiled_hidpi = cache
            .resolve_tiled_cpu(&wide_key, 2400, 960)
            .expect("resolve 2400x960 tiled image");
        assert_eq!(
            (tiled_hidpi.physical_width, tiled_hidpi.physical_height),
            (2400, 960)
        );
        // Column 0 (2048w) splits into 4 rows (250+250+250+210); Column 1 (352w x 960h = 337,920px <= 512k) is 1 tile -> 5 tiles
        assert_eq!(tiled_hidpi.tiles.len(), 5);
        for tile in &tiled_hidpi.tiles {
            assert!(tile.width <= MAX_ATLAS_TILE_WIDTH);
            assert!(tile.width * tile.height <= MAX_SYNC_RGBA_PIXELS);
        }

        {
            let fallback = cache.resolve_handle(&wide_key);
            let mut el: Element<'_, ()> = AspectFittedImage::new(fallback, 1200.0, Some(480.0))
                .natural_size(Some((3000, 1200)))
                .media_source(&cache, wide_key.clone(), ImageScalingMode::TiledCpu, 2.0)
                .boxed();
            let mut tree = Tree::new(&el);
            el.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, Size::new(1200.0, 480.0)));
            let style = iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            };
            el.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &iced::Rectangle::with_size(Size::new(1200.0, 480.0)),
            );
            // Capture 2400x960 physical pixmap at 2.0x HiDPI scale factor with bright magenta background so any 1px gap between tiles glows [255,0,255]!
            let hidpi_rgba = renderer.screenshot(Size::new(2400, 960), 2.0, iced::Color::from_rgb8(255, 0, 255));
            assert_eq!(hidpi_rgba.len(), 2400 * 960 * 4);
            // Inspect across both vertical column boundary (x = 2046..2051) and horizontal tile strip boundaries (y = 0..960)
            for y in (10..950usize).step_by(5) {
                for x in 2044..2052usize {
                    let idx = (y * 2400 + x) * 4;
                    let px = &hidpi_rgba[idx..idx + 4];
                    assert!(
                        (i16::from(px[0]) - 42).abs() <= 2
                            && (i16::from(px[1]) - 136).abs() <= 2
                            && (i16::from(px[2]) - 214).abs() <= 2,
                        "Tile seam gap or bleed detected at physical ({x}, {y}): got {px:?}"
                    );
                }
            }
        }

        // 3. DirectGpu uncapped RGBA handle retains full 3600x2400 resolution, while animated GIF stays capped per frame
        let direct_handle = cache.resolve_direct_gpu_handle(&stripe_key);
        assert_eq!(handle_pixel_dimensions(&direct_handle), Some((3600, 2400)));

        let mut large_gif_bytes = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut large_gif_bytes);
            enc.set_repeat(Repeat::Infinite).expect("gif repeat");
            let f1 = Frame::from_parts(
                RgbaImage::from_pixel(1000, 800, Rgba([200, 40, 40, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            );
            let f2 = Frame::from_parts(
                RgbaImage::from_pixel(1000, 800, Rgba([40, 200, 40, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            );
            enc.encode_frames([f1, f2]).expect("encode large gif");
        }
        let anim = GifAnimation::from_bytes(&large_gif_bytes).expect("decode large gif");
        for gf in &anim.frames {
            let (gw, gh) = handle_pixel_dimensions(&gf.handle).expect("gif frame dims");
            assert!(
                gw * gh <= MAX_SYNC_RGBA_PIXELS,
                "Animated GIF frame must remain memory-capped <= {MAX_SYNC_RGBA_PIXELS}, got {gw}x{gh}"
            );
        }

        // 4. BrowserShell PrivateWindow close purges full-res static images, TiledCpu tiles, and DirectGpu handles
        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct PrivImgRoute;
        struct PrivImgPlugin {
            key: MediaKey,
        }
        struct PrivImgView;
        impl PluginCore for PrivImgPlugin {
            type Route = PrivImgRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();
            fn id(&self) -> &'static str {
                "privimg"
            }
            fn name(&self) -> &'static str {
                "PrivImg"
            }
            fn parse_url(
                &mut self,
                raw: &str,
                _active: Option<&Self::Route>,
                _priv: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                raw.trim().eq_ignore_ascii_case("privimg://test").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "PrivImg".to_string(),
                            route: PrivImgRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }
            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("privimg://test".to_string()),
                    default_title: "PrivImg".to_string(),
                    icon: "🕶".to_string(),
                    display_type: "PrivImg".to_string(),
                }
            }
            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                CorePluginOutcome::none()
            }
        }
        impl PluginView<PrivImgPlugin> for PrivImgView {
            type ViewMessage = ();
            fn view<'a>(
                &'a self,
                core: &'a PrivImgPlugin,
                _tab_id: TabId,
                _route: &PrivImgRoute,
                snap: PluginSnapshot<'a, PrivImgRoute, ()>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<()>> {
                let built = CardMedia::for_item(1)
                    .full_media(core.key.clone())
                    .natural_dims(Some((3000, 1200)))
                    .expanded(true)
                    .view_context(&ctx)
                    .layout_bounds(800.0, 500.0)
                    .build(snap.media, &ctx.palette);
                UniversalCard::new(0, &ctx.palette)
                    .push_header_item(iced::widget::text(Cow::Borrowed("Private Photo")).size(13).boxed())
                    .card_media(built)
                    .into_element()
            }
        }

        let sandbox = TestSandbox::new("scry_iced_private_fullres_purge");
        let ephem_key = MediaKey::ephemeral("secret_fullres_photo.png");
        let profile = ShellProfile::sandboxed("scry-priv-purge", "Priv Purge", false, &sandbox);
        let router = ViewRouter::new().with_plugin((
            PrivImgPlugin {
                key: ephem_key.clone(),
            },
            PrivImgView,
        ));
        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
        let priv_wid = shell.focused_window_id().expect("private window id");
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "privimg://test".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        shell
            .media_cache()
            .store_private_bytes(&ephem_key, make_solid_png(3000, 1200, [180, 50, 90, 255]));

        // Render in both TiledCpu and DirectGpu inside the PrivateWindow so all full-res caches populate
        {
            let mut root = shell.view_window(priv_wid);
            let mut tree = Tree::empty();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, Size::new(960.0, 640.0)));
            let style = iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            };
            root.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &iced::Rectangle::with_size(Size::new(960.0, 640.0)),
            );
            let _ = renderer.screenshot(Size::new(960, 640), 1.0, iced::Color::BLACK);
        }
        let _ = shell.apply_settings(|sc, _| {
            sc.set_image_scaling_mode(ImageScalingMode::DirectGpu);
            SettingsOutcome::none()
        });
        {
            let mut root = shell.view_window(priv_wid);
            let mut tree = Tree::empty();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, Size::new(960.0, 640.0)));
            let style = iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            };
            root.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &iced::Rectangle::with_size(Size::new(960.0, 640.0)),
            );
            let _ = renderer.screenshot(Size::new(960, 640), 1.0, iced::Color::BLACK);
        }
        assert!(shell.media_cache().has_cached_full_media(&ephem_key));

        // Close the PrivateWindow -> all ephemeral full-res images, tiles, and DirectGpu handles must purge!
        let _ = shell.update(ShellMessage::WindowClosed(priv_wid));
        assert!(!shell.media_cache().has_private_bytes(&ephem_key));
        assert!(!shell.media_cache().has_cached_full_media(&ephem_key));
        assert_eq!(shell.media_cache().resolve_full_dimensions(&ephem_key), None);
    }

    #[tokio::test]
    async fn test_full_resolution_zoom_modes_scoped_horizontal_scroll_and_virtualized_height_accuracy() {
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::{Layout, Shell};
        use iced::widget::operation::scrollable::AbsoluteOffset;
        use iced::{Point, Rectangle};
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::borrow::Cow;
        use std::io::Cursor;

        let mut renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
            .await
            .expect("tiny-skia renderer");

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct ZoomGalleryRoute;

        #[derive(Debug, Clone)]
        enum ZoomGalleryMsg {
            Stream(TabId, VirtualStreamMessage<()>),
        }

        #[derive(Clone)]
        struct ZoomGalleryEntry {
            key: u64,
            title: String,
            body: String,
            thumb_key: MediaKey,
            full_key: MediaKey,
            tn_dims: (u32, u32),
            orig_dims: (u32, u32),
        }

        struct ZoomGalleryPlugin {
            entries: Vec<ZoomGalleryEntry>,
            pending_iced_tasks: std::sync::Mutex<Vec<Task<ViewEvent<ZoomGalleryMsg>>>>,
        }

        struct ZoomGalleryView {
            fallback: VirtualStreamController<()>,
        }

        impl ZoomGalleryPlugin {
            fn card_spec<'a>(
                entry: &'a ZoomGalleryEntry,
                ctrl: &VirtualStreamController<()>,
                media_cache: &MediaCache,
                inner_w: f32,
                max_exp_h: f32,
            ) -> UniversalCardSpec<'a> {
                let mode = ctrl.stream.root_media_expansion_mode(entry.key);
                let media_spec = CardMedia::<ViewEvent<ZoomGalleryMsg>>::for_item(entry.key)
                    .thumbnail(entry.thumb_key.clone())
                    .full_media(entry.full_key.clone())
                    .thumbnail_dims(Some(entry.tn_dims))
                    .natural_dims(Some(entry.orig_dims))
                    .expansion_mode(mode)
                    .layout_bounds(inner_w, max_exp_h)
                    .resolve_spec(media_cache);
                UniversalCardSpec {
                    header_items: vec![HeaderItemSpec {
                        label: Cow::Borrowed(&entry.title),
                        font_size: 13.0,
                        horizontal_padding: 0.0,
                    }],
                    media_items: UniversalCardSpec::media_items_from_single(media_spec),
                    body_text: Some(Cow::Borrowed(&entry.body)),
                    ..UniversalCardSpec::default()
                }
            }
        }

        impl PluginCore for ZoomGalleryPlugin {
            type Route = ZoomGalleryRoute;
            type Settings = ();
            type Message = ZoomGalleryMsg;
            type TabState = VirtualStreamController<()>;

            fn id(&self) -> &'static str {
                "zoomgallery"
            }
            fn name(&self) -> &'static str {
                "Zoom Gallery"
            }
            fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
                default_stream_keybind_specs()
            }
            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("zoomgallery://all".to_string()),
                    default_title: "Zoom Gallery".to_string(),
                    icon: "🔍".to_string(),
                    display_type: "Gallery".to_string(),
                }
            }
            fn parse_url(
                &mut self,
                raw: &str,
                _active: Option<&Self::Route>,
                _priv: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                raw.trim().eq_ignore_ascii_case("zoomgallery://all").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Zoom Gallery".to_string(),
                            route: ZoomGalleryRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }
            fn on_event(
                &mut self,
                ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                let Some(tid) = ctx.active_tab else {
                    return CorePluginOutcome::none();
                };
                if let PluginEvent::KeybindAction(action_id) = event {
                    let is_priv = state.is_tab_private(tid);
                    let ctrl = state.tab_or_default(tid, is_priv);
                    let len = self.entries.len();
                    let scroller = "zg_scroller";
                    let card_id_fn = |idx: usize, _: Option<&()>| iced::widget::Id::from(format!("zg_card_{idx}"));
                    let map_fn = move |m| ViewEvent::Core(ZoomGalleryMsg::Stream(tid, m));
                    let task = match action_id.as_str() {
                        STREAM_ACTION_NEXT => ctrl.step_next(len, None, scroller, card_id_fn, map_fn),
                        STREAM_ACTION_PREV => ctrl.step_prev(len, None, scroller, card_id_fn, map_fn),
                        STREAM_ACTION_ACTIVATE => {
                            let idx = ctrl.focused_idx().min(len.saturating_sub(1));
                            if let Some(entry) = self.entries.get(idx) {
                                let est = vec![160.0; len];
                                let (_, t) = ctrl.update(
                                    VirtualStreamMessage::ToggleMedia {
                                        index: idx,
                                        item_key: entry.key,
                                        sub_key: None,
                                    },
                                    VirtualStreamUpdateParams::new(scroller, &est, &card_id_fn),
                                    map_fn,
                                );
                                t
                            } else {
                                Task::none()
                            }
                        }
                        STREAM_ACTION_ZOOM_MEDIA => {
                            let idx = ctrl.focused_idx().min(len.saturating_sub(1));
                            if let Some(entry) = self.entries.get(idx) {
                                let est = vec![160.0; len];
                                let (_, t) = ctrl.update(
                                    VirtualStreamMessage::ToggleMediaZoom {
                                        index: idx,
                                        item_key: entry.key,
                                        sub_key: None,
                                    },
                                    VirtualStreamUpdateParams::new(scroller, &est, &card_id_fn),
                                    map_fn,
                                );
                                t
                            } else {
                                Task::none()
                            }
                        }
                        _ => Task::none(),
                    };
                    self.pending_iced_tasks.lock().unwrap().push(task);
                }
                CorePluginOutcome::none()
            }
            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                match msg {
                    ZoomGalleryMsg::Stream(tid, smsg) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        let est = vec![160.0; self.entries.len()];
                        let card_id_fn =
                            |idx: usize, _: Option<&()>| iced::widget::Id::from(format!("zg_card_{idx}"));
                        let (_, task) = ctrl.update(
                            smsg,
                            VirtualStreamUpdateParams::new("zg_scroller", &est, &card_id_fn),
                            move |m| ViewEvent::Core(ZoomGalleryMsg::Stream(tid, m)),
                        );
                        self.pending_iced_tasks.lock().unwrap().push(task);
                        CorePluginOutcome::none()
                    }
                }
            }
        }

        impl PluginView<ZoomGalleryPlugin> for ZoomGalleryView {
            type ViewMessage = ();

            fn on_core_outcome(
                &mut self,
                core: &ZoomGalleryPlugin,
                _ctx: CoreUpdateContext,
                _state: PluginStateRef<'_, ZoomGalleryRoute, VirtualStreamController<()>>,
                _scroll_intents: &[ScrollIntent],
            ) -> Task<ViewEvent<ZoomGalleryMsg>> {
                Task::batch(std::mem::take(&mut *core.pending_iced_tasks.lock().unwrap()))
            }

            fn view<'a>(
                &'a self,
                core: &'a ZoomGalleryPlugin,
                tab_id: TabId,
                _route: &ZoomGalleryRoute,
                snap: PluginSnapshot<'a, ZoomGalleryRoute, VirtualStreamController<()>>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<ZoomGalleryMsg>> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let vp_w = ctrl.stream.viewport_width.max(320.0);
                let vp_h = ctrl.stream.viewport_height.max(240.0);
                let max_exp_h = (vp_h * 0.82).max(200.0);
                let est_inner_w = (vp_w - 32.0 - 28.0).max(160.0);

                let mut cfg = VirtualStreamConfig::new("zg_scroller");
                cfg.width_mode = CardWidthMode::Expand;

                ctrl.view_cards(
                    core.entries.len(),
                    Some(ctrl.focused_idx()),
                    cfg,
                    |idx| {
                        let e = &core.entries[idx];
                        (
                            e.key,
                            ZoomGalleryPlugin::card_spec(e, ctrl, snap.media, est_inner_w, max_exp_h),
                        )
                    },
                    |idx, width_len, outer_w| {
                        let e = &core.entries[idx];
                        let inner_w = (outer_w - 28.0).max(160.0);
                        let built_media = CardMedia::for_stream_item(
                            &ctrl.stream,
                            idx,
                            e.key,
                            None,
                            |m| ViewEvent::Core(ZoomGalleryMsg::Stream(tab_id, m)),
                        )
                        .thumbnail(e.thumb_key.clone())
                        .full_media(e.full_key.clone())
                        .thumbnail_dims(Some(e.tn_dims))
                        .natural_dims(Some(e.orig_dims))
                        .view_context(&ctx)
                        .layout_bounds(inner_w, max_exp_h)
                        .build(snap.media, &p);

                        let card = UniversalCard::new(idx, &p)
                            .id(format!("zg_card_{idx}"))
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
                    move |m| ViewEvent::Core(ZoomGalleryMsg::Stream(tab_id, m)),
                )
            }
        }

        let encode_png = |img: RgbaImage| -> Vec<u8> {
            let mut out = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                .expect("encode png");
            out
        };

        // 100 entries (> 80 virtualization threshold!)
        let mut entries = Vec::with_capacity(100);
        for i in 0..100usize {
            let key = 8000 + (i as u64);
            let (tn_dims, orig_dims) = if i == 0 {
                ((100, 75), (240, 180)) // Small non-oversized image
            } else if i == 1 {
                ((125, 63), (1800, 900)) // Wide & tall oversized panorama (3 color bands: red | green | blue)
            } else {
                ((100, 75), (320, 240))
            };
            let body = "Long descriptive paragraph verifying outer card text wrapping stays strictly bounded within the stream viewport width even when a wide 1:1 image is horizontally scrollable.".repeat(2);
            entries.push(ZoomGalleryEntry {
                key,
                title: format!("Item #{i}"),
                body,
                thumb_key: MediaKey::ephemeral(format!("zg_tn_{i}")),
                full_key: MediaKey::ephemeral(format!("zg_full_{i}")),
                tn_dims,
                orig_dims,
            });
        }

        let sandbox = TestSandbox::new("scry_iced_zoom_and_hscroll");
        let profile = ShellProfile::sandboxed("scry-zoom-test", "Zoom Test", true, &sandbox);
        let router = ViewRouter::new()
            .with_plugin((
                ZoomGalleryPlugin {
                    entries: entries.clone(),
                    pending_iced_tasks: std::sync::Mutex::new(Vec::new()),
                },
                ZoomGalleryView {
                    fallback: VirtualStreamController::new(),
                },
            ))
            .with_initial_typed_tab::<ZoomGalleryPlugin>("zoomgallery", None, &ZoomGalleryRoute);
        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));

        let small_thumb = encode_png(RgbaImage::from_pixel(100, 75, Rgba([90, 110, 140, 255])));
        let small_full = encode_png(RgbaImage::from_pixel(240, 180, Rgba([70, 160, 120, 255])));
        let mut wide_img = RgbaImage::new(1800, 900);
        for (x, _y, px) in wide_img.enumerate_pixels_mut() {
            *px = if x < 600 {
                Rgba([230, 30, 30, 255]) // Left band: RED
            } else if x < 1200 {
                Rgba([30, 210, 50, 255]) // Middle band: GREEN
            } else {
                Rgba([30, 70, 240, 255]) // Right band: BLUE
            };
        }
        let wide_full = encode_png(wide_img);

        for (i, e) in entries.iter().enumerate() {
            shell
                .media_cache()
                .store_private_bytes(&e.thumb_key, small_thumb.clone());
            if i == 1 {
                shell
                    .media_cache()
                    .store_private_bytes(&e.full_key, wide_full.clone());
            } else {
                shell
                    .media_cache()
                    .store_private_bytes(&e.full_key, small_full.clone());
            }
        }

        let win_size = Size::new(960.0, 640.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();

        let pump_frame = |shell: &mut BrowserShell, tree: &mut Tree, renderer: &iced::Renderer| {
            for _ in 0..3 {
                let msgs = {
                    let mut root = shell.view();
                    tree.diff(&mut root);
                    root.layout(tree, renderer, &limits);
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
                        renderer,
                        &mut ui_shell,
                        &vp,
                    );
                    drop(ui_shell);
                    bus.into_iter().collect::<Vec<_>>()
                };
                if msgs.is_empty() {
                    break;
                }
                for m in msgs {
                    let task = shell.update(m);
                    // Resolve synchronous widget operations if any
                    let _ = task;
                }
            }
        };

        let try_find_bounds =
            |shell: &mut BrowserShell, tree: &mut Tree, renderer: &iced::Renderer, id: iced::widget::Id| -> Option<WidgetPlacement> {
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, renderer, &limits);
                let sz = tree.size;
                let mut op = find_bounds(id);
                root.operate(
                    tree,
                    Layout::new(sz),
                    &vp,
                    renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                match op.finish() {
                    Outcome::Some(opt) => opt,
                    _ => None,
                }
            };

        let click_at = |shell: &mut BrowserShell,
                        tree: &mut Tree,
                        renderer: &iced::Renderer,
                        pt: Point,
                        shift: bool| {
            let msgs = {
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, renderer, &limits);
                let sz = tree.size;
                let mut bus = Bus::new();
                let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                let mods = if shift {
                    iced::keyboard::Modifiers::SHIFT
                } else {
                    iced::keyboard::Modifiers::empty()
                };
                root.update(
                    tree,
                    &iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)),
                    Layout::new(sz),
                    iced::mouse::Cursor::Available(pt),
                    renderer,
                    &mut ui_shell,
                    &vp,
                );
                root.update(
                    tree,
                    &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                    Layout::new(sz),
                    iced::mouse::Cursor::Available(pt),
                    renderer,
                    &mut ui_shell,
                    &vp,
                );
                root.update(
                    tree,
                    &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
                    Layout::new(sz),
                    iced::mouse::Cursor::Available(pt),
                    renderer,
                    &mut ui_shell,
                    &vp,
                );
                drop(ui_shell);
                bus.into_iter().collect::<Vec<_>>()
            };
            let _ = shell.update(ShellMessage::ModifiersChanged(if shift {
                iced::keyboard::Modifiers::SHIFT
            } else {
                iced::keyboard::Modifiers::empty()
            }));
            for m in msgs {
                let _ = shell.update(m);
            }
        };

        pump_frame(&mut shell, &mut ui_tree, &renderer);
        let active_tid = shell.focused_tree().and_then(|t| t.active_tab_id).expect("active tid");

        // 1. Non-oversized Card 0 (240x180): normal click expands to Fit WITHOUT showing [1:1] button
        let m0 = try_find_bounds(&mut shell, &mut ui_tree, &renderer, stream_media_id(entries[0].key))
            .expect("card 0 media");
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(m0.card_screen_bounds.x + 16.0, m0.card_screen_bounds.y + 16.0),
            false,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[0].key),
            MediaExpansionMode::Fit
        );
        assert!(
            try_find_bounds(
                &mut shell,
                &mut ui_tree,
                &renderer,
                stream_media_zoom_id(entries[0].key)
            )
            .is_none(),
            "Small non-oversized image must not show redundant [1:1] button"
        );
        // Collapse card 0 back to Thumbnail
        let m0_exp = try_find_bounds(&mut shell, &mut ui_tree, &renderer, stream_media_id(entries[0].key))
            .expect("card 0 expanded media");
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(m0_exp.card_screen_bounds.x + 16.0, m0_exp.card_screen_bounds.y + 16.0),
            false,
        );

        // Record Card 2 width & height before expanding Card 1 so we verify sibling text wrapping stays untouched
        let card2_before = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            iced::widget::Id::from("zg_card_2"),
        )
        .expect("card 2 before");

        // 2. Oversized Card 1 (1800x900): normal click expands Thumbnail -> Fit and shows [1:1] button!
        let m1_thumb = try_find_bounds(&mut shell, &mut ui_tree, &renderer, stream_media_id(entries[1].key))
            .expect("card 1 thumb");
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(m1_thumb.card_screen_bounds.x + 20.0, m1_thumb.card_screen_bounds.y + 20.0),
            false,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::Fit
        );
        let zoom_btn_fit = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            stream_media_zoom_id(entries[1].key),
        )
        .expect("[1:1] button must appear on oversized expanded image");

        // 3. Click [1:1] button -> switches Fit -> FullResolution (1:1)!
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(
                zoom_btn_fit.card_screen_bounds.center_x(),
                zoom_btn_fit.card_screen_bounds.center_y(),
            ),
            false,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::FullResolution
        );

        // Verify exact deterministic 1:1 card height in UniversalCardSpec (natural_height 900 + scrollbar 12.0 + chrome)
        // AND verify outer card width stays bounded (outer stream Scrollable stays strictly vertical, text wraps normally!)
        let card1_full = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            iced::widget::Id::from("zg_card_1"),
        )
        .expect("card 1 in 1:1 mode");
        let media1_full = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            stream_media_id(entries[1].key),
        )
        .expect("media 1 in 1:1 mode");
        assert!(
            (media1_full.card_screen_bounds.height - (900.0 + HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE)).abs() <= 1.0,
            "1:1 wide media height must equal natural_height (900) + scrollbar allowance ({}), got {}",
            HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
            media1_full.card_screen_bounds.height
        );
        assert!(
            card1_full.card_screen_bounds.width <= 940.0,
            "Card 1 outer width must remain bounded by vertical stream viewport (<= 940px), got {}",
            card1_full.card_screen_bounds.width
        );

        // Compare UniversalCardSpec estimated 1:1 height against actual laid-out height!
        {
            let ctrl = shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state");
            let vp_w = ctrl.stream.viewport_width;
            let vp_h = ctrl.stream.viewport_height;
            let max_exp_h = (vp_h * 0.82).max(200.0);
            let inner_w = (card1_full.card_screen_bounds.width - 28.0).max(160.0);
            let spec = ZoomGalleryPlugin::card_spec(
                &entries[1],
                ctrl,
                shell.media_cache(),
                inner_w,
                max_exp_h,
            );
            let (_, _, est_h) = compute_universal_card_geometry(
                &spec,
                CardWidthMode::Expand,
                0.0,
                vp_w,
                vp_h,
                32.0,
                true,
            );
            assert!(
                (est_h - card1_full.card_screen_bounds.height).abs() <= 2.0,
                "UniversalCardSpec 1:1 height estimate ({est_h}) must match laid-out height ({}) within 2px",
                card1_full.card_screen_bounds.height
            );
        }

        // Verify sibling Card 2 width & wrapped text height are completely unaffected by Card 1's 1800px 1:1 media!
        let card2_during_1to1 = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            iced::widget::Id::from("zg_card_2"),
        )
        .expect("card 2 during 1:1");
        assert!(
            (card2_during_1to1.card_screen_bounds.width - card2_before.card_screen_bounds.width).abs() <= 1.0
                && (card2_during_1to1.card_screen_bounds.height - card2_before.card_screen_bounds.height).abs() <= 1.0,
            "Sibling card text wrapping must remain completely unaffected: before={:?}, during={:?}",
            card2_before.card_screen_bounds,
            card2_during_1to1.card_screen_bounds
        );

        // Verify scoped horizontal panning shifts rendered pixels across RED (0..600) | GREEN (600..1200) | BLUE (1200..1800)!
        let sample_media_pixel =
            |shell: &mut BrowserShell,
             tree: &mut Tree,
             renderer: &mut iced::Renderer,
             rel_x: f32|
             -> [u8; 4] {
                let m_bounds = try_find_bounds(shell, tree, renderer, stream_media_id(entries[1].key))
                    .expect("media bounds")
                    .card_screen_bounds;
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, renderer, &limits);
                let style = iced::advanced::renderer::Style {
                    text_color: iced::Color::WHITE,
                };
                root.draw(
                    tree,
                    renderer,
                    &iced::Theme::Dark,
                    &style,
                    Layout::new(tree.size),
                    iced::mouse::Cursor::Unavailable,
                    &vp,
                );
                let rgba = renderer.screenshot(Size::new(960, 640), 1.0, iced::Color::BLACK);
                let sx = ((m_bounds.x + rel_x).round() as usize).clamp(0, 959);
                let sy = ((m_bounds.y + 80.0).round() as usize).clamp(0, 639);
                let off = (sy * 960 + sx) * 4;
                [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
            };

        // Before pan (scroll_x = 0): rel_x = 450 maps to source x = 450 (RED band < 600)
        let px_before_pan = sample_media_pixel(&mut shell, &mut ui_tree, &mut renderer, 450.0);
        assert!(
            px_before_pan[0] > 200 && px_before_pan[2] < 60,
            "Before horizontal pan, x=450 of 1:1 media must show RED band, got {px_before_pan:?}"
        );

        // Pan ONLY Card 1's scoped horizontal scroller to its right end (scroll_x = 1800 - ~900 = ~900px)!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op(
                stream_media_hscroll_id(entries[1].key),
                AbsoluteOffset { x: 1200.0, y: 0.0 },
            );
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
        }
        pump_frame(&mut shell, &mut ui_tree, &renderer);
        // At scroll_x ~= 900: rel_x = 120 maps to source x ~= 1020 (GREEN) and rel_x = 450 maps to source x ~= 1350 (BLUE)!
        let px_green = sample_media_pixel(&mut shell, &mut ui_tree, &mut renderer, 120.0);
        let px_blue = sample_media_pixel(&mut shell, &mut ui_tree, &mut renderer, 450.0);
        assert!(
            px_green[1] > 190 && px_green[0] < 60 && px_blue[2] > 200 && px_blue[0] < 60,
            "After horizontal pan, scoped horizontal scroller must reveal GREEN (x~1020={px_green:?}) and BLUE (x~1350={px_blue:?}) bands"
        );

        // 4. Click [Fit] button -> switches 1:1 -> Fit!
        let zoom_btn_1to1 = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            stream_media_zoom_id(entries[1].key),
        )
        .expect("[Fit] button in 1:1 mode");
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(
                zoom_btn_1to1.card_screen_bounds.center_x(),
                zoom_btn_1to1.card_screen_bounds.center_y(),
            ),
            false,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::Fit
        );

        // 5. Shift+LeftClick on image toggles Fit -> 1:1, and Shift+LeftClick again toggles 1:1 -> Fit!
        let m1_fit = try_find_bounds(&mut shell, &mut ui_tree, &renderer, stream_media_id(entries[1].key))
            .expect("card 1 fit media");
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(m1_fit.card_screen_bounds.x + 40.0, m1_fit.card_screen_bounds.y + 40.0),
            true,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::FullResolution
        );

        let m1_1to1 = try_find_bounds(&mut shell, &mut ui_tree, &renderer, stream_media_id(entries[1].key))
            .expect("card 1 1:1 media");
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(m1_1to1.card_screen_bounds.x + 40.0, m1_1to1.card_screen_bounds.y + 40.0),
            true,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::Fit
        );

        // 6. Focus Card 1 ('j') and press 'z' (stream_zoom_media) -> toggles Fit -> 1:1!
        let _ = shell.update(ShellMessage::ModifiersChanged(iced::keyboard::Modifiers::empty()));
        let win_id = shell.focused_window_id();
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::FullResolution
        );

        // Scroll outer stream down 750px so Card 1's top is scrolled far above viewport (y < -400),
        // then press 'z' (1:1 -> Fit) and verify automatic post-toggle scroll stabilization!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op("zg_scroller", AbsoluteOffset { x: 0.0, y: 750.0 });
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
        }
        pump_frame(&mut shell, &mut ui_tree, &renderer);
        let c1_scrolled_past = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            iced::widget::Id::from("zg_card_1"),
        )
        .expect("card 1 scrolled past");
        assert!(
            c1_scrolled_past.card_screen_bounds.y < -300.0,
            "Card 1 top should be scrolled far above viewport before 1:1 -> Fit shrink, got y={}",
            c1_scrolled_past.card_screen_bounds.y
        );

        // Press 'z' to toggle 1:1 -> Fit -> PostLayoutCheck triggers ExpandedMediaBoundsResolved negative scroll delta!
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
            is_input_focused: false,
        });
        // Run layout + RedrawRequested -> emits PostLayoutCheck -> returns operate(find_expanded_media_bounds) Task;
        // execute find_expanded_media_bounds and feed ExpandedMediaBoundsResolved -> scroll_by!
        pump_frame(&mut shell, &mut ui_tree, &renderer);
        {
            let media_placement = {
                let mut root = shell.view();
                ui_tree.diff(&mut root);
                root.layout(&mut ui_tree, &renderer, &limits);
                let sz = ui_tree.size;
                let mut op = find_expanded_media_bounds(
                    stream_media_id(entries[1].key),
                    Some(iced::widget::Id::from("zg_card_1")),
                );
                root.operate(
                    &mut ui_tree,
                    Layout::new(sz),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                match op.finish() {
                    Outcome::Some(p) => p,
                    _ => None,
                }
            };
            if let Some(ref p) = media_placement
                && let Some(delta) = compute_expanded_media_scroll_delta(p, false, true)
            {
                let _ = shell.send_plugin_message::<ZoomGalleryPlugin>(
                    "zoomgallery",
                    ZoomGalleryMsg::Stream(
                        active_tid,
                        VirtualStreamMessage::ExpandedMediaBoundsResolved {
                            placement: media_placement,
                            is_expanded: false,
                            is_selected: true,
                        },
                    ),
                );
                let mut root = shell.view();
                ui_tree.diff(&mut root);
                root.layout(&mut ui_tree, &renderer, &limits);
                let sz = ui_tree.size;
                let mut op = scroll_by_offset_op("zg_scroller", AbsoluteOffset { x: 0.0, y: delta });
                root.operate(
                    &mut ui_tree,
                    Layout::new(sz),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                drop(root);
                pump_frame(&mut shell, &mut ui_tree, &renderer);
            }
        }
        let c1_stabilized = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            iced::widget::Id::from("zg_card_1"),
        )
        .expect("card 1 stabilized");
        assert!(
            (c1_stabilized.card_screen_bounds.y - DEFAULT_SCROLL_INSET).abs() <= 2.0,
            "Shrinking 1:1 -> Fit must stabilize Card 1 top back to +12px inset, got y={}",
            c1_stabilized.card_screen_bounds.y
        );

        // 7. Press 'z' back to 1:1, then normal Left-Click (no Shift) collapses 1:1 directly back to Thumbnail!
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::FullResolution
        );
        let m1_collapse_click = try_find_bounds(
            &mut shell,
            &mut ui_tree,
            &renderer,
            stream_media_id(entries[1].key),
        )
        .expect("media 1 before collapse click");
        click_at(
            &mut shell,
            &mut ui_tree,
            &renderer,
            Point::new(
                m1_collapse_click.card_screen_bounds.x + 40.0,
                m1_collapse_click.card_screen_bounds.y + 40.0,
            ),
            false,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::Thumbnail
        );

        // 8. Pressing Enter (stream_activate) toggles Thumbnail <-> Fit without touching 1:1!
        let enter_input =
            KeyPressInput::named(scry_core::DomainNamedKey::Enter, DomainKeyCode::Enter);
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: enter_input.clone(),
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::Fit
        );
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: enter_input,
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin_tabs::<ZoomGalleryPlugin>("zoomgallery")
                .and_then(|s| s.get(active_tid))
                .expect("tab state")
                .stream
                .root_media_expansion_mode(entries[1].key),
            MediaExpansionMode::Thumbnail
        );
    }

    #[tokio::test]
    async fn test_virtual_stream_controller_subkey_dfs_child_alignment_and_scroll_clamping() {
        use scry_core::{
            DomainKeyCode, KeyPressInput, STREAM_ACTION_NEXT, STREAM_ACTION_PREV,
            default_stream_keybind_specs,
        };
        use iced::Length;
        use iced::advanced::Shell;
        use iced::advanced::layout::Layout;
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::widget::operation::Outcome;
        use iced::widget::operation::scrollable::AbsoluteOffset;

        type SubPath = Vec<u64>;

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct NestedFeedRoute;

        #[derive(Debug, Clone)]
        enum NestedFeedMsg {
            Stream(TabId, VirtualStreamMessage<SubPath>),
        }

        struct NestedFeedPlugin {
            pending_iced_tasks: std::sync::Mutex<Vec<Task<ViewEvent<NestedFeedMsg>>>>,
        }

        struct NestedFeedView {
            fallback: VirtualStreamController<SubPath>,
        }

        impl NestedFeedPlugin {
            fn sub_paths_for(idx: usize) -> Vec<SubPath> {
                match idx {
                    0 => vec![vec![0, 1], vec![0, 2]],
                    _ => Vec::new(),
                }
            }

            fn card_id(idx: usize, sub: Option<&SubPath>) -> iced::widget::Id {
                match sub {
                    Some(p) => iced::widget::Id::from(format!(
                        "nf_sub_{}_{}",
                        idx,
                        p.iter().map(u64::to_string).collect::<Vec<_>>().join("_")
                    )),
                    None => iced::widget::Id::from(format!("nf_card_{idx}")),
                }
            }

            fn body_id(idx: usize, sub: Option<&SubPath>) -> iced::widget::Id {
                match sub {
                    Some(p) => Self::card_id(idx, Some(p)),
                    None => iced::widget::Id::from(format!("nf_body_{idx}")),
                }
            }
        }

        impl PluginCore for NestedFeedPlugin {
            type Route = NestedFeedRoute;
            type Settings = ();
            type Message = NestedFeedMsg;
            type TabState = VirtualStreamController<SubPath>;

            fn id(&self) -> &'static str {
                "nestedfeed"
            }
            fn name(&self) -> &'static str {
                "Nested Feed"
            }
            fn keybind_specs(&self) -> Vec<scry_core::PluginKeybindSpec> {
                default_stream_keybind_specs()
            }
            fn parse_url(
                &mut self,
                raw: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                raw.trim().eq_ignore_ascii_case("nestedfeed://main").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Nested Feed".to_string(),
                            route: NestedFeedRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }
            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("nestedfeed://main".to_string()),
                    default_title: "Nested Feed".to_string(),
                    icon: "🌳".to_string(),
                    display_type: "Nested Feed".to_string(),
                }
            }
            fn on_event(
                &mut self,
                ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                if let PluginEvent::KeybindAction(action_id) = event
                    && let Some(tid) = ctx.active_tab
                {
                    let is_priv = state.is_tab_private(tid);
                    let ctrl = state.tab_or_default(tid, is_priv);
                    let subs_fn = Self::sub_paths_for;
                    let task = match action_id.as_str() {
                        STREAM_ACTION_NEXT => ctrl.step_next(
                            20,
                            Some(&subs_fn),
                            "nf_scroller",
                            Self::card_id,
                            move |m| ViewEvent::Core(NestedFeedMsg::Stream(tid, m)),
                        ),
                        STREAM_ACTION_PREV => ctrl.step_prev(
                            20,
                            Some(&subs_fn),
                            "nf_scroller",
                            Self::card_id,
                            move |m| ViewEvent::Core(NestedFeedMsg::Stream(tid, m)),
                        ),
                        _ => Task::none(),
                    };
                    self.pending_iced_tasks.lock().unwrap().push(task);
                }
                CorePluginOutcome::none()
            }
            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                match msg {
                    NestedFeedMsg::Stream(tid, smsg) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        let mut heights = vec![160.0f32; 20];
                        heights[0] = 680.0;
                        let (_, task) = ctrl.update(
                            smsg,
                            VirtualStreamUpdateParams::new("nf_scroller", &heights, &Self::card_id)
                                .with_body_id(&Self::body_id),
                            move |m| ViewEvent::Core(NestedFeedMsg::Stream(tid, m)),
                        );
                        self.pending_iced_tasks.lock().unwrap().push(task);
                        CorePluginOutcome::none()
                    }
                }
            }
        }

        impl PluginView<NestedFeedPlugin> for NestedFeedView {
            type ViewMessage = ();

            fn on_core_outcome(
                &mut self,
                core: &NestedFeedPlugin,
                _ctx: CoreUpdateContext,
                _state: PluginStateRef<'_, NestedFeedRoute, VirtualStreamController<SubPath>>,
                _scroll_intents: &[ScrollIntent],
            ) -> Task<ViewEvent<NestedFeedMsg>> {
                Task::batch(std::mem::take(&mut *core.pending_iced_tasks.lock().unwrap()))
            }

            fn view<'a>(
                &'a self,
                _core: &'a NestedFeedPlugin,
                tab_id: TabId,
                _route: &NestedFeedRoute,
                snap: PluginSnapshot<'a, NestedFeedRoute, VirtualStreamController<SubPath>>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<NestedFeedMsg>> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let mut cfg = VirtualStreamConfig::new("nf_scroller").focused(Some(ctrl.focused_idx()));
                cfg.width_mode = CardWidthMode::Expand;
                ctrl.view_cards_with_keys(
                    20,
                    cfg,
                    |i| 1000 + i as u64,
                    |i| UniversalCardSpec {
                        extra_children_height: if i == 0 { 480.0 } else { 0.0 },
                        ..UniversalCardSpec::default()
                    },
                    |i, width_len, _| {
                        let is_root_focused =
                            ctrl.stream.focused_idx == i && ctrl.stream.sub_focus.is_none();
                        let mut card = UniversalCard::new(i, &p)
                            .id(NestedFeedPlugin::card_id(i, None))
                            .body_id(NestedFeedPlugin::body_id(i, None))
                            .width(width_len)
                            .focused(is_root_focused)
                            .push_header_item(
                                iced::widget::text(format!("Root #{i}")).size(13).boxed(),
                            )
                            .body(
                                iced::widget::Space::new()
                                    .width(Length::Fill)
                                    .height(Length::Fixed(100.0))
                                    .boxed(),
                            );
                        for sub in NestedFeedPlugin::sub_paths_for(i) {
                            let is_sub_focused = ctrl.stream.focused_idx == i
                                && ctrl.stream.sub_focus.as_ref() == Some(&sub);
                            let sub_card = UniversalCard::new(1, &p)
                                .id(NestedFeedPlugin::card_id(i, Some(&sub)))
                                .compact(true)
                                .focused(is_sub_focused)
                                .push_header_item(
                                    iced::widget::text(format!("Child {:?}", sub))
                                        .size(11)
                                        .boxed(),
                                )
                                .body(
                                    iced::widget::Space::new()
                                        .width(Length::Fill)
                                        .height(Length::Fixed(210.0))
                                        .boxed(),
                                )
                                .into_element();
                            card = card.push_extra_child(sub_card);
                        }
                        card.into_element()
                    },
                    move |m| ViewEvent::Core(NestedFeedMsg::Stream(tab_id, m)),
                )
            }
        }

        let renderer =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
                .expect("tiny-skia renderer");
        let sandbox = TestSandbox::new("scry_iced_subkey_dfs_test");
        let profile =
            ShellProfile::sandboxed("scry-subkey-test", "SubKey Test", true, &sandbox);
        let router = ViewRouter::new()
            .with_plugin((
                NestedFeedPlugin {
                    pending_iced_tasks: std::sync::Mutex::new(Vec::new()),
                },
                NestedFeedView {
                    fallback: VirtualStreamController::new(),
                },
            ))
            .with_initial_typed_tab::<NestedFeedPlugin>("nestedfeed", None, &NestedFeedRoute);

        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));
        let win_id = shell.focused_window_id();
        let active_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("active tab");
        let win_size = Size::new(900.0, 420.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = iced::Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();

        let try_bounds = |shell: &mut BrowserShell,
                          tree: &mut Tree,
                          id: iced::widget::Id|
         -> Option<crate::scroll_ops::WidgetPlacement> {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = crate::scroll_ops::find_bounds(id);
            root.operate(
                tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                Outcome::Some(res) => res,
                _ => None,
            }
        };

        let pump = |shell: &mut BrowserShell, tree: &mut Tree| {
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
            drop(root);
            for m in bus {
                let _ = shell.update(m);
            }
        };

        pump(&mut shell, &mut ui_tree);

        // 1. Child [0, 2] starts below the 420px viewport; pressing 'j' twice focuses [0, 2] and resolves sub-card bounds!
        let sub2_id = NestedFeedPlugin::card_id(0, Some(&vec![0, 2]));
        let sub2_initial = try_bounds(&mut shell, &mut ui_tree, sub2_id.clone())
            .expect("sub2 initial bounds");
        assert!(
            sub2_initial.card_screen_bounds.y + sub2_initial.card_screen_bounds.height > 420.0,
            "Second nested child must initially extend below the 420px viewport"
        );

        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin_tabs::<NestedFeedPlugin>("nestedfeed")
                .and_then(|s| s.get(active_tid))
                .map(|c| (c.stream.focused_idx, c.stream.sub_focus.clone())),
            Some((0, Some(vec![0, 1])))
        );

        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        assert_eq!(
            shell
                .plugin_tabs::<NestedFeedPlugin>("nestedfeed")
                .and_then(|s| s.get(active_tid))
                .map(|c| (c.stream.focused_idx, c.stream.sub_focus.clone())),
            Some((0, Some(vec![0, 2])))
        );

        // Resolve sub-card bounds & scroll sub-card [0, 2] into view
        let sub2_pl = try_bounds(&mut shell, &mut ui_tree, sub2_id.clone());
        let sub2_delta = sub2_pl.as_ref().and_then(|pl| {
            crate::scroll_ops::compute_placement_scroll_delta(
                pl,
                crate::scroll_ops::ScrollAlignmentMode::FocusStep { is_down: true },
            )
        });
        assert!(
            sub2_delta.is_some_and(|dy| dy > 50.0),
            "Sub-card FocusStep must compute positive scroll delta to bring child [0, 2] into view, got {sub2_delta:?}"
        );
        let _ = shell.send_plugin_message::<NestedFeedPlugin>(
            "nestedfeed",
            NestedFeedMsg::Stream(
                active_tid,
                VirtualStreamMessage::BoundsResolved {
                    placement: sub2_pl,
                    mode: crate::scroll_ops::ScrollAlignmentMode::FocusStep { is_down: true },
                    clear_realign: true,
                },
            ),
        );
        if let Some(dy) = sub2_delta {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op("nf_scroller", AbsoluteOffset { x: 0.0, y: dy });
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            drop(root);
            pump(&mut shell, &mut ui_tree);
        }
        assert_eq!(
            shell
                .plugin_tabs::<NestedFeedPlugin>("nestedfeed")
                .and_then(|s| s.get(active_tid))
                .map(|c| (c.stream.focused_idx, c.stream.sub_focus.clone())),
            Some((0, Some(vec![0, 2]))),
            "Programmatic FocusStep scroll onto child [0, 2] must preserve sub_focus"
        );

        // 2. AlignBody (`nf_body_0`) measures ONLY the root card body (excluding nested children)!
        let outer_root_b = try_bounds(
            &mut shell,
            &mut ui_tree,
            NestedFeedPlugin::card_id(0, None),
        )
        .expect("outer root bounds");
        let body_only_b = try_bounds(
            &mut shell,
            &mut ui_tree,
            NestedFeedPlugin::body_id(0, None),
        )
        .expect("body_id bounds");
        assert!(
            outer_root_b.card_screen_bounds.height > body_only_b.card_screen_bounds.height + 350.0,
            "UniversalCard body_id ({:.1}px) must exclude nested extra_children included in outer card_id ({:.1}px)",
            body_only_b.card_screen_bounds.height,
            outer_root_b.card_screen_bounds.height
        );

        // 3. Mouse-wheel / page scroll down past Card 0 clamps focused_idx into viewport and clears sub_focus!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op("nf_scroller", AbsoluteOffset { x: 0.0, y: 1200.0 });
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
        }
        pump(&mut shell, &mut ui_tree);
        let (clamped_idx, clamped_sub, sy, vph, ch) = shell
            .plugin_tabs::<NestedFeedPlugin>("nestedfeed")
            .and_then(|s| s.get(active_tid))
            .map(|c| {
                (
                    c.stream.focused_idx,
                    c.stream.sub_focus.clone(),
                    c.stream.scroll_y,
                    c.stream.viewport_height,
                    c.stream.content_height,
                )
            })
            .expect("tab state after scroll");
        assert!(
            clamped_idx >= 2,
            "Scrolling 1200px down must clamp focused_idx into visible viewport, got idx={clamped_idx} (sy={sy}, vph={vph}, ch={ch})"
        );
        assert_eq!(
            clamped_sub, None,
            "Viewport focus clamping on scroll must automatically clear intra-card sub_focus"
        );
    }

    #[tokio::test]
    async fn test_phase2_align_body_stabilization_resolves_body_id_instead_of_tall_extra_children() {
        use scry_core::TestSandbox;
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::{Layout, Shell};
        use iced::widget::operation::scrollable::AbsoluteOffset;
        use iced::Length;
        use std::sync::{Arc, Mutex};

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct AlignBodyRoute;

        #[derive(Debug, Clone)]
        enum AlignBodyMsg {
            StartAlignBody(TabId, usize),
            Stream(TabId, VirtualStreamMessage<Vec<u64>>),
        }

        struct AlignBodyPlugin {
            resolved_ids: Arc<Mutex<Vec<iced::widget::Id>>>,
            pending_iced_tasks: std::sync::Mutex<Vec<Task<ViewEvent<AlignBodyMsg>>>>,
        }

        struct AlignBodyView {
            fallback: VirtualStreamController<Vec<u64>>,
        }

        impl AlignBodyPlugin {
            fn card_id(idx: usize, _sub: Option<&Vec<u64>>) -> iced::widget::Id {
                iced::widget::Id::from(format!("ab_card_{idx}"))
            }

            fn body_id(idx: usize, _sub: Option<&Vec<u64>>) -> iced::widget::Id {
                iced::widget::Id::from(format!("ab_body_{idx}"))
            }
        }

        impl PluginCore for AlignBodyPlugin {
            type Route = AlignBodyRoute;
            type Settings = ();
            type Message = AlignBodyMsg;
            type TabState = VirtualStreamController<Vec<u64>>;

            fn id(&self) -> &'static str {
                "alignbody"
            }

            fn name(&self) -> &'static str {
                "Align Body Stream"
            }

            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("alignbody://feed".to_string()),
                    default_title: "Align Body".to_string(),
                    icon: "📐".to_string(),
                    display_type: "Feed".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                (input == "alignbody://feed").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            title: "Align Body".to_string(),
                            route: AlignBodyRoute,
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                mut state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                match msg {
                    AlignBodyMsg::StartAlignBody(tid, idx) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        ctrl.stream.focused_idx = idx;
                        let log = Arc::clone(&self.resolved_ids);
                        let card_fn = move |i: usize, s: Option<&Vec<u64>>| {
                            let id = Self::card_id(i, s);
                            if let Ok(mut g) = log.lock() {
                                g.push(id.clone());
                            }
                            id
                        };
                        let log2 = Arc::clone(&self.resolved_ids);
                        let body_fn = move |i: usize, s: Option<&Vec<u64>>| {
                            let id = Self::body_id(i, s);
                            if let Ok(mut g) = log2.lock() {
                                g.push(id.clone());
                            }
                            id
                        };
                        let task = ctrl.scroll_to_target_with_body_id(
                            StreamScrollTarget::AlignBody {
                                index: idx,
                                sub_key: None,
                                align_top: false,
                            },
                            "ab_scroller",
                            card_fn,
                            body_fn,
                            move |m| ViewEvent::Core(AlignBodyMsg::Stream(tid, m)),
                        );
                        self.pending_iced_tasks.lock().unwrap().push(task);
                        CorePluginOutcome::none()
                    }
                    AlignBodyMsg::Stream(tid, smsg) => {
                        let is_priv = state.is_tab_private(tid);
                        let ctrl = state.tab_or_default(tid, is_priv);
                        let mut heights = vec![160.0f32; 100];
                        heights[50] = 810.0;
                        let log_card = Arc::clone(&self.resolved_ids);
                        let card_fn = |i: usize, s: Option<&Vec<u64>>| {
                            let id = Self::card_id(i, s);
                            if let Ok(mut g) = log_card.lock() {
                                g.push(id.clone());
                            }
                            id
                        };
                        let log_body = Arc::clone(&self.resolved_ids);
                        let body_fn = |i: usize, s: Option<&Vec<u64>>| {
                            let id = Self::body_id(i, s);
                            if let Ok(mut g) = log_body.lock() {
                                g.push(id.clone());
                            }
                            id
                        };
                        let (_, task) = ctrl.update(
                            smsg,
                            VirtualStreamUpdateParams::new("ab_scroller", &heights, &card_fn)
                                .with_body_id(&body_fn),
                            move |m| ViewEvent::Core(AlignBodyMsg::Stream(tid, m)),
                        );
                        self.pending_iced_tasks.lock().unwrap().push(task);
                        CorePluginOutcome::none()
                    }
                }
            }
        }

        impl PluginView<AlignBodyPlugin> for AlignBodyView {
            type ViewMessage = ();

            fn on_core_outcome(
                &mut self,
                core: &AlignBodyPlugin,
                _ctx: CoreUpdateContext,
                _state: PluginStateRef<'_, AlignBodyRoute, VirtualStreamController<Vec<u64>>>,
                _scroll_intents: &[ScrollIntent],
            ) -> Task<ViewEvent<AlignBodyMsg>> {
                Task::batch(std::mem::take(&mut *core.pending_iced_tasks.lock().unwrap()))
            }

            fn view<'a>(
                &'a self,
                _core: &'a AlignBodyPlugin,
                tab_id: TabId,
                _route: &AlignBodyRoute,
                snap: PluginSnapshot<'a, AlignBodyRoute, VirtualStreamController<Vec<u64>>>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<AlignBodyMsg>> {
                let p = ctx.palette;
                let ctrl = snap.tab(tab_id).unwrap_or(&self.fallback);
                let mut cfg =
                    VirtualStreamConfig::new("ab_scroller").focused(Some(ctrl.focused_idx()));
                cfg.width_mode = CardWidthMode::Expand;
                ctrl.view_cards_with_keys(
                    100,
                    cfg,
                    |i| 5000 + i as u64,
                    |i| UniversalCardSpec {
                        extra_children_height: if i == 50 { 650.0 } else { 0.0 },
                        ..UniversalCardSpec::default()
                    },
                    |i, width_len, _| {
                        let mut card = UniversalCard::new(i, &p)
                            .id(AlignBodyPlugin::card_id(i, None))
                            .body_id(AlignBodyPlugin::body_id(i, None))
                            .width(width_len)
                            .focused(ctrl.stream.focused_idx == i)
                            .push_header_item(
                                iced::widget::text(format!("Item #{i}")).size(13).boxed(),
                            )
                            .body(
                                iced::widget::Space::new()
                                    .width(Length::Fill)
                                    .height(Length::Fixed(100.0))
                                    .boxed(),
                            );
                        if i == 50 {
                            card = card.push_extra_child(
                                iced::widget::Space::new()
                                    .width(Length::Fill)
                                    .height(Length::Fixed(650.0))
                                    .boxed(),
                            );
                        }
                        card.into_element()
                    },
                    move |m| ViewEvent::Core(AlignBodyMsg::Stream(tab_id, m)),
                )
            }
        }

        let renderer =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
                .expect("tiny-skia renderer");
        let sandbox = TestSandbox::new("scry_iced_phase2_align_body_test");
        let profile =
            ShellProfile::sandboxed("scry-align-body-test", "AlignBody Test", true, &sandbox);
        let resolved_ids: Arc<Mutex<Vec<iced::widget::Id>>> = Arc::new(Mutex::new(Vec::new()));
        let router = ViewRouter::new()
            .with_plugin((
                AlignBodyPlugin {
                    resolved_ids: Arc::clone(&resolved_ids),
                    pending_iced_tasks: std::sync::Mutex::new(Vec::new()),
                },
                AlignBodyView {
                    fallback: VirtualStreamController::new(),
                },
            ))
            .with_initial_typed_tab::<AlignBodyPlugin>("alignbody", None, &AlignBodyRoute);

        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));
        let active_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("active tab");
        let win_size = Size::new(900.0, 420.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = iced::Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();

        let try_bounds = |shell: &mut BrowserShell,
                          tree: &mut Tree,
                          id: iced::widget::Id|
         -> Option<crate::scroll_ops::WidgetPlacement> {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = crate::scroll_ops::find_bounds(id);
            root.operate(
                tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                Outcome::Some(res) => res,
                _ => None,
            }
        };

        let pump = |shell: &mut BrowserShell, tree: &mut Tree| {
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
            drop(root);
            for m in bus {
                let _ = shell.update(m);
            }
        };

        pump(&mut shell, &mut ui_tree);

        // Phase 1: Start AlignBody { index: 50, align_top: false }
        let _ = shell.send_plugin_message::<AlignBodyPlugin>(
            "alignbody",
            AlignBodyMsg::StartAlignBody(active_tid, 50),
        );
        let phase1_id = resolved_ids
            .lock()
            .unwrap()
            .pop()
            .expect("Phase 1 must resolve an ID");
        assert_eq!(phase1_id, AlignBodyPlugin::body_id(50, None));

        // Phase 1 bounds resolution scrolls item 50's body toward bottom of viewport
        let phase1_pl = try_bounds(&mut shell, &mut ui_tree, phase1_id);
        let phase1_delta = phase1_pl
            .as_ref()
            .and_then(|pl| {
                crate::scroll_ops::compute_placement_scroll_delta(
                    pl,
                    crate::scroll_ops::ScrollAlignmentMode::AlignEdge { align_top: false },
                )
            })
            .expect("Phase 1 delta");
        let _ = shell.send_plugin_message::<AlignBodyPlugin>(
            "alignbody",
            AlignBodyMsg::Stream(
                active_tid,
                VirtualStreamMessage::BoundsResolved {
                    placement: phase1_pl,
                    mode: crate::scroll_ops::ScrollAlignmentMode::AlignEdge { align_top: false },
                    clear_realign: false,
                },
            ),
        );

        resolved_ids.lock().unwrap().clear();

        // Scroll scroller by Phase-1 delta (simulating layout shift by 40px) -> triggers Scrolled -> Phase 2!
        {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = scroll_by_offset_op(
                "ab_scroller",
                AbsoluteOffset {
                    x: 0.0,
                    y: phase1_delta - 40.0,
                },
            );
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
        }
        pump(&mut shell, &mut ui_tree);

        // Phase 2 MUST resolve body_id (NOT outer card_id which includes 650px extra_children)!
        let phase2_id = resolved_ids
            .lock()
            .unwrap()
            .pop()
            .expect("Phase 2 Scrolled must resolve a stabilization ID");
        assert_eq!(
            phase2_id,
            AlignBodyPlugin::body_id(50, None),
            "Phase 2 AlignBody stabilization must resolve resolve_body_id, not resolve_card_id"
        );

        let phase2_pl = try_bounds(&mut shell, &mut ui_tree, phase2_id).expect("Phase 2 placement");
        let phase2_delta = crate::scroll_ops::compute_placement_scroll_delta(
            &phase2_pl,
            crate::scroll_ops::ScrollAlignmentMode::AlignEdge { align_top: false },
        )
        .unwrap_or(0.0);
        assert!(
            phase2_delta.abs() < 120.0,
            "Phase 2 delta against body_id must only correct the 40px shift rather than overshooting +650px past extra_children, got {phase2_delta}"
        );
    }

    #[tokio::test]
    async fn test_unified_feed_stream_keybinds_badge_click_selectable_body_zoom_and_child_background() {
        use scry_core::{
            ContainerViewMode, DomainKeyCode, FeedItem, KeyPressInput, MediaExpansionMode,
            MediaKey, NavAction, ShellCommand, ShellTabKind, TabModifyOp, TestSandbox,
        };
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::{Layout, Shell};
        use iced::{Point, Rectangle};

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct FeedSrcRoute(String);

        struct FeedSrcPlugin {
            id: &'static str,
            badge: &'static str,
            thumb: Option<MediaKey>,
        }

        struct FeedSrcView;

        impl PluginCore for FeedSrcPlugin {
            type Route = FeedSrcRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id
            }

            fn name(&self) -> &'static str {
                self.id
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{}", self.id, r.0)),
                    default_title: format!("{} {}", self.id, r.0),
                    icon: self.badge.to_string(),
                    display_type: "FeedSrc".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let prefix = format!("{}://", self.id);
                input.strip_prefix(&prefix).map(|slug| {
                    (
                        NavAction::FocusOrOpen {
                            title: format!("{} {}", self.id, slug),
                            route: FeedSrcRoute(slug.to_string()),
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }

            fn feed_items(
                &self,
                tab_id: TabId,
                route: &Self::Route,
                _snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                vec![FeedItem {
                    id: format!("{}-1", self.id),
                    plugin_id: self.id.to_string(),
                    plugin_badge: self.badge.to_string(),
                    source_tab_id: tab_id,
                    source_label: format!("src-{}", route.0),
                    author: Some("Alice".to_string()),
                    title: Some(format!("Title {}", self.id)),
                    body_summary: format!("Read {}://linked-doc now", self.id),
                    timestamp_unix: if self.id == "alpha" { 2000 } else { 1000 },
                    timestamp_display: "now".to_string(),
                    thumbnail_path: self.thumb.clone(),
                    is_unread: false,
                    is_highlighted: false,
                    // Intentionally matches the ALREADY OPEN source_tab_id route!
                    target_url: format!("{}://{}", self.id, route.0),
                    ..Default::default()
                }]
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                CorePluginOutcome::none()
            }
        }

        impl PluginView<FeedSrcPlugin> for FeedSrcView {
            type ViewMessage = ();

            fn view<'a>(
                &'a self,
                core: &'a FeedSrcPlugin,
                _tab_id: TabId,
                _route: &FeedSrcRoute,
                _snap: PluginSnapshot<'a, FeedSrcRoute, ()>,
                _ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<()>> {
                iced::widget::text(core.id).boxed()
            }
        }

        let renderer =
            <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
                .await
                .expect("tiny-skia renderer");
        let sandbox = TestSandbox::new("scry_iced_unified_feed_completeness");
        let thumb_path = sandbox.path().join("uf_thumb.png");
        let mut img = image::RgbaImage::new(320, 240);
        for px in img.pixels_mut() {
            *px = image::Rgba([40, 120, 220, 255]);
        }
        img.save(&thumb_path).expect("save thumb png");

        let profile = ShellProfile::sandboxed("scry-uf-comp", "UF Comp", false, &sandbox);
        let router = ViewRouter::new()
            .with_plugin((
                FeedSrcPlugin {
                    id: "alpha",
                    badge: "🅰",
                    thumb: Some(MediaKey::disk(&thumb_path)),
                },
                FeedSrcView,
            ))
            .with_plugin((
                FeedSrcPlugin {
                    id: "beta",
                    badge: "🅱",
                    thumb: None,
                },
                FeedSrcView,
            ));

        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));
        let win_id = shell.focused_window_id();

        let container_id = shell
            .modify_focused_tab(TabModifyOp::AddContainer {
                parent_id: None,
                title: "Mixed Feed".to_string(),
                select: true,
            })
            .0
            .expect("container id");
        let alpha_route = FeedSrcRoute("home".to_string());
        let alpha_meta = shell
            .plugin::<FeedSrcPlugin>("alpha")
            .expect("alpha plugin")
            .route_meta(&alpha_route);
        let alpha_tid = shell
            .modify_focused_tab(TabModifyOp::AddTab {
                parent_id: Some(container_id),
                title: "alpha home".to_string(),
                kind: ShellTabKind::View(
                    PluginRoute::from_typed("alpha", alpha_meta, &alpha_route).expect("alpha route"),
                ),
                force_private: false,
                select: false,
            })
            .0
            .expect("alpha tid");
        let beta_route = FeedSrcRoute("main".to_string());
        let beta_meta = shell
            .plugin::<FeedSrcPlugin>("beta")
            .expect("beta plugin")
            .route_meta(&beta_route);
        let _beta_tid = shell
            .modify_focused_tab(TabModifyOp::AddTab {
                parent_id: Some(container_id),
                title: "beta main".to_string(),
                kind: ShellTabKind::View(
                    PluginRoute::from_typed("beta", beta_meta, &beta_route).expect("beta route"),
                ),
                force_private: false,
                select: false,
            })
            .0
            .expect("beta tid");
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
            container_id,
        )));
        let _ = shell.update(ShellMessage::DefaultView(
            DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::UnifiedFeed),
        ));

        // 1. Hydrated selectable_body pool is populated immediately on UnifiedFeed activation
        assert_eq!(shell.unified_feed_hydrated_body_count(container_id), Some(2));

        // 2. Hardcoded Ctrl+f override is gone: Ctrl+f does NOT open SearchBar unless configured in shell_keybinds;
        //    Ctrl+Shift+f DOES open SearchBar!
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl(),
            is_input_focused: false,
        });
        assert!(
            !shell.is_search_open(),
            "Ctrl+f must not open SearchBar when not bound in ShellSettings::shell_keybinds"
        );
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("f", DomainKeyCode::KeyF)
                .with_ctrl()
                .with_shift(),
            is_input_focused: true,
        });
        assert!(
            shell.is_search_open(),
            "Ctrl+Shift+f from ShellSettings::shell_keybinds must open SearchBar"
        );
        let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));

        // 3. ShellSettings::stream_keybinds customizes UnifiedFeed stream navigation & resets cleanly
        shell.settings_mut().set_stream_keybind("stream_next", "d");
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        assert_eq!(
            shell.unified_feed_focused_idx(container_id),
            Some(0),
            "Rebound 'j' must no longer advance UnifiedFeed focus"
        );
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("d", DomainKeyCode::KeyD),
            is_input_focused: false,
        });
        assert_eq!(
            shell.unified_feed_focused_idx(container_id),
            Some(1),
            "Custom stream_keybinds 'd' must advance UnifiedFeed focus"
        );
        shell.settings_mut().reset_all_stream_keybinds();
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("k", DomainKeyCode::KeyK),
            is_input_focused: false,
        });
        assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));

        // 4. STREAM_ACTION_ZOOM_MEDIA ('z') toggles 1:1 media zoom on focused UnifiedFeed item #0
        let alpha_item_key = FeedItem {
            id: "alpha-1".to_string(),
            plugin_id: "alpha".to_string(),
            plugin_badge: "🅰".to_string(),
            source_tab_id: alpha_tid,
            source_label: "src-home".to_string(),
            author: None,
            title: None,
            body_summary: String::new(),
            timestamp_unix: 2000,
            timestamp_display: String::new(),
            thumbnail_path: None,
            is_unread: false,
            is_highlighted: false,
            target_url: String::new(),
            ..Default::default()
        }
        .stable_u64_key();
        assert_eq!(
            shell.unified_feed_media_expansion_mode(container_id, alpha_item_key),
            Some(MediaExpansionMode::Thumbnail)
        );
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
            is_input_focused: false,
        });
        assert_eq!(
            shell.unified_feed_media_expansion_mode(container_id, alpha_item_key),
            Some(MediaExpansionMode::FullResolution),
            "'z' on UnifiedFeed item with thumbnail must toggle FullResolution media zoom"
        );
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
            is_input_focused: false,
        });
        assert_eq!(
            shell.unified_feed_media_expansion_mode(container_id, alpha_item_key),
            Some(MediaExpansionMode::Fit),
            "Second 'z' on UnifiedFeed item must toggle back to Fit"
        );

        // 5. Middle-clicking a UnifiedFeed item whose target_url ALREADY matches alpha_tid ('alpha://home')
        //    opens a NEW background child tab via CrossUrlMode::OpenChildBackground without stealing focus!
        let win_size = Size::new(960.0, 640.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = Rectangle::with_size(win_size);
        let mut ui_tree = Tree::empty();
        let locate = |shell: &mut BrowserShell,
                      tree: &mut Tree,
                      id: iced::widget::Id|
         -> Option<crate::scroll_ops::WidgetPlacement> {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = crate::scroll_ops::find_bounds(id);
            root.operate(
                tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                Outcome::Some(res) => res,
                _ => None,
            }
        };
        let send_click =
            |shell: &mut BrowserShell, tree: &mut Tree, pt: Point, btn: iced::mouse::Button| {
                for ev in [
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: pt }),
                    iced::Event::Mouse(iced::mouse::Event::ButtonPressed(btn)),
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(btn)),
                ] {
                    let mut root = shell.view();
                    tree.diff(&mut root);
                    root.layout(tree, &renderer, &limits);
                    let sz = tree.size;
                    let mut bus = Bus::new();
                    let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                    root.update(
                        tree,
                        &ev,
                        Layout::new(sz),
                        iced::mouse::Cursor::Available(pt),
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
            };

        let nodes_before = shell.focused_tree().expect("tree").nodes.len();
        let card0 = locate(&mut shell, &mut ui_tree, unified_feed_card_id(container_id, 0))
            .expect("card 0 mounted");
        send_click(
            &mut shell,
            &mut ui_tree,
            Point::new(
                card0.card_screen_bounds.x + 220.0,
                card0.card_screen_bounds.y + 18.0,
            ),
            iced::mouse::Button::Middle,
        );
        assert_eq!(
            shell.focused_tree().expect("tree").nodes.len(),
            nodes_before + 1,
            "Middle-clicking UnifiedFeed card must open a new background child tab via CrossUrlMode::OpenChildBackground even when target_url matches source_tab"
        );
        assert_eq!(
            shell.focused_tree().expect("tree").active_tab_id,
            Some(container_id),
            "CrossUrlMode::OpenChildBackground must not steal active focus from UnifiedFeed container"
        );

        // 6. Clicking the source badge pill ('🅰 src-home') focuses source_tab_id (alpha_tid)
        let badge0 = locate(
            &mut shell,
            &mut ui_tree,
            unified_feed_badge_id(container_id, 0),
        )
        .expect("badge 0 mounted");
        send_click(
            &mut shell,
            &mut ui_tree,
            Point::new(
                badge0.card_screen_bounds.x + badge0.card_screen_bounds.width * 0.5,
                badge0.card_screen_bounds.y + badge0.card_screen_bounds.height * 0.5,
            ),
            iced::mouse::Button::Left,
        );
        assert_eq!(
            shell.focused_tree().expect("tree").active_tab_id,
            Some(alpha_tid),
            "Clicking source badge pill in UnifiedFeed must focus source_tab_id"
        );
    }

    #[tokio::test]
    async fn test_browser_shell_progressive_direct_gpu_allocation_and_private_epoch_rejection() {
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::borrow::Cow;
        use std::io::Cursor;
        use std::time::Duration;

        let mut renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia headless renderer");

        let encode_png = |w: u32, h: u32, rgba: [u8; 4]| -> Vec<u8> {
            let img = RgbaImage::from_pixel(w, h, Rgba(rgba));
            let mut out = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                .expect("encode png");
            out
        };

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct ProgImgRoute {
            is_priv: bool,
        }
        struct ProgImgPlugin {
            pub_thumb: MediaKey,
            pub_full: MediaKey,
            priv_full: MediaKey,
        }
        struct ProgImgView;
        impl PluginCore for ProgImgPlugin {
            type Route = ProgImgRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();
            fn id(&self) -> &'static str {
                "progimg"
            }
            fn name(&self) -> &'static str {
                "ProgImg"
            }
            fn parse_url(
                &mut self,
                raw: &str,
                _active: Option<&Self::Route>,
                _priv: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                match raw.trim() {
                    "progimg://pub" => Some((
                        NavAction::FocusOrOpen {
                            title: "Public".to_string(),
                            route: ProgImgRoute { is_priv: false },
                            focus: true,
                        },
                        PluginTask::none(),
                    )),
                    "progimg://priv" => Some((
                        NavAction::FocusOrOpen {
                            title: "Private".to_string(),
                            route: ProgImgRoute { is_priv: true },
                            focus: true,
                        },
                        PluginTask::none(),
                    )),
                    _ => None,
                }
            }
            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(if r.is_priv {
                        "progimg://priv".to_string()
                    } else {
                        "progimg://pub".to_string()
                    }),
                    default_title: "ProgImg".to_string(),
                    icon: "🖼".to_string(),
                    display_type: "ProgImg".to_string(),
                }
            }
            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                CorePluginOutcome::none()
            }
        }
        impl PluginView<ProgImgPlugin> for ProgImgView {
            type ViewMessage = ();
            fn view<'a>(
                &'a self,
                core: &'a ProgImgPlugin,
                _tab_id: TabId,
                route: &ProgImgRoute,
                snap: PluginSnapshot<'a, ProgImgRoute, ()>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<()>> {
                let mut cm = CardMedia::for_item(1)
                    .expanded(true)
                    .view_context(&ctx)
                    .layout_bounds(600.0, 400.0);
                if route.is_priv {
                    cm = cm.full_media(core.priv_full.clone());
                } else {
                    cm = cm
                        .thumbnail(core.pub_thumb.clone())
                        .full_media(core.pub_full.clone());
                }
                let built = cm.build(snap.media, &ctx.palette);
                UniversalCard::new(0, &ctx.palette)
                    .push_header_item(iced::widget::text(Cow::Borrowed("Card")).size(13).boxed())
                    .card_media(built)
                    .into_element()
            }
        }

        let sandbox = TestSandbox::new("scry_iced_prog_direct_gpu_shell");
        let pub_thumb_path = sandbox.join("pub_thumb.png");
        let pub_full_path = sandbox.join("pub_full.png");
        std::fs::write(&pub_thumb_path, encode_png(100, 100, [200, 30, 30, 255]))
            .expect("write pub thumb");
        std::fs::write(&pub_full_path, encode_png(1600, 1200, [20, 200, 80, 255]))
            .expect("write pub full");
        let pub_thumb_key = MediaKey::from(pub_thumb_path.as_path());
        let pub_full_key = MediaKey::from(pub_full_path.as_path());
        let priv_full_key = MediaKey::ephemeral("priv_direct_gpu.png");

        let profile = ShellProfile::sandboxed("scry-prog-gpu", "Prog GPU", false, &sandbox);
        let make_router = || {
            ViewRouter::new().with_plugin((
                ProgImgPlugin {
                    pub_thumb: pub_thumb_key.clone(),
                    pub_full: pub_full_key.clone(),
                    priv_full: priv_full_key.clone(),
                },
                ProgImgView,
            ))
        };

        // BrowserShell::boot_daemon enables progressive media by default; BrowserShell::new defaults false
        let (daemon_shell, _) = BrowserShell::boot_daemon(profile.clone(), make_router(), None);
        assert!(daemon_shell.media_cache().is_progressive_async());
        drop(daemon_shell);

        let (mut shell, _) = BrowserShell::new(profile, make_router());
        assert!(!shell.media_cache().is_progressive_async());
        let subs_before = iced::advanced::subscription::into_recipes(shell.subscription()).len();
        shell.set_progressive_media(true);
        assert!(shell.media_cache().is_progressive_async());
        let subs_after = iced::advanced::subscription::into_recipes(shell.subscription()).len();
        assert_eq!(
            subs_after,
            subs_before + 1,
            "BrowserShell::subscription must attach MediaCache::completion_subscription when progressive media is enabled"
        );

        let _ = shell.apply_settings(|sc, _| {
            sc.set_image_scaling_mode(ImageScalingMode::DirectGpu);
            SettingsOutcome::none()
        });
        let main_wid = shell.focused_window_id().expect("main window id");
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "progimg://pub".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));

        let render_win = |shell: &BrowserShell, wid: iced::window::Id, renderer: &mut iced::Renderer| {
            let mut root = shell.view_window(wid);
            let mut tree = Tree::empty();
            tree.diff(&mut root);
            root.layout(
                &mut tree,
                renderer,
                &layout::Limits::new(Size::ZERO, Size::new(960.0, 640.0)),
            );
            let vp = iced::Rectangle::with_size(Size::new(960.0, 640.0));
            <iced::Renderer as iced::advanced::Renderer>::reset(renderer, vp);
            root.draw(
                &tree,
                renderer,
                &iced::Theme::Dark,
                &iced::advanced::renderer::Style {
                    text_color: iced::Color::WHITE,
                },
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &vp,
            );
            let _ = renderer.screenshot(Size::new(960, 640), 1.0, iced::Color::BLACK);
        };

        // Frame 1 on public DirectGpu tab: returns immediately without blocking or populating direct_gpu_handles
        render_win(&shell, main_wid, &mut renderer);
        assert!(!shell.media_cache().has_cached_direct_gpu_handle(&pub_full_key));

        // Wait for background worker decode -> pending_gpu_allocations populated -> simulate DirectGpuAllocated
        assert!(shell.media_cache().wait_for_background_idle(Duration::from_secs(5)));
        let pending = shell.media_cache().drain_pending_gpu_allocations();
        assert_eq!(pending.len(), 1);
        let (p_key, p_epoch, p_handle) = pending.into_iter().next().expect("pending gpu alloc");
        assert_eq!(p_key, pub_full_key);
        let _ = shell.update(ShellMessage::DirectGpuAllocated {
            key: p_key,
            epoch: p_epoch,
            handle: p_handle,
            result: Err(iced::advanced::image::Error::Unsupported),
        });
        assert!(shell.media_cache().has_cached_direct_gpu_handle(&pub_full_key));

        // PrivateWindow: stale DirectGpuAllocated arriving AFTER PrivateWindow closes is rejected!
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
        let priv_wid = shell.focused_window_id().expect("priv window id");
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "progimg://priv".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        shell
            .media_cache()
            .store_private_bytes(&priv_full_key, encode_png(1400, 1000, [180, 20, 160, 255]));

        render_win(&shell, priv_wid, &mut renderer);
        assert!(shell.media_cache().wait_for_background_idle(Duration::from_secs(5)));
        let priv_pending = shell.media_cache().drain_pending_gpu_allocations();
        assert_eq!(priv_pending.len(), 1);
        let (priv_k, stale_epoch, priv_h) =
            priv_pending.into_iter().next().expect("priv pending alloc");

        // Close PrivateWindow BEFORE DirectGpuAllocated arrives!
        let _ = shell.update(ShellMessage::WindowClosed(priv_wid));
        assert!(!shell.media_cache().has_private_bytes(&priv_full_key));

        // Deliver late in-flight DirectGpuAllocated -> must be dropped by epoch guard!
        let _ = shell.update(ShellMessage::DirectGpuAllocated {
            key: priv_k,
            epoch: stale_epoch,
            handle: priv_h,
            result: Err(iced::advanced::image::Error::Unsupported),
        });
        assert!(!shell.media_cache().has_cached_direct_gpu_handle(&priv_full_key));
        assert!(!shell.media_cache().has_cached_full_media(&priv_full_key));
    }

    #[tokio::test]
    async fn test_plugin_view_incremental_porting_fallbacks_and_placeholder() {
        use scry_runtime::{
            PluginCore, PluginOutcome as CoreOutcome, PluginScreenshotRequest, PluginTask,
            PluginUpdateContext as CoreCtx,
        };

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        enum MockRoute {
            Thread(u64),
            Catalog,
        }

        #[derive(Debug, Clone)]
        enum MockMsg {
            TakeShot,
            ShotResult(Result<(u32, u32), String>),
            OpenPanel,
        }

        #[derive(Default)]
        struct MockCore {
            last_shot: Option<Result<(u32, u32), String>>,
        }

        impl PluginCore for MockCore {
            type Route = MockRoute;
            type Settings = ();
            type Message = MockMsg;
            type TabState = String;

            fn id(&self) -> &'static str {
                "inc"
            }

            fn name(&self) -> &'static str {
                "Incremental Port"
            }

            fn supports_custom_container(&self) -> bool {
                true
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                match route {
                    MockRoute::Thread(no) => PluginRouteMeta {
                        canonical_uri: Some(format!("inc://thread/{no}")),
                        default_title: format!("Thread #{no}"),
                        icon: "🧵".to_string(),
                        display_type: "Thread".to_string(),
                    },
                    MockRoute::Catalog => PluginRouteMeta {
                        canonical_uri: Some("inc://catalog".to_string()),
                        default_title: "Catalog".to_string(),
                        icon: "🗂".to_string(),
                        display_type: "Catalog".to_string(),
                    },
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                if input == "inc://catalog" {
                    return Some((
                        NavAction::FocusOrOpen {
                            route: MockRoute::Catalog,
                            title: "Catalog".to_string(),
                            focus: true,
                        },
                        PluginTask::none(),
                    ));
                }
                let no: u64 = input.strip_prefix("inc://thread/")?.parse().ok()?;
                Some((
                    NavAction::FocusOrOpen {
                        route: MockRoute::Thread(no),
                        title: format!("Thread #{no}"),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn update(
                &mut self,
                ctx: CoreCtx,
                _state: scry_runtime::PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CoreOutcome<Self::Route, Self::Message> {
                match msg {
                    MockMsg::TakeShot => CoreOutcome::none().with_screenshot_request(
                        PluginScreenshotRequest::new(ctx.active_tab, 123u64, |res| {
                            MockMsg::ShotResult(res.map(|s| (s.width, s.height)))
                        }),
                    ),
                    MockMsg::ShotResult(res) => {
                        self.last_shot = Some(res);
                        CoreOutcome::none()
                    }
                    MockMsg::OpenPanel => CoreOutcome::none().with_panel_action(
                        PluginPanelAction::Open {
                            panel_key: "reply".to_string(),
                            pin_to_tab: None,
                        },
                    ),
                }
            }
        }

        // Minimal view implementing ONLY `view` (for Thread) + `unimplemented_route_placeholder` for Catalog,
        // relying on default fallbacks for `view_container`, `view_panel`, `render_screenshot`, and `visual_subscription`,
        // while tracking cache lifecycle hooks!
        #[derive(Default)]
        struct MinimalThreadOnlyView;

        impl PluginView<MockCore> for MinimalThreadOnlyView {
            type ViewMessage = ();

            fn view<'a>(
                &'a self,
                core: &'a MockCore,
                _tab_id: TabId,
                route: &MockRoute,
                _snap: PluginSnapshot<'a, MockRoute, String>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<MockMsg, ()>> {
                match route {
                    MockRoute::Thread(no) => iced::widget::text(format!("Ported Thread #{no}"))
                        .color(ctx.palette.text_primary)
                        .boxed(),
                    MockRoute::Catalog => {
                        unimplemented_route_placeholder(&core.route_meta(route), &ctx.palette)
                    }
                }
            }
        }

        #[derive(Default)]
        struct CacheTrackingView {
            closed_tabs: Vec<TabId>,
            reset_tabs: Vec<TabId>,
            private_purged: usize,
        }

        impl PluginView<MockCore> for CacheTrackingView {
            type ViewMessage = ();

            fn view<'a>(
                &'a self,
                core: &'a MockCore,
                _tab_id: TabId,
                route: &MockRoute,
                _snap: PluginSnapshot<'a, MockRoute, String>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<MockMsg, ()>> {
                unimplemented_route_placeholder(&core.route_meta(route), &ctx.palette)
            }

            fn on_tab_closed(&mut self, tab_id: TabId) {
                self.closed_tabs.push(tab_id);
            }

            fn on_tab_reset(&mut self, tab_id: TabId) {
                self.reset_tabs.push(tab_id);
            }

            fn on_all_private_closed(&mut self) {
                self.private_purged += 1;
            }
        }

        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        let sandbox = TestSandbox::new("plugin_view_fallbacks");
        let profile = ShellProfile::sandboxed("inc-test", "Inc Test", false, &sandbox);
        let router = ViewRouter::new()
            .with_core_and_view(MockCore::default(), MinimalThreadOnlyView)
            .with_initial_typed_tab::<MockCore>("inc", None, &MockRoute::Thread(100));
        let (mut shell, _) = BrowserShell::new(profile, router);

        // Render ported Thread route and unported Catalog placeholder without panicking
        {
            let mut el1 = shell.view();
            let mut tree1 = Tree::empty();
            tree1.diff(&mut el1);
            el1.layout(
                &mut tree1,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(960.0, 700.0)),
            );
        }

        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "inc://catalog".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        let _ = shell.send_plugin_message::<MockCore>("inc", MockMsg::OpenPanel);
        let _ = shell.send_plugin_message::<MockCore>("inc", MockMsg::TakeShot);
        assert!(
            shell
                .plugin::<MockCore>("inc")
                .and_then(|c| c.last_shot.as_ref())
                .is_some_and(|r| r.as_ref().is_err_and(|e| e.contains("not implemented"))),
            "Default render_screenshot fallback must return clear capability diagnostic"
        );

        let mut el2 = shell.view();
        let mut tree2 = Tree::empty();
        tree2.diff(&mut el2);
        el2.layout(
            &mut tree2,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(960.0, 700.0)),
        );

        // Verify cache cleanup hooks on CacheTrackingView
        let sandbox2 = TestSandbox::new("plugin_view_cache_hooks");
        let profile2 = ShellProfile::sandboxed("inc-hooks", "Inc Hooks", false, &sandbox2);
        let router2 = ViewRouter::new()
            .with_core_and_view(MockCore::default(), CacheTrackingView::default())
            .with_initial_typed_tab::<MockCore>("inc", None, &MockRoute::Thread(1));
        let (mut shell2, _) = BrowserShell::new(profile2, router2);
        let t1 = shell2
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("t1");
        let cat_route = shell2
            .router()
            .encode_route::<MockCore>("inc", &MockRoute::Catalog)
            .expect("encode catalog");
        let _ = shell2.modify_focused_tab(TabModifyOp::UpdateRouteInPlace {
            tab_id: t1,
            title: Some("Catalog".to_string()),
            kind: ShellTabKind::View(cat_route),
            record_history: true,
        });
        assert_eq!(
            shell2
                .router()
                .plugin_view::<CacheTrackingView>("inc")
                .expect("view")
                .reset_tabs,
            vec![t1]
        );
        let _ = shell2.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
        let priv_wid = shell2.focused_window_id().expect("priv wid");
        let _ = shell2.update(ShellMessage::WindowClosed(priv_wid));
        assert_eq!(
            shell2
                .router()
                .plugin_view::<CacheTrackingView>("inc")
                .expect("view")
                .private_purged,
            1
        );
    }

    #[tokio::test]
    async fn test_declarative_settings_section_spec_iced_render_textarea_sync_and_sandboxed_picker()
     {
        use scry_runtime::{
            FileDialogRequest, PluginCore, PluginOutcome as CoreOutcome, PluginTask,
            PluginUpdateContext as CoreCtx, SettingsBadgeSpec, SettingsButtonSpec,
            SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec, SettingsInlineInput,
            SettingsInputField, SettingsPathRowData, SettingsSectionSpec, SettingsTone,
        };
        use std::path::PathBuf;

        #[derive(Debug, Clone)]
        enum SpecMsg {
            ToggleFlag(bool),
            StepVal(String),
            EditFilter(String),
            ClearFilters,
            PickedDir(Option<PathBuf>),
            SetPath(String),
            Noop,
        }

        #[derive(Default)]
        struct SpecCore {
            flag: bool,
            filter_rules: String,
            picked_dirs: Vec<Option<PathBuf>>,
        }

        impl PluginCore for SpecCore {
            type Route = String;
            type Settings = ();
            type Message = SpecMsg;
            type TabState = ();

            fn id(&self) -> &'static str {
                "spec_plug"
            }

            fn name(&self) -> &'static str {
                "Spec Plugin"
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("spec://{r}")),
                    default_title: r.clone(),
                    icon: "🧪".to_string(),
                    display_type: "Spec".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                _input: &str,
                _active: Option<&Self::Route>,
                _priv: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                None
            }

            fn settings_sections(&self) -> Vec<PluginSettingsSection> {
                vec![PluginSettingsSection {
                    id: "main".to_string(),
                    label: "Main".to_string(),
                }]
            }

            fn settings_section_spec(&self, _sec: &str) -> SettingsSectionSpec<Self::Message> {
                SettingsSectionSpec::new(vec![SettingsCardSpec::new(
                    "Declarative Controls",
                    vec![
                        SettingsControlSpec::toggle(
                            "Enable Feature",
                            Some("Desc".to_string()),
                            self.flag,
                            SpecMsg::ToggleFlag,
                        ),
                        SettingsControlSpec::Stepper {
                            label: "Width".to_string(),
                            description: None,
                            value_display: "760px".to_string(),
                            inline_input: Some(SettingsInlineInput::new(
                                "760",
                                "760",
                                60.0,
                                SpecMsg::StepVal,
                            )),
                            decrement_label: "−40px".to_string(),
                            on_decrement: Some(SpecMsg::Noop),
                            increment_label: "+40px".to_string(),
                            on_increment: Some(SpecMsg::Noop),
                            extra_chips: vec![SettingsButtonSpec::chip("0", SpecMsg::Noop)],
                            reset: Some(SettingsButtonSpec::chip("Reset", SpecMsg::Noop)),
                        },
                        SettingsControlSpec::InputRow {
                            fields: vec![
                                SettingsInputField::new("tok", "Token", SpecMsg::StepVal)
                                    .with_label("Token"),
                                SettingsInputField::new("1234", "PIN", SpecMsg::StepVal)
                                    .with_label("PIN")
                                    .password(true),
                            ],
                            trailing_buttons: vec![SettingsButtonSpec::primary(
                                "Login",
                                SpecMsg::Noop,
                            )],
                        },
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Category".to_string()),
                            description: None,
                            options: vec![
                                SettingsChoiceOption::new("name", "Name", true, SpecMsg::Noop)
                                    .with_badge("2"),
                                SettingsChoiceOption::new(
                                    "comment",
                                    "Comment",
                                    false,
                                    SpecMsg::Noop,
                                ),
                            ],
                            trailing_badges: vec![SettingsBadgeSpec::muted("2 active")],
                            reset: Some(SettingsButtonSpec::chip("Clear", SpecMsg::ClearFilters)),
                        },
                        SettingsControlSpec::PathRow(
                            SettingsPathRowData::new(
                                "Data Dir",
                                "/data",
                                "/data",
                                "/data",
                                SpecMsg::SetPath,
                            )
                            .with_browse_dialog(FileDialogRequest::pick_directory(
                                "Choose Data Dir",
                                None,
                                SpecMsg::PickedDir,
                            )),
                        ),
                        SettingsControlSpec::TextArea {
                            id: "filter_rules".to_string(),
                            label: Some("Filter Rules".to_string()),
                            description: Some("Regex rules".to_string()),
                            summary_badge: Some("1 rule".to_string()),
                            value: self.filter_rules.clone(),
                            placeholder: "/spam/i".to_string(),
                            min_height: 180.0,
                            on_change: std::sync::Arc::new(SpecMsg::EditFilter),
                            header_reset: Some(SettingsButtonSpec::chip(
                                "Clear",
                                SpecMsg::ClearFilters,
                            )),
                            footer_caption: Some("# comment".to_string()),
                        },
                        SettingsControlSpec::StatusBadges {
                            badges: vec![SettingsBadgeSpec::new("Ready", SettingsTone::Success)],
                        },
                        SettingsControlSpec::InfoCallout {
                            id: None,
                            text: "Preview filename.png".to_string(),
                            tone: SettingsTone::Info,
                            trailing_button: None,
                        },
                        SettingsControlSpec::ButtonRow {
                            label: None,
                            description: None,
                            buttons: vec![SettingsButtonSpec::danger("Clear", SpecMsg::Noop)],
                        },
                    ],
                )])
            }

            fn update(
                &mut self,
                _ctx: CoreCtx,
                _state: scry_runtime::PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CoreOutcome<Self::Route, Self::Message> {
                match msg {
                    SpecMsg::ToggleFlag(v) => self.flag = v,
                    SpecMsg::EditFilter(s) => self.filter_rules = s,
                    SpecMsg::ClearFilters => self.filter_rules.clear(),
                    SpecMsg::PickedDir(p) => self.picked_dirs.push(p),
                    SpecMsg::StepVal(s) | SpecMsg::SetPath(s) => {
                        let _ = s.len();
                    }
                    SpecMsg::Noop => {}
                }
                CoreOutcome::none()
            }
        }

        struct EmptyView;
        impl PluginView<SpecCore> for EmptyView {
            type ViewMessage = ();
            fn view<'a>(
                &'a self,
                core: &'a SpecCore,
                _tab_id: TabId,
                route: &String,
                _snap: PluginSnapshot<'a, String, ()>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<SpecMsg, ()>> {
                unimplemented_route_placeholder(&core.route_meta(route), &ctx.palette)
            }
        }

        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        let sandbox = TestSandbox::new("spec_iced_settings");
        let profile = ShellProfile::sandboxed("spec-iced", "Spec Iced", false, &sandbox);
        let router = ViewRouter::new().with_core_and_view(
            SpecCore {
                flag: false,
                filter_rules: "/init/i".to_string(),
                picked_dirs: Vec::new(),
            },
            EmptyView,
        );
        let (mut shell, _) = BrowserShell::new(profile, router);

        // 1. Render SettingsWindow (`spec_plug:main`) and inline `scry://settings/spec_plug:main`
        let _ = shell.open_settings(Some("spec_plug:main"));
        let settings_wid = shell.settings_window_id().expect("settings wid");
        {
            let mut win_el = shell.view_window(settings_wid);
            let mut win_tree = Tree::empty();
            win_tree.diff(&mut win_el);
            win_el.layout(
                &mut win_tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
            );
        }

        let _ = shell.open_settings_tab(Some("spec_plug:main"));
        {
            let mut tab_el = shell.view();
            let mut tab_tree = Tree::empty();
            tab_tree.diff(&mut tab_el);
            tab_el.layout(
                &mut tab_tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
            );
        }

        // 2. Perform text_editor edits on "filter_rules" TextArea: updates SpecCore::filter_rules without losing cursor
        let _ = shell.perform_plugin_settings_text_area_action(
            "spec_plug",
            "filter_rules",
            iced::widget::text_editor::Action::Move(iced::widget::text_editor::Motion::DocumentEnd),
        );
        let _ = shell.perform_plugin_settings_text_area_action(
            "spec_plug",
            "filter_rules",
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Enter),
        );
        let _ = shell.perform_plugin_settings_text_area_action(
            "spec_plug",
            "filter_rules",
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
                std::sync::Arc::new("/second/i".to_string()),
            )),
        );
        assert_eq!(
            shell
                .plugin::<SpecCore>("spec_plug")
                .expect("spec_plug")
                .filter_rules,
            "/init/i\n/second/i"
        );

        // Programmatic clear re-syncs internal text_editor::Content
        let _ = shell.send_plugin_message::<SpecCore>("spec_plug", SpecMsg::ClearFilters);
        assert_eq!(
            shell
                .router()
                .plugin_settings_text_area_text("spec_plug", "filter_rules")
                .as_deref(),
            Some("")
        );

        // 3. Sandboxed PathRow Browse… triggers FileDialogRequest and resolves immediately to None
        let _ = shell.trigger_plugin_settings_path_browse("spec_plug", "main", "Data Dir");
        assert_eq!(
            shell
                .plugin::<SpecCore>("spec_plug")
                .expect("spec_plug")
                .picked_dirs,
            vec![None]
        );
    }

    #[test]
    fn test_view_plugin_is_clean_core_and_view_pair_with_zero_legacy_shim() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let plugin_src = std::fs::read_to_string(manifest_dir.join("src/plugin.rs"))
            .expect("read scry-iced/src/plugin.rs");
        let router_src = std::fs::read_to_string(manifest_dir.join("src/router.rs"))
            .expect("read scry-iced/src/router.rs");
        let settings_ctrl_src =
            std::fs::read_to_string(manifest_dir.join("src/settings_controller.rs"))
                .expect("read scry-iced/src/settings_controller.rs");

        assert!(
            !plugin_src.contains("pub trait ViewPlugin"),
            "Legacy monolithic `pub trait ViewPlugin` must be contracted"
        );
        assert!(
            !router_src.contains("from_legacy") && !router_src.contains("struct PluginWrapper"),
            "Legacy `from_legacy` / `PluginWrapper` scaffolding must be removed from ViewRouter"
        );
        assert!(
            !router_src.contains("HeadlessTaskSink")
                && !router_src.contains("rebind_profile")
                && !router_src.contains("fn reconcile(")
                && !router_src.contains("fn dispatch_event(")
                && !router_src.contains("fn dispatch_input(")
                && !router_src.contains("fn update_plugin("),
            "Legacy pre-ShellCore standalone ViewRouter mutation/rebind shims and HeadlessTaskSink must be deleted"
        );
        assert!(
            !settings_ctrl_src.contains("IcedSettingsViewRouter")
                && !settings_ctrl_src.contains("fn rebind_plugins(")
                && !settings_ctrl_src.contains("impl SettingsPluginHost for ViewRouter {"),
            "Legacy SettingsControllerIcedExt::rebind_plugins, IcedSettingsViewRouter, and SettingsPluginHost for ViewRouter shims must be deleted"
        );

        #[derive(Default)]
        struct CleanCore;
        impl PluginCore for CleanCore {
            type Route = String;
            type Settings = ();
            type Message = ();
            type TabState = u32;

            fn id(&self) -> &'static str {
                "clean"
            }

            fn name(&self) -> &'static str {
                "Clean Pair"
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("clean://{route}")),
                    default_title: format!("Clean: {route}"),
                    icon: "✨".to_string(),
                    display_type: "Clean".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let slug = input.strip_prefix("clean://")?;
                Some((
                    NavAction::FocusOrOpen {
                        route: slug.to_string(),
                        title: format!("Clean: {slug}"),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                if let Some(tid) = state.topology.active_tab {
                    *state.tabs.entry_or_default(tid, false) += 1;
                }
                CorePluginOutcome::none()
            }
        }

        struct CleanView;
        impl PluginView<CleanCore> for CleanView {
            type ViewMessage = ();

            fn view<'a>(
                &'a self,
                core: &'a CleanCore,
                _tab_id: TabId,
                route: &String,
                _snap: PluginSnapshot<'a, String, u32>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<()>> {
                unimplemented_route_placeholder(&core.route_meta(route), &ctx.palette)
            }
        }

        let sandbox = TestSandbox::new("clean_view_plugin_pair");
        let profile = ShellProfile::sandboxed("clean-app", "Clean App", false, &sandbox);
        let router = ViewRouter::new()
            .with_plugin(ViewPlugin::new(CleanCore, CleanView))
            .with_initial_typed_tab::<CleanCore>("clean", None, &"home".to_string());
        let (mut shell, _) = BrowserShell::new(profile, router);
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("initial clean tab");
        let _ = shell.send_plugin_message::<CleanCore>("clean", ());
        assert_eq!(
            shell
                .plugin_tabs::<CleanCore>("clean")
                .and_then(|s| s.get(tid))
                .copied(),
            Some(1)
        );
    }

    #[test]
    fn test_clipboard_read_production_no_short_circuit_and_text_or_image_fallback() {
        use std::sync::Arc;

        #[derive(Debug, Clone)]
        enum ClipMsg {
            WriteText(String),
            WriteRgba(u32, u32, Vec<u8>),
            Read(ClipboardReadKind),
            Delivered(ClipboardReadData),
        }

        #[derive(Default)]
        struct ClipCore {
            delivered: Option<ClipboardReadData>,
        }

        impl PluginCore for ClipCore {
            type Route = String;
            type Settings = ();
            type Message = ClipMsg;
            type TabState = ();

            fn id(&self) -> &'static str {
                "clip"
            }

            fn name(&self) -> &'static str {
                "Clip"
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("clip://{route}")),
                    default_title: route.clone(),
                    icon: "📋".to_string(),
                    display_type: "Clip".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let slug = input.strip_prefix("clip://")?;
                Some((
                    NavAction::FocusOrOpen {
                        route: slug.to_string(),
                        title: slug.to_string(),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                match msg {
                    ClipMsg::WriteText(s) => {
                        CorePluginOutcome::none().with_clipboard(ClipboardPayload::Text(s))
                    }
                    ClipMsg::WriteRgba(w, h, rgba) => CorePluginOutcome::none().with_clipboard(
                        ClipboardPayload::RgbaImage {
                            width: w,
                            height: h,
                            rgba: Arc::new(rgba),
                        },
                    ),
                    ClipMsg::Read(kind) => CorePluginOutcome::none()
                        .with_clipboard_read(ClipboardReadRequest::new(kind, ClipMsg::Delivered)),
                    ClipMsg::Delivered(data) => {
                        self.delivered = Some(data);
                        CorePluginOutcome::none()
                    }
                }
            }
        }

        struct ClipView;
        impl PluginView<ClipCore> for ClipView {
            type ViewMessage = ();

            fn view<'a>(
                &'a self,
                core: &'a ClipCore,
                _tab_id: TabId,
                route: &String,
                _snap: PluginSnapshot<'a, String, ()>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<ClipMsg>> {
                unimplemented_route_placeholder(&core.route_meta(route), &ctx.palette)
            }
        }

        // 1. Production (`!is_sandboxed`, rooted safely in TestSandbox) MUST NOT short-circuit to
        //    stale `last_clipboard_content` — it must schedule a real OS clipboard Task!
        let prod_sandbox = TestSandbox::new("clip_prod_no_short_circuit");
        let prod_profile = ShellProfile::multi_plugin("clip-prod", "Clip Prod")
            .with_profile_dir(&prod_sandbox)
            .with_ipc_enabled(false);
        assert!(!prod_profile.is_sandboxed);
        let prod_router = ViewRouter::new()
            .with_plugin(ViewPlugin::new(ClipCore::default(), ClipView))
            .with_initial_typed_tab::<ClipCore>("clip", None, &"main".to_string());
        let (mut prod_shell, _) = BrowserShell::new(prod_profile, prod_router);
        let _ = prod_shell.send_plugin_message::<ClipCore>(
            "clip",
            ClipMsg::WriteText("stale in-app copy".to_string()),
        );
        assert!(prod_shell.last_clipboard_content().is_some());

        let read_task = prod_shell
            .send_plugin_message::<ClipCore>("clip", ClipMsg::Read(ClipboardReadKind::TextOrImage));
        assert!(
            prod_shell
                .plugin::<ClipCore>("clip")
                .expect("clip")
                .delivered
                .is_none(),
            "Non-sandboxed production shell must NOT short-circuit ClipboardReadRequest via last_clipboard_content"
        );
        assert!(
            read_task.units() > 0,
            "Non-sandboxed production shell must return an async OS clipboard read Task"
        );

        // 2. Sandboxed (`is_sandboxed == true`) resolves synchronously from `last_clipboard_content`
        let sb_sandbox = TestSandbox::new("clip_sandboxed_cached");
        let sb_profile = ShellProfile::sandboxed("clip-sb", "Clip SB", false, &sb_sandbox);
        assert!(sb_profile.is_sandboxed);
        let sb_router = ViewRouter::new()
            .with_plugin(ViewPlugin::new(ClipCore::default(), ClipView))
            .with_initial_typed_tab::<ClipCore>("clip", None, &"main".to_string());
        let (mut sb_shell, _) = BrowserShell::new(sb_profile, sb_router);
        let _ = sb_shell
            .send_plugin_message::<ClipCore>("clip", ClipMsg::WriteText("sandbox text".to_string()));
        let _ = sb_shell
            .send_plugin_message::<ClipCore>("clip", ClipMsg::Read(ClipboardReadKind::TextOrImage));
        assert_eq!(
            sb_shell
                .plugin::<ClipCore>("clip")
                .and_then(|c| c.delivered.clone()),
            Some(ClipboardReadData {
                text: Some("sandbox text".to_string()),
                image_png: None,
            })
        );

        // Sandboxed image write + TextOrImage read delivers valid PNG bytes
        let rgba_2x2 = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let _ =
            sb_shell.send_plugin_message::<ClipCore>("clip", ClipMsg::WriteRgba(2, 2, rgba_2x2));
        let _ = sb_shell
            .send_plugin_message::<ClipCore>("clip", ClipMsg::Read(ClipboardReadKind::TextOrImage));
        let img_data = sb_shell
            .plugin::<ClipCore>("clip")
            .and_then(|c| c.delivered.clone())
            .expect("delivered image");
        assert!(img_data.text.is_none());
        let decoded = image::load_from_memory(&img_data.image_png.expect("png bytes"))
            .expect("decode png")
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 2));

        // 3. `ClipboardReadKind::TextOrImage` two-step Text -> Image fallback:
        //    - Non-empty Text delivers immediately without invoking image fallback
        let non_empty_txt = crate::shell::resolve_clipboard_text_or_fallback(
            Some(Arc::new(iced::clipboard::Content::Text(
                "os text".to_string(),
            ))),
            || panic!("must not fall back to image when non-empty text is present"),
            |d| d,
        );
        assert_eq!(non_empty_txt.text.as_deref(), Some("os text"));
        assert!(non_empty_txt.image_png.is_none());

        //    - `None` or empty Text (`Some("")`) falls back to reading `Kind::Image` and encoding RGBA -> PNG
        let iced_img = crate::plugin::clipboard_payload_to_iced(ClipboardPayload::RgbaImage {
            width: 2,
            height: 2,
            rgba: Arc::new(vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 1, 2, 3, 255]),
        })
        .expect("iced clipboard image");
        for empty_case in [
            None,
            Some(Arc::new(iced::clipboard::Content::Text(String::new()))),
        ] {
            let fallback_out = crate::shell::resolve_clipboard_text_or_fallback(
                empty_case,
                || crate::shell::clipboard_content_to_read_data(&iced_img),
                |_| panic!("must not deliver empty text as primary payload"),
            );
            assert!(fallback_out.text.is_none());
            let png = fallback_out.image_png.expect("encoded fallback png");
            let img = image::load_from_memory(&png).expect("valid png").to_rgba8();
            assert_eq!(img.dimensions(), (2, 2));
            assert_eq!(img.get_pixel(0, 0).0, [10, 20, 30, 255]);
        }
    }

    #[tokio::test]
    async fn test_smooth_scrolling_disabled_by_default_settings_ui_and_wheel_physics() {
        use iced::advanced::layout::{self, Layout};
        use iced::advanced::renderer::Headless;
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::widget::{Operation, Tree};
        use iced::advanced::{Shell, Widget};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct ScrollProbeRoute;

        struct ScrollProbeCore;

        impl PluginCore for ScrollProbeCore {
            type Route = ScrollProbeRoute;
            type Message = ();
            type TabState = ();
            type Settings = ();

            fn id(&self) -> &'static str {
                "scroll_probe"
            }

            fn name(&self) -> &'static str {
                "Scroll Probe"
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<()>)> {
                (input == "scroll:probe").then(|| {
                    (
                        NavAction::FocusOrOpen {
                            route: ScrollProbeRoute,
                            title: "Scroll Probe".to_string(),
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }

            fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
                vec![("Scroll Probe".to_string(), ScrollProbeRoute)]
            }

            fn route_meta(&self, _route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some("scroll:probe".to_string()),
                    default_title: "Scroll Probe".to_string(),
                    icon: "📜".to_string(),
                    display_type: "Probe".to_string(),
                }
            }

            fn init(
                &mut self,
                _ctx: &PluginContext,
                _settings: (),
                _tabs: &mut PluginTabStore<()>,
            ) -> PluginTask<()> {
                PluginTask::none()
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: (),
            ) -> CorePluginOutcome<Self::Route, ()> {
                CorePluginOutcome::none()
            }
        }

        struct ScrollProbeView {
            observed: Arc<Mutex<(bool, bool)>>,
            stream_ctrl: crate::virtual_stream::VirtualStreamController<()>,
        }

        impl PluginView<ScrollProbeCore> for ScrollProbeView {
            type ViewMessage = crate::virtual_stream::VirtualStreamMessage<()>;

            fn on_shell_settings_changed(&mut self, settings: &ShellSettings) {
                self.stream_ctrl.set_smooth_scrolling(
                    settings.smooth_wheel_scrolling,
                    settings.smooth_keyboard_scrolling,
                );
            }

            fn view<'a>(
                &'a self,
                _core: &'a ScrollProbeCore,
                tab_id: TabId,
                _route: &ScrollProbeRoute,
                _snap: PluginSnapshot<'a, ScrollProbeRoute, ()>,
                ctx: PluginViewContext<'a>,
            ) -> iced::Element<'a, ViewEvent<(), Self::ViewMessage>> {
                if let Ok(mut g) = self.observed.lock() {
                    *g = (ctx.smooth_wheel_scrolling, ctx.smooth_keyboard_scrolling);
                }
                let cfg = crate::virtual_stream::VirtualStreamConfig::new(format!(
                    "probe_scroll_{tab_id}"
                ));
                self.stream_ctrl.view_cards_with_keys(
                    40,
                    cfg,
                    |idx| (idx + 1) as u64,
                    |_| scry_core::UniversalCardSpec::default(),
                    |idx, w, _| {
                        iced::widget::container(iced::widget::text(format!("Row {idx}")))
                            .width(w)
                            .height(iced::Length::Fixed(90.0))
                            .boxed()
                    },
                    ViewEvent::View,
                )
            }
        }

        struct ReadScrollY(iced::widget::Id, Option<f32>);
        impl iced::advanced::widget::Operation<Option<f32>> for ReadScrollY {
            fn traverse(
                &mut self,
                operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<Option<f32>>),
            ) {
                operate(self);
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                _bounds: iced::Rectangle,
                _content: iced::Size,
                translation: iced::Vector,
                _state: &mut dyn iced::advanced::widget::operation::Scrollable,
            ) {
                if id == Some(&self.0) {
                    self.1 = Some(translation.y);
                }
            }
            fn finish(&self) -> Outcome<Option<f32>> {
                Outcome::Some(self.1)
            }
        }

        let sandbox = TestSandbox::new("iced_smooth_scrolling_prefs");
        let profile = ShellProfile::sandboxed("scroll-test", "Scroll Test", true, &sandbox);
        let observed = Arc::new(Mutex::new((true, true)));
        let router = ViewRouter::new().with_plugin((
            ScrollProbeCore,
            ScrollProbeView {
                observed: Arc::clone(&observed),
                stream_ctrl: crate::virtual_stream::VirtualStreamController::new(),
            },
        ));
        let (mut shell, _) = BrowserShell::new(profile.clone(), router);

        // 1. Disabled by default
        assert!(!shell.settings().smooth_wheel_scrolling);
        assert!(!shell.settings().smooth_keyboard_scrolling);

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia renderer");
        let vp = iced::Rectangle::with_size(iced::Size::new(1024.0, 720.0));
        let limits = layout::Limits::new(iced::Size::ZERO, vp.size());
        let win_id = shell.focused_window_id().expect("primary window id");
        let active_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("active tab");
        let scroller_id = iced::widget::Id::from(format!("probe_scroll_{active_tid}"));
        let mut tree = Tree::empty();

        let read_scroll_y = |shell: &BrowserShell, tree: &mut Tree| -> f32 {
            let mut root = shell.view_window(win_id);
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = ReadScrollY(scroller_id.clone(), None);
            root.operate(
                tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                Outcome::Some(Some(y)) => y,
                other => panic!("expected scrollable translation, got {other:?}"),
            }
        };

        let y0 = read_scroll_y(&shell, &mut tree);
        assert_eq!(y0, 0.0);
        assert_eq!(*observed.lock().expect("observed"), (false, false));

        // 2. With `smooth_wheel_scrolling == false` (default), discrete mouse-wheel `Lines` jumps 100% instantly on Frame 1
        let cursor = iced::mouse::Cursor::Available(iced::Point::new(600.0, 360.0));
        let t0 = Instant::now();
        {
            let mut root = shell.view_window(win_id);
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                    delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -3.0 },
                }),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
            root.update(
                &mut tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(t0)),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
        }
        let y_instant_f1 = read_scroll_y(&shell, &mut tree);
        assert!(
            y_instant_f1 > 100.0,
            "Instant wheel scroll must apply full delta immediately on frame 1, got {y_instant_f1}"
        );
        // Stepping time +32ms produces ZERO further motion when smooth scrolling is disabled
        {
            let mut root = shell.view_window(win_id);
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    t0 + Duration::from_millis(32),
                )),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
        }
        let y_instant_f2 = read_scroll_y(&shell, &mut tree);
        assert!(
            (y_instant_f2 - y_instant_f1).abs() < 0.01,
            "Disabled smooth scrolling must not continue animating across subsequent frames ({y_instant_f1} vs {y_instant_f2})"
        );

        // 3. Verify SettingsTab (`scry://settings/appearance`) mounts both smooth-scrolling controls & live toggle works
        let _ = shell.open_settings_tab(Some("appearance"));
        {
            let mut settings_tree = Tree::empty();
            let mut root = shell.view_window(win_id);
            settings_tree.diff(&mut root);
            root.layout(&mut settings_tree, &renderer, &limits);
            let sz = settings_tree.size;
            for wid in [
                settings_smooth_wheel_scrolling_id(),
                settings_smooth_keyboard_scrolling_id(),
            ] {
                let mut op = find_bounds(wid);
                root.operate(
                    &mut settings_tree,
                    Layout::new(sz),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                assert!(
                    matches!(op.finish(), Outcome::Some(Some(_))),
                    "Smooth Scrolling toggle row must mount in Appearance settings"
                );
            }
        }
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseActiveTab));

        // 4. Enable `smooth_wheel_scrolling` + `smooth_keyboard_scrolling` -> persists & interpolates wheel across frames
        let _ = shell.apply_settings(|sc, r| {
            sc.handle(
                SettingsEvent::ui(ShellSettingsMessage::ToggleSmoothWheelScrolling(true), false),
                r,
            )
        });
        let _ = shell.apply_settings(|sc, r| {
            sc.handle(
                SettingsEvent::ui(
                    ShellSettingsMessage::ToggleSmoothKeyboardScrolling(true),
                    false,
                ),
                r,
            )
        });
        assert!(shell.settings().smooth_wheel_scrolling);
        assert!(shell.settings().smooth_keyboard_scrolling);
        let persisted = ShellSettings::load_from(&profile.shell_settings_path())
            .expect("load shell.json after enabling smooth scrolling");
        assert!(persisted.smooth_wheel_scrolling);
        assert!(persisted.smooth_keyboard_scrolling);

        let base_y = read_scroll_y(&shell, &mut tree);
        assert_eq!(*observed.lock().expect("observed"), (true, true));
        let after_wheel = {
            let mut root = shell.view_window(win_id);
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                    delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -3.0 },
                }),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
            let now_after = Instant::now();
            root.update(
                &mut tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    now_after + Duration::from_millis(24),
                )),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
            now_after
        };
        let y_smooth_24ms = read_scroll_y(&shell, &mut tree);
        {
            let mut root = shell.view_window(win_id);
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    after_wheel + Duration::from_millis(500),
                )),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &vp,
            );
        }
        let y_smooth_settled = read_scroll_y(&shell, &mut tree);
        assert!(
            y_smooth_24ms > base_y + 1.0 && y_smooth_24ms < y_smooth_settled - 5.0,
            "Enabled smooth wheel scrolling must interpolate mid-flight ({base_y} -> {y_smooth_24ms} -> {y_smooth_settled})"
        );
        let _ = Waker::noop();

        // 5. ResetSmoothScrolling restores both options to false
        let _ = shell.apply_settings(|sc, r| {
            sc.handle(
                SettingsEvent::ui(ShellSettingsMessage::ResetSmoothScrolling, false),
                r,
            )
        });
        assert!(!shell.settings().smooth_wheel_scrolling);
        assert!(!shell.settings().smooth_keyboard_scrolling);
    }

    #[tokio::test]
    async fn test_iced_session_and_privacy_cookie_manager_multi_plugin_isolation_and_warnings() {
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::{Layout, Shell};
        use iced::{Point, Rectangle};

        struct IcedCookieCore {
            id: &'static str,
            name: &'static str,
            domain: &'static str,
            store: SharedCookieStore,
            updates: usize,
        }

        impl IcedCookieCore {
            fn new(id: &'static str, name: &'static str, domain: &'static str) -> Self {
                Self {
                    id,
                    name,
                    domain,
                    store: SharedCookieStore::in_memory(),
                    updates: 0,
                }
            }
        }

        impl PluginCore for IcedCookieCore {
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

            fn init(
                &mut self,
                ctx: &PluginContext,
                _settings: Self::Settings,
                _tabs: &mut PluginTabStore<Self::TabState>,
            ) -> PluginTask<Self::Message> {
                let specs = self.cookie_domains();
                self.store = SharedCookieStore::load_from_path(
                    ctx.plugin_data_dir.join("cookies.json"),
                    self.domain,
                    &specs,
                );
                PluginTask::none()
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{route}", self.id)),
                    default_title: format!("{}: {route}", self.name),
                    icon: "🍪".to_string(),
                    display_type: self.name.to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _priv: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let prefix = format!("{}://", self.id);
                let slug = input.strip_prefix(&prefix)?;
                Some((
                    NavAction::FocusOrOpen {
                        route: slug.to_string(),
                        title: format!("{}: {slug}", self.name),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                CorePluginOutcome::none()
            }

            fn cookie_store(&self) -> Option<SharedCookieStore> {
                Some(self.store.clone())
            }

            fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
                vec![CookieDomainSpec::new(self.domain)]
            }

            fn on_cookies_updated(&mut self) {
                self.updates += 1;
            }
        }

        struct IcedCookieView;
        impl PluginView<IcedCookieCore> for IcedCookieView {
            type ViewMessage = ();
            fn view<'a>(
                &'a self,
                core: &'a IcedCookieCore,
                _tab_id: TabId,
                route: &String,
                _snap: PluginSnapshot<'a, String, ()>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<(), ()>> {
                unimplemented_route_placeholder(&core.route_meta(route), &ctx.palette)
            }
        }

        let Some(renderer) = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        else {
            panic!("headless renderer unavailable");
        };

        let sandbox = TestSandbox::new("iced_privacy_cookie_manager");
        let gecko_dir = sandbox.join("browsers/firefox-prof");
        let chrome_dir = sandbox.join("browsers/google-chrome");
        scry_runtime::seed_sandbox_gecko_profile(
            &gecko_dir,
            "140.0_20260601000000/20260601000000",
            &[
                ("cf_clearance", "iced_ff_alpha_cf", ".alpha.example", "/", 1999999999, true),
                ("stranger_tok", "drop_me", ".stranger.example", "/", 1999999999, true),
            ],
        )
        .expect("seed gecko");
        scry_runtime::seed_sandbox_chromium_profile(
            &chrome_dir,
            "136.0.7103.92",
            &[
                (".beta.example", "beta_acct", "iced_cr_beta_acct", "/", 1999999999, true),
                (".other.example", "other_tok", "drop_me", "/", 1999999999, true),
            ],
        )
        .expect("seed chromium");

        let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
        let router = ViewRouter::new()
            .with_core_and_view(
                IcedCookieCore::new("alpha", "Alpha", "alpha.example"),
                IcedCookieView,
            )
            .with_core_and_view(
                IcedCookieCore::new("beta", "Beta", "beta.example"),
                IcedCookieView,
            );
        let (mut shell, _) = BrowserShell::new(profile, router);
        shell
            .settings_mut()
            .set_sandbox_browser_dirs(vec![gecko_dir, chrome_dir]);

        let win_size = Size::new(1280.0, 1400.0);
        let limits = layout::Limits::new(Size::ZERO, win_size);
        let vp = Rectangle::with_size(win_size);

        let check_widget_mounted =
            |shell: &BrowserShell, wid: iced::window::Id, target_id: iced::widget::Id| -> Option<WidgetPlacement> {
                let mut tree = Tree::empty();
                let mut root = shell.view_window(wid);
                tree.diff(&mut root);
                root.layout(&mut tree, &renderer, &limits);
                let sz = tree.size;
                let mut op = find_bounds(target_id);
                root.operate(
                    &mut tree,
                    Layout::new(sz),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                match op.finish() {
                    Outcome::Some(p) => p,
                    _ => None,
                }
            };

        let click_widget_id =
            |shell: &mut BrowserShell, wid: iced::window::Id, target_id: iced::widget::Id| {
                let placement = check_widget_mounted(shell, wid, target_id.clone())
                    .unwrap_or_else(|| panic!("expected widget {target_id:?} to be mounted"));
                let center = Point::new(
                    placement.card_screen_bounds.x + placement.card_screen_bounds.width * 0.5,
                    placement.card_screen_bounds.y + placement.card_screen_bounds.height * 0.5,
                );
                let cursor = iced::mouse::Cursor::Available(center);
                let msgs: Vec<ShellMessage> = {
                    let mut tree = Tree::empty();
                    let mut root = shell.view_window(wid);
                    tree.diff(&mut root);
                    root.layout(&mut tree, &renderer, &limits);
                    let sz = tree.size;
                    let mut bus: Bus<ShellMessage> = Bus::new();
                    let mut ui_shell =
                        Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                    root.update(
                        &mut tree,
                        &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                            iced::mouse::Button::Left,
                        )),
                        Layout::new(sz),
                        cursor,
                        &renderer,
                        &mut ui_shell,
                        &vp,
                    );
                    root.update(
                        &mut tree,
                        &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                            iced::mouse::Button::Left,
                        )),
                        Layout::new(sz),
                        cursor,
                        &renderer,
                        &mut ui_shell,
                        &vp,
                    );
                    drop(ui_shell);
                    bus.into_iter().collect()
                };
                for m in msgs {
                    let _ = shell.update(m);
                }
            };

        // 1. Navigate to scry://settings/privacy AND open SettingsWindow -> verify all 3 new cards mount cleanly!
        let primary_wid = shell.primary_window_id().expect("primary wid");
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "scry://settings/privacy".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        assert_eq!(shell.active_url_input(), "scry://settings/privacy");

        let _ = shell.open_settings(Some("privacy"));
        let settings_wid = shell.settings_window_id().expect("settings wid");

        for wid in [primary_wid, settings_wid] {
            for card_id in [
                settings_privacy_policy_card_id(),
                settings_privacy_import_card_id(),
                settings_privacy_inspector_card_id(),
            ] {
                assert!(
                    check_widget_mounted(&shell, wid, card_id).is_some(),
                    "Session & Privacy card must mount in both SettingsTab and SettingsWindow"
                );
            }
        }

        // 2. Toggle "Use Account Cookies in Private Tabs" + edit default_user_agent -> persists to shell.json
        click_widget_id(
            &mut shell,
            primary_wid,
            settings_privacy_account_in_private_toggle_id(),
        );
        assert!(
            shell
                .settings()
                .shell_settings()
                .use_account_cookies_in_private_tabs
        );
        let _ = shell.apply_settings(|s, r| {
            s.handle(
                SettingsEvent::ui(
                    ShellSettingsMessage::SetDefaultUserAgent("IcedCustomUA/1.0".to_string()),
                    false,
                ),
                r,
            )
        });
        let shell_json = std::fs::read_to_string(shell.settings().profile().shell_settings_path())
            .expect("read shell.json");
        assert!(shell_json.contains("IcedCustomUA/1.0"));
        assert!(shell_json.contains("\"use_account_cookies_in_private_tabs\": true"));
        let _ = shell.apply_settings(|s, r| {
            s.handle(
                SettingsEvent::ui(ShellSettingsMessage::ResetDefaultUserAgent, false),
                r,
            )
        });
        assert_eq!(
            shell.settings().shell_settings().default_user_agent,
            DEFAULT_SHELL_USER_AGENT
        );

        // 3. Global "All Enabled Plugins" clipboard import (cookies.txt without UA):
        //    - Clicks "Paste & Import Clipboard" button in Iced widget tree!
        //    - Routes alpha.example ONLY to alpha/cookies.json and beta.example ONLY to beta/cookies.json
        //    - Mounts missing-UA warning callout until domain UA is set!
        let cookies_txt = concat!(
            "# Netscape HTTP Cookie File\n",
            ".alpha.example\tTRUE\t/\tTRUE\t1999999999\tcf_clearance\ticed_txt_cf\n",
            ".beta.example\tTRUE\t/\tTRUE\t1999999999\tbeta_pass\ticed_txt_beta\n",
        );
        shell.set_sandbox_clipboard_text(cookies_txt);
        click_widget_id(
            &mut shell,
            primary_wid,
            settings_privacy_paste_import_button_id(),
        );

        let alpha_path = shell
            .settings()
            .profile()
            .plugin_context_for("alpha", shell.settings().shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let beta_path = shell
            .settings()
            .profile()
            .plugin_context_for("beta", shell.settings().shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let alpha_json = std::fs::read_to_string(&alpha_path).expect("alpha cookies.json");
        let beta_json = std::fs::read_to_string(&beta_path).expect("beta cookies.json");
        assert!(alpha_json.contains("iced_txt_cf"));
        assert!(!alpha_json.contains("iced_txt_beta"));
        assert!(beta_json.contains("iced_txt_beta"));
        assert!(!beta_json.contains("iced_txt_cf"));
        assert_eq!(shell.plugin::<IcedCookieCore>("alpha").unwrap().updates, 1);
        assert_eq!(shell.plugin::<IcedCookieCore>("beta").unwrap().updates, 1);

        // Missing-UA warning callout is mounted before setting domain UA, and disappears once domain UA is set!
        assert!(
            check_widget_mounted(
                &shell,
                primary_wid,
                settings_privacy_unmatched_ua_warning_id()
            )
            .is_some(),
            "missing-UA warning callout must mount when cf_clearance lacks verified UA"
        );
        let _ = shell.apply_settings(|s, r| {
            s.handle(
                SettingsEvent::ui(
                    ShellSettingsMessage::SetCookieDomainUserAgent {
                        plugin_id: "alpha".to_string(),
                        domain_key: "alpha.example".to_string(),
                        user_agent: "Mozilla/5.0 VerifiedIcedAlphaUA/1.0".to_string(),
                    },
                    false,
                ),
                r,
            )
        });
        assert!(
            check_widget_mounted(
                &shell,
                primary_wid,
                settings_privacy_unmatched_ua_warning_id()
            )
            .is_none(),
            "missing-UA warning callout must clear once domain User-Agent is set"
        );

        // 4. Click Access <-> Account toggle pill on alpha's cf_clearance -> toggles to Account!
        click_widget_id(
            &mut shell,
            primary_wid,
            settings_privacy_cookie_class_button_id("cf_clearance"),
        );
        assert_eq!(
            shell
                .plugin::<IcedCookieCore>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins["alpha.example"]
                .cookies["cf_clearance"]
                .class,
            CookieClass::Account
        );

        // 5. Click "Import from Local Browser" -> imports sandbox Firefox + Chromium DBs isolated per plugin!
        click_widget_id(
            &mut shell,
            primary_wid,
            settings_privacy_local_browser_import_button_id(),
        );
        assert_eq!(
            shell
                .plugin::<IcedCookieCore>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins["alpha.example"]
                .cookies["cf_clearance"]
                .value,
            "iced_ff_alpha_cf"
        );
        assert_eq!(
            shell
                .plugin::<IcedCookieCore>("beta")
                .unwrap()
                .store
                .snapshot()
                .origins["beta.example"]
                .cookies["beta_acct"]
                .value,
            "iced_cr_beta_acct"
        );

        // 6. Click "Clear Domain" on alpha.example -> clears ONLY alpha.example while beta stays intact!
        click_widget_id(
            &mut shell,
            primary_wid,
            settings_privacy_clear_domain_button_id(),
        );
        assert!(
            shell
                .plugin::<IcedCookieCore>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins
                .is_empty()
        );
        assert!(
            !shell
                .plugin::<IcedCookieCore>("beta")
                .unwrap()
                .store
                .snapshot()
                .origins
                .is_empty()
        );

        // 7. PrivateWindow Set-Cookie overlay purges automatically on AllPrivateClosed!
        let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
        let priv_wid = shell.focused_window_id().expect("priv wid");
        shell
            .plugin::<IcedCookieCore>("beta")
            .unwrap()
            .store
            .ingest_set_cookie_headers_for_url(
                "https://beta.example/",
                &["__cf_bm=iced_ephem_bm; Path=/; Secure".to_string()],
                true,
                true,
            );
        assert!(
            !shell
                .plugin::<IcedCookieCore>("beta")
                .unwrap()
                .store
                .snapshot()
                .private_overlay
                .is_empty()
        );
        let _ = shell.update(ShellMessage::WindowClosed(priv_wid));
        assert!(
            shell
                .plugin::<IcedCookieCore>("beta")
                .unwrap()
                .store
                .snapshot()
                .private_overlay
                .is_empty(),
            "AllPrivateClosed must purge PrivateTab Set-Cookie RAM overlay in Iced"
        );
    }

    #[tokio::test]
    async fn test_iced_browser_shell_declarative_global_sections_and_live_keybind_recording() {
        let sandbox = TestSandbox::new("iced_declarative_global_sections_keybind_rec");
        let profile = ShellProfile::sandboxed("scry-iced-rec", "scry", false, &sandbox)
            .with_toolkit_id("iced");
        let router = ViewRouter::new()
            .with_plugin((DummyNotesPlugin::default(), DummyNotesView))
            .with_initial_typed_tab::<DummyNotesPlugin>(
                "notes",
                None,
                &DummyNoteRoute {
                    slug: "welcome".to_string(),
                },
            );
        let (mut shell, _) = BrowserShell::new(profile, router);

        let renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("vello-cpu"))
            .await
            .expect("tiny-skia renderer");

        let _ = shell.open_settings(Some("keybindings"));
        let settings_wid = shell.settings_window_id().expect("settings window id");
        let primary_wid = shell.primary_window_id().expect("primary wid");
        let _ = shell.open_settings_tab(Some("keybindings"));

        // Start recording `new_tab` inside SettingsWindow -> press Ctrl+w (must NOT close SettingsWindow!) -> press Enter -> commits!
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::StartRecordingKeybind(KeybindDraftKey::Shell(
                "new_tab".to_string(),
            )),
            true,
        )));
        assert!(shell.settings().is_recording_keybind());

        for wid in [settings_wid, primary_wid] {
            let mut tree = Tree::empty();
            let mut root = shell.view_window(wid);
            tree.diff(&mut root);
            root.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
            );
            assert!(tree.size.height > 100.0);
        }

        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(settings_wid),
            input: KeyPressInput::char("w", DomainKeyCode::KeyW).with_ctrl(),
            is_input_focused: false,
        });
        assert!(
            shell.settings().is_window_open(),
            "Ctrl+w during active keybind recording must be captured as a chord, not close SettingsWindow"
        );
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(settings_wid),
            input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
            is_input_focused: false,
        });
        assert!(!shell.settings().is_recording_keybind());
        assert_eq!(
            shell.settings().shell_keybinds.get("new_tab"),
            Some(&vec!["Ctrl+w".to_string()])
        );

        // Start recording in SettingsTab (`from_window == false`), press Ctrl+p, then Escape -> cancels without mutating!
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::StartRecordingKeybind(KeybindDraftKey::Shell(
                "open_search".to_string(),
            )),
            false,
        )));
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(primary_wid),
            input: KeyPressInput::char("p", DomainKeyCode::KeyP).with_ctrl(),
            is_input_focused: false,
        });
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(primary_wid),
            input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
            is_input_focused: false,
        });
        assert!(!shell.settings().is_recording_keybind());
        assert!(!shell.settings().shell_keybinds.contains_key("open_search"));
    }

    #[test]
    fn test_iced_view_router_delegates_to_runtime_router_with_disjoint_view_borrows() {
        #[derive(Default)]
        struct StatefulDummyView {
            cached_counter: usize,
        }

        impl PluginView<DummyNotesPlugin> for StatefulDummyView {
            type ViewMessage = usize;

            fn view<'a>(
                &'a self,
                _core: &'a DummyNotesPlugin,
                _tab_id: TabId,
                route: &DummyNoteRoute,
                _snap: PluginSnapshot<'a, DummyNoteRoute, String>,
                ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<DummyMsg, usize>> {
                iced::widget::text(format!("Note: {} ({})", route.slug, self.cached_counter))
                    .color(ctx.palette.text_primary)
                    .boxed()
            }

            fn handle_view_message(
                &mut self,
                _core: &mut DummyNotesPlugin,
                _ctx: CoreUpdateContext,
                _state: PluginStateRef<'_, DummyNoteRoute, String>,
                msg: usize,
            ) -> PluginViewUpdateResult<DummyNotesPlugin, usize> {
                self.cached_counter += msg;
                (None, Task::none())
            }
        }

        let mut router = ViewRouter::new()
            .with_plugin((DummyNotesPlugin::default(), StatefulDummyView::default()));

        // Verify ViewRouter embeds and derefs to `scry_runtime::RuntimeRouter`
        let rt_ref: &scry_runtime::RuntimeRouter = router.runtime();
        assert_eq!(rt_ref.registered_ids(), vec!["notes"]);
        let deref_ref: &scry_runtime::RuntimeRouter = &router;
        assert_eq!(deref_ref.plugin_name("notes"), Some("Notes"));

        // Verify disjoint borrow: `&RuntimeRouter` (`&PluginCore` + `&PluginTabStore`) and `&mut PluginView` simultaneously!
        {
            let (rt, view_opt) = router.split_runtime_and_view_mut::<StatefulDummyView>("notes");
            let core = rt.plugin::<DummyNotesPlugin>("notes").expect("core in runtime");
            let view = view_opt.expect("disjoint view in router");
            view.cached_counter = core.panel_closed_count + 7;
        }
        assert_eq!(
            router
                .plugin_view::<StatefulDummyView>("notes")
                .map(|v| v.cached_counter),
            Some(7)
        );
    }

    #[test]
    fn test_iced_browser_shell_window_scoped_commands_and_single_window_capabilities() {
        let sandbox = TestSandbox::new("iced_window_scoped_cmds_and_caps");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let router =
            ViewRouter::new().with_plugin((DummyNotesPlugin::default(), DummyNotesView));
        let (mut shell, _) = BrowserShell::new(profile, router);

        let primary_rid = shell.workspace().focused_id().expect("primary runtime wid");

        // Open two notes in primary_iid so primary_iid has history
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "note:pri_one".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "note:pri_two".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));

        // Spawn secondary window (`secondary_iid`) and build route history in `secondary_iid`
        let (secondary_iid, _) = shell.spawn_new_window_with_tree(
            {
                let mut t = TabTree::new();
                t.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                t
            },
            1024.0,
            768.0,
            true,
        );
        let primary_iid = shell.primary_window_id().expect("primary window");
        assert_ne!(primary_iid, secondary_iid);
        let secondary_rid = shell
            .workspace()
            .window_ids()
            .iter()
            .copied()
            .find(|&r| r != primary_rid)
            .expect("secondary runtime wid");

        // Navigate secondary window in place (`scry://settings/appearance` -> `scry://settings/privacy`)
        let _ = shell.update(ShellMessage::WindowFocused(secondary_iid));
        let _ = shell.open_settings_tab(Some("appearance"));
        let _ = shell.update(ShellMessage::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("privacy".to_string()),
            false,
        )));
        assert_eq!(shell.active_url_input(), "scry://settings/privacy");

        // Refocus `primary_iid`! All subsequent `execute_shell_command(Some(secondary_iid), ...)`
        // MUST operate on `secondary_iid` rather than clobbering `primary_iid`!
        let _ = shell.update(ShellMessage::WindowFocused(primary_iid));
        assert_eq!(shell.focused_window_id(), Some(primary_iid));

        let pri_tab_count_before = shell
            .window(primary_iid)
            .expect("pri win")
            .tab_tree()
            .nodes
            .len();

        // NavigateBack & NavigateForward scoped to `secondary_iid`
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::NavigateBack);
        assert_eq!(
            shell
                .chrome(secondary_iid)
                .map(|c| c.sidebar_url_input.as_str()),
            Some("scry://settings/appearance")
        );
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::NavigateForward);
        assert_eq!(
            shell
                .chrome(secondary_iid)
                .map(|c| c.sidebar_url_input.as_str()),
            Some("scry://settings/privacy")
        );

        // ToggleSidebar, OpenSearch, RenameActiveTab, NewTab, NewPrivateTab, NewContainer, CloseActiveTab, ReopenClosedTab scoped to `secondary_iid`
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::ToggleSidebar);
        assert!(
            !shell
                .window(secondary_iid)
                .expect("sec")
                .geometry
                .sidebar_visible
        );
        assert!(
            shell
                .window(primary_iid)
                .expect("pri")
                .geometry
                .sidebar_visible
        );

        // On a SettingsTab (`scry://settings/privacy`), OpenSearch focuses SettingsSearch rather
        // than opening the bottom page-search bar.
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::OpenSearch);
        assert!(
            !shell
                .chrome(secondary_iid)
                .is_some_and(|c| c.is_search_open)
        );
        assert!(!shell.chrome(primary_iid).is_some_and(|c| c.is_search_open));

        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::RenameActiveTab);
        assert!(
            shell
                .chrome(secondary_iid)
                .and_then(|c| c.renaming_tab)
                .is_some()
        );
        assert!(
            shell
                .chrome(primary_iid)
                .and_then(|c| c.renaming_tab)
                .is_none()
        );

        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::NewTab);
        // On a non-settings tab in `secondary_iid`, OpenSearch opens the bottom page-search bar
        // scoped strictly to `secondary_iid`.
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::OpenSearch);
        assert!(
            shell
                .chrome(secondary_iid)
                .is_some_and(|c| c.is_search_open)
        );
        assert!(!shell.chrome(primary_iid).is_some_and(|c| c.is_search_open));
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::NewPrivateTab);
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::NewContainer);
        assert_eq!(
            shell
                .window(primary_iid)
                .expect("pri")
                .tab_tree()
                .nodes
                .len(),
            pri_tab_count_before,
            "primary window tabs must remain untouched when window-scoped commands target secondary_iid"
        );
        assert_eq!(
            shell
                .workspace()
                .window(secondary_rid)
                .expect("sec")
                .tab_tree()
                .nodes
                .len(),
            4
        );

        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::CloseActiveTab);
        assert_eq!(
            shell
                .workspace()
                .window(secondary_rid)
                .expect("sec")
                .tab_tree()
                .nodes
                .len(),
            3
        );
        let _ = shell.execute_shell_command(Some(secondary_iid), ShellCommand::ReopenClosedTab);
        assert_eq!(
            shell
                .workspace()
                .window(secondary_rid)
                .expect("sec")
                .tab_tree()
                .nodes
                .len(),
            4
        );

        // Capability degradation on `scry-iced::BrowserShell` (`HostCapabilities::single_window()`)
        let _ = shell.update(ShellMessage::WindowClosed(secondary_iid));
        assert_eq!(shell.workspace().len(), 1);
        shell.set_capabilities(scry_runtime::HostCapabilities::single_window());
        let _ = shell.open_settings(Some("privacy"));
        assert!(!shell.is_settings_window_open());
        assert_eq!(shell.active_url_input(), "scry://settings/privacy");
        let _ = shell.execute_shell_command(Some(primary_iid), ShellCommand::NewWindow);
        assert_eq!(shell.workspace().len(), 1);
    }

    #[tokio::test]
    async fn test_iced_auth_recovery_banner_all_states_and_button_callbacks() {
        use iced::advanced::layout::Limits;
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::{Layout, Shell};
        use iced::{Point, Rectangle};

        #[derive(Debug, Clone, PartialEq, Eq)]
        enum RecoveryAct {
            Action(AuthRecoveryAction),
        }

        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("headless renderer");

        let limits = Limits::new(Size::ZERO, Size::new(900.0, 600.0));
        let vp = Rectangle::with_size(Size::new(900.0, 600.0));
        let src_opts = vec![
            CookieImportSourceOption::new(CookieImportSource::Auto, "Auto (Newest)"),
            CookieImportSourceOption::new(
                CookieImportSource::Browser(BrowserKind::Firefox),
                "Firefox",
            ),
        ];

        for state in [
            AuthRecoveryState::missing_session("x.com", "https://x.com/i/flow/login"),
            AuthRecoveryState::cloudflare_challenge("x.com", "https://x.com/rustlang")
                .with_unmatched_user_agent(true),
            AuthRecoveryState::site_challenge("8chan.moe", "https://8chan.moe/t/")
                .with_status_feedback("No matching cookies found in Firefox."),
            AuthRecoveryState::account_locked("x.com", "https://x.com/account/access"),
            AuthRecoveryState::guest_partial_replies("x.com", "https://x.com/rustlang/status/42"),
        ] {
            let scope = "x_tab_1";
            let active_src = CookieImportSource::Auto;
            let build = |st: &AuthRecoveryState| -> Element<'static, RecoveryAct> {
                let st_owned = st.clone();
                let opts_owned = src_opts.clone();
                let src_owned = active_src.clone();
                iced::widget::scrollable(
                    AuthRecoveryBanner::new(
                        Box::leak(Box::new(st_owned)),
                        &DARK_PALETTE,
                    )
                    .scope(scope)
                    .import_source(
                        Box::leak(Box::new(src_owned)),
                        Box::leak(opts_owned.into_boxed_slice()),
                    )
                    .on_action(RecoveryAct::Action)
                    .into_element(),
                )
                .boxed()
            };

            let locate = |id: iced::widget::Id| -> Option<WidgetPlacement> {
                let mut el = build(&state);
                let mut tree = Tree::empty();
                tree.diff(&mut el);
                el.layout(&mut tree, &renderer, &limits);
                let sz = tree.size;
                let mut op = find_bounds(id);
                el.operate(
                    &mut tree,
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

            assert!(locate(auth_recovery_banner_id(scope)).is_some());
            assert_eq!(
                locate(auth_recovery_unmatched_ua_id(scope)).is_some(),
                state.unmatched_user_agent
            );
            assert_eq!(
                locate(auth_recovery_status_id(scope)).is_some(),
                state.status_feedback.is_some()
            );

            let click_btn = |id: iced::widget::Id| -> Vec<RecoveryAct> {
                let placement = locate(id).expect("button mounted");
                let center = Point::new(
                    placement.card_screen_bounds.x + placement.card_screen_bounds.width * 0.5,
                    placement.card_screen_bounds.y + placement.card_screen_bounds.height * 0.5,
                );
                let cursor = iced::mouse::Cursor::Available(center);
                let mut el = build(&state);
                let mut tree = Tree::empty();
                tree.diff(&mut el);
                el.layout(&mut tree, &renderer, &limits);
                let sz = tree.size;
                let mut bus: Bus<RecoveryAct> = Bus::new();
                for ev in [
                    iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                        iced::mouse::Button::Left,
                    )),
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Left,
                    )),
                ] {
                    let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                    el.update(
                        &mut tree,
                        &ev,
                        Layout::new(sz),
                        cursor,
                        &renderer,
                        &mut ui_shell,
                        &vp,
                    );
                }
                bus.into_iter().collect()
            };

            assert_eq!(
                click_btn(auth_recovery_open_browser_btn_id(scope)),
                vec![RecoveryAct::Action(AuthRecoveryAction::OpenBrowser)]
            );
            assert_eq!(
                click_btn(auth_recovery_import_cookies_btn_id(scope)),
                vec![RecoveryAct::Action(AuthRecoveryAction::ImportFromBrowser)]
            );
            assert_eq!(
                click_btn(auth_recovery_paste_cookies_btn_id(scope)),
                vec![RecoveryAct::Action(AuthRecoveryAction::PasteCookies)]
            );
            assert_eq!(
                click_btn(auth_recovery_retry_btn_id(scope)),
                vec![RecoveryAct::Action(AuthRecoveryAction::Retry)]
            );
            assert_eq!(
                click_btn(auth_recovery_source_chip_id(scope, 1)),
                vec![RecoveryAct::Action(AuthRecoveryAction::SelectSource(
                    CookieImportSource::Browser(BrowserKind::Firefox),
                ))]
            );
        }
    }

    #[tokio::test]
    async fn test_iced_card_media_grid_1_to_4_heights_badges_sensitive_blur_and_per_tile_zoom() {
        use iced::advanced::layout::Limits;
        use iced::advanced::shell::{Bus, Waker};
        use iced::advanced::widget::Operation;
        use iced::advanced::{Layout, Shell};
        use iced::{Length, Point, Rectangle};
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::borrow::Cow;
        use std::io::Cursor;

        #[derive(Debug, Clone, PartialEq, Eq)]
        enum GridMsg {
            ActivateTile(usize),
            ZoomTile(usize),
            RevealSensitive(usize),
        }

        fn encode_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
            let img = RgbaImage::from_pixel(w, h, Rgba(rgba));
            let mut out = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                .expect("encode png");
            out
        }

        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("headless renderer");

        let mut cache = MediaCache::new();
        let thumb_key = MediaKey::ephemeral("grid_thumb.png");
        let full_key = MediaKey::ephemeral("grid_full_oversized.png");
        cache
            .store_mut()
            .store_private_bytes(&thumb_key, encode_png(320, 200, [40, 120, 220, 255]));
        cache.store_mut().store_private_bytes(
            &full_key,
            encode_png(1200, 800, [220, 90, 40, 255]),
        );

        let vp_w = 960.0;
        let vp_h = 800.0;
        let h_stream_pad = 32.0;
        let card_max_w = 720.0;
        let inner_w = card_max_w - 28.0;

        // 1. Verify 1, 1x2, 1+2, and 2x2 unmeasured UniversalCardSpec heights match laid-out UniversalCard heights!
        for (count, after_body) in [
            (1usize, false),
            (2, false),
            (3, true),
            (4, true),
        ] {
            let mut grid = CardMediaGrid::for_item(500 + count as u64)
                .layout_bounds(inner_w, 560.0)
                .after_body(after_body);
            for i in 0..count {
                let kind = match i {
                    1 if count >= 2 => CardMediaTileKind::Gif,
                    2 if count >= 3 => CardMediaTileKind::Video,
                    _ => CardMediaTileKind::Image,
                };
                grid = grid.push_tile(
                    CardMediaGridTile::for_item_tile(500 + count as u64, i)
                        .kind(kind)
                        .thumbnail(thumb_key.clone())
                        .thumbnail_dims(Some((320, 200)))
                        .natural_dims(Some((1200, 800)))
                        .on_press(GridMsg::ActivateTile(i)),
                );
            }
            let spec_media = grid.resolve_spec(&cache);
            let built_grid = grid.build(&cache, &DARK_PALETTE);
            let body_str = "Sample post body with multi-tile CardMediaGrid attachments.";
            let card_spec = UniversalCardSpec {
                header_items: vec![HeaderItemSpec {
                    label: Cow::Borrowed("@rustlang"),
                    font_size: 13.0,
                    horizontal_padding: 0.0,
                }],
                media_items: UniversalCardSpec::media_items_from_single(spec_media),
                body_text: Some(Cow::Borrowed(body_str)),
                ..UniversalCardSpec::default()
            };
            let (w_len, est_w, est_h) = compute_universal_card_geometry(
                &card_spec,
                CardWidthMode::Fixed,
                card_max_w,
                vp_w,
                vp_h,
                h_stream_pad,
                true,
            );
            let mut el: Element<'_, GridMsg> = UniversalCard::new(0, &DARK_PALETTE)
                .width(w_len)
                .push_header_item(
                    iced::widget::text("@rustlang")
                        .size(13)
                        .color(DARK_PALETTE.accent)
                        .boxed(),
                )
                .body(
                    iced::widget::text(body_str)
                        .size(13)
                        .color(DARK_PALETTE.text_primary)
                        .boxed(),
                )
                .card_media_grid(built_grid)
                .into_element();
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(vp_w - h_stream_pad, 2000.0)),
            );
            assert!(
                (tree.size.width - est_w).abs() <= 2.0,
                "count={count} after_body={after_body}: width {} vs est {est_w}",
                tree.size.width
            );
            assert!(
                (tree.size.height - est_h).abs() <= 6.0,
                "count={count} after_body={after_body}: height {} vs est {est_h}",
                tree.size.height
            );
        }

        // 2. Sensitive-blur click emits RevealSensitive(0); unblurred Fit/FullResolution tile matches height & emits ZoomTile(1)
        let build_interactive = |blurred_0: bool, mode_1: MediaExpansionMode| {
            let g = CardMediaGrid::for_item(777)
                .layout_bounds(inner_w, 480.0)
                .after_body(true)
                .push_tile(
                    CardMediaGridTile::for_item_tile(777, 0)
                        .kind(CardMediaTileKind::Image)
                        .thumbnail(thumb_key.clone())
                        .thumbnail_dims(Some((320, 200)))
                        .sensitive_blurred(blurred_0)
                        .on_press(GridMsg::ActivateTile(0))
                        .on_reveal_sensitive(GridMsg::RevealSensitive(0)),
                )
                .push_tile(
                    CardMediaGridTile::for_item_tile(777, 1)
                        .kind(CardMediaTileKind::Image)
                        .thumbnail(thumb_key.clone())
                        .full_media(full_key.clone())
                        .thumbnail_dims(Some((320, 200)))
                        .natural_dims(Some((1200, 800)))
                        .expansion_mode(mode_1)
                        .on_press(GridMsg::ActivateTile(1))
                        .on_toggle_zoom(GridMsg::ZoomTile(1)),
                )
                .push_tile(
                    CardMediaGridTile::for_item_tile(777, 2)
                        .kind(CardMediaTileKind::Video)
                        .thumbnail(thumb_key.clone())
                        .thumbnail_dims(Some((320, 200)))
                        .on_press(GridMsg::ActivateTile(2)),
                );
            let spec_media = g.resolve_spec(&cache);
            let built = g.build(&cache, &DARK_PALETTE);
            let spec = UniversalCardSpec {
                header_items: vec![HeaderItemSpec {
                    label: Cow::Borrowed("@x_user"),
                    font_size: 13.0,
                    horizontal_padding: 0.0,
                }],
                media_items: UniversalCardSpec::media_items_from_single(spec_media),
                body_text: Some(Cow::Borrowed("3-attachment post")),
                ..UniversalCardSpec::default()
            };
            let el: Element<'static, GridMsg> = iced::widget::scrollable(
                UniversalCard::new(0, &DARK_PALETTE)
                    .width(Length::Fixed(card_max_w))
                    .push_header_item(
                        iced::widget::text("@x_user")
                            .size(13)
                            .color(DARK_PALETTE.accent)
                            .boxed(),
                    )
                    .body(
                        iced::widget::text("3-attachment post")
                            .size(13)
                            .color(DARK_PALETTE.text_primary)
                            .boxed(),
                    )
                    .card_media_grid(built)
                    .into_element(),
            )
            .boxed();
            (spec, el)
        };

        let click_target = |mut el: Element<'static, GridMsg>, id: iced::widget::Id| -> Vec<GridMsg> {
            let limits = Limits::new(Size::ZERO, Size::new(vp_w, vp_h));
            let vp = Rectangle::with_size(Size::new(vp_w, vp_h));
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = find_bounds(id.clone());
            el.operate(
                &mut tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            let placement = match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
                _ => panic!("widget {id:?} not mounted"),
            };
            let center = Point::new(
                placement.card_screen_bounds.x + placement.card_screen_bounds.width * 0.5,
                placement.card_screen_bounds.y + placement.card_screen_bounds.height * 0.5,
            );
            let cursor = iced::mouse::Cursor::Available(center);
            let mut bus: Bus<GridMsg> = Bus::new();
            for ev in [
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
            ] {
                let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                el.update(
                    &mut tree,
                    &ev,
                    Layout::new(sz),
                    cursor,
                    &renderer,
                    &mut ui_shell,
                    &vp,
                );
            }
            bus.into_iter().collect()
        };

        let [dr, dg, db, _] = DARK_PALETTE.bg_surface.into_rgba8();
        let blurred_dark = crate::media_grid::blur_rgba_box(
            &scry_runtime::DecodedRgbaBuffer {
                width: 4,
                height: 4,
                rgba: std::sync::Arc::from(vec![0u8; 4 * 4 * 4]),
            },
            [dr, dg, db],
        );
        let [lr, lg, lb, _] = crate::theme::LIGHT_PALETTE.bg_surface.into_rgba8();
        let blurred_light = crate::media_grid::blur_rgba_box(
            &scry_runtime::DecodedRgbaBuffer {
                width: 4,
                height: 4,
                rgba: std::sync::Arc::from(vec![0u8; 4 * 4 * 4]),
            },
            [lr, lg, lb],
        );
        assert_eq!(
            &blurred_light[0..4],
            &[lr / 2, lg / 2, lb / 2, 255],
            "blur_rgba_box must blend with AppPalette::bg_surface rather than hardcoded (24, 24, 28)"
        );
        assert_ne!(blurred_dark, blurred_light);

        let (_, blurred_el) = build_interactive(true, MediaExpansionMode::Thumbnail);
        assert_eq!(
            click_target(blurred_el, stream_media_tile_id(777, 0)),
            vec![GridMsg::RevealSensitive(0)],
            "Clicking a sensitive-blurred tile must emit RevealSensitive rather than ActivateTile"
        );

        let (_, revealed_el) = build_interactive(false, MediaExpansionMode::Thumbnail);
        assert_eq!(
            click_target(revealed_el, stream_media_tile_id(777, 0)),
            vec![GridMsg::ActivateTile(0)]
        );

        // Check Fit and FullResolution expanded tile heights + [1:1] zoom button click!
        for mode in [MediaExpansionMode::Fit, MediaExpansionMode::FullResolution] {
            let (exp_spec, _) = build_interactive(false, mode);
            let (_, _, est_h) = compute_universal_card_geometry(
                &exp_spec,
                CardWidthMode::Fixed,
                card_max_w,
                vp_w,
                vp_h,
                h_stream_pad,
                true,
            );
            let g_check = CardMediaGrid::for_item(777)
                .layout_bounds(inner_w, 480.0)
                .after_body(true)
                .push_tile(
                    CardMediaGridTile::for_item_tile(777, 0)
                        .kind(CardMediaTileKind::Image)
                        .thumbnail(thumb_key.clone())
                        .thumbnail_dims(Some((320, 200))),
                )
                .push_tile(
                    CardMediaGridTile::for_item_tile(777, 1)
                        .kind(CardMediaTileKind::Image)
                        .thumbnail(thumb_key.clone())
                        .full_media(full_key.clone())
                        .thumbnail_dims(Some((320, 200)))
                        .natural_dims(Some((1200, 800)))
                        .expansion_mode(mode)
                        .on_toggle_zoom(GridMsg::ZoomTile(1)),
                )
                .push_tile(
                    CardMediaGridTile::for_item_tile(777, 2)
                        .kind(CardMediaTileKind::Video)
                        .thumbnail(thumb_key.clone())
                        .thumbnail_dims(Some((320, 200))),
                );
            let mut card_only: Element<'_, GridMsg> = UniversalCard::new(0, &DARK_PALETTE)
                .width(Length::Fixed(card_max_w))
                .push_header_item(
                    iced::widget::text("@x_user")
                        .size(13)
                        .color(DARK_PALETTE.accent)
                        .boxed(),
                )
                .body(
                    iced::widget::text("3-attachment post")
                        .size(13)
                        .color(DARK_PALETTE.text_primary)
                        .boxed(),
                )
                .card_media_grid(g_check.build(&cache, &DARK_PALETTE))
                .into_element();
            let mut ctree = Tree::empty();
            ctree.diff(&mut card_only);
            card_only.layout(
                &mut ctree,
                &renderer,
                &Limits::new(Size::ZERO, Size::new(vp_w - h_stream_pad, 3000.0)),
            );
            assert!(
                (ctree.size.height - est_h).abs() <= 6.0,
                "mode={mode:?}: laid-out height {} vs estimated {est_h}",
                ctree.size.height
            );
        }

        let (_, fit_el) = build_interactive(false, MediaExpansionMode::Fit);
        assert_eq!(
            click_target(fit_el, stream_media_tile_zoom_id(777, 1)),
            vec![GridMsg::ZoomTile(1)]
        );
    }

    #[tokio::test]
    async fn test_iced_universal_card_multi_media_slots_and_active_highlight_size_invariance() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout;
        use iced::advanced::renderer::{self, Headless};
        use iced::advanced::widget::Tree;
        use iced::widget::{Space, text};
        use iced::{Element, Length, Size, Widget as _};

        let renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia");

        let measure_multi = |active_idx: Option<usize>| -> Size {
            let mut card_el: Element<'_, usize> = UniversalCard::new(0, &DARK_PALETTE)
                .width(Length::Fixed(640.0))
                .push_header_item(universal_card_pill("#900", &DARK_PALETTE))
                .push_media_item(
                    Space::new().width(150.0).height(90.0).boxed(),
                    false,
                    active_idx == Some(0),
                    Some(0),
                )
                .push_media_item(
                    Space::new().width(140.0).height(120.0).boxed(),
                    false,
                    active_idx == Some(1),
                    Some(1),
                )
                .body(text("Multi-media Iced card").size(13).boxed())
                .into_element();
            let mut tree = Tree::empty();
            tree.diff(&mut card_el);
            card_el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(640.0, 1000.0)),
            );
            tree.size
        };

        let sz_none = measure_multi(None);
        let sz_0 = measure_multi(Some(0));
        let sz_1 = measure_multi(Some(1));
        assert_eq!(sz_none, sz_0, "active attachment 0 border must not alter card size");
        assert_eq!(sz_none, sz_1, "active attachment 1 border must not alter card size");
        // Media stack height = 90 + 8 + 120 = 218px (+ header + padding > 250px)
        assert!(sz_none.height >= 250.0, "expected stacked media height in card, got {sz_none:?}");
    }

    #[tokio::test]
    async fn test_iced_unified_feed_jump_list_scroll_media_expand_copy_refresh_and_handle_stream_keybind() {
        use scry_core::{
            ContainerViewMode, DomainKeyCode, DomainNamedKey, FeedItem, KeyPressInput,
            MediaExpansionMode, MediaKey, NavAction, ShellTabKind, TabModifyOp, TestSandbox,
        };

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct UfRoute(String);

        struct UfTestPlugin {
            id: &'static str,
            thumb: Option<MediaKey>,
            refreshed: Vec<TabId>,
        }

        struct UfTestView;

        impl PluginCore for UfTestPlugin {
            type Route = UfRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id
            }

            fn name(&self) -> &'static str {
                self.id
            }

            fn supports_shared_stream_keybinds(&self) -> bool {
                true
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{}", self.id, r.0)),
                    default_title: format!("{} {}", self.id, r.0),
                    icon: "📰".to_string(),
                    display_type: "Feed".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _priv: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let pfx = format!("{}://", self.id);
                input.strip_prefix(&pfx).map(|s| {
                    (
                        NavAction::FocusOrOpen {
                            title: format!("{} {s}", self.id),
                            route: UfRoute(s.to_string()),
                            focus: true,
                        },
                        PluginTask::none(),
                    )
                })
            }

            fn feed_items(
                &self,
                tab_id: TabId,
                _route: &Self::Route,
                _snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                (0..3)
                    .map(|i| FeedItem {
                        id: format!("{}-{i}", self.id),
                        plugin_id: self.id.to_string(),
                        plugin_badge: "📰".to_string(),
                        source_tab_id: tab_id,
                        source_label: self.id.to_string(),
                        author: Some("Bob".to_string()),
                        title: Some(format!("Post {} #{i}", self.id)),
                        body_summary: format!("Summary {} #{i}", self.id),
                        timestamp_unix: (if self.id == "alpha" { 1000 } else { 500 }) + i as i64,
                        timestamp_display: "now".to_string(),
                        thumbnail_path: self.thumb.clone(),
                        is_unread: false,
                        is_highlighted: false,
                        target_url: format!("https://example.org/{}/{i}", self.id),
                        ..Default::default()
                    })
                    .collect()
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                CorePluginOutcome::none()
            }

            fn on_event(
                &mut self,
                ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                if let PluginEvent::KeybindAction(act) = event
                    && act == scry_core::STREAM_ACTION_REFRESH
                    && let Some(tid) = ctx.active_tab
                {
                    self.refreshed.push(tid);
                }
                CorePluginOutcome::none()
            }
        }

        impl PluginView<UfTestPlugin> for UfTestView {
            type ViewMessage = ();

            fn view<'a>(
                &'a self,
                core: &'a UfTestPlugin,
                _tab_id: TabId,
                _route: &UfRoute,
                _snap: PluginSnapshot<'a, UfRoute, ()>,
                _ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<()>> {
                iced::widget::text(core.id).boxed()
            }
        }

        // 1. VirtualStreamController::handle_stream_keybind emits non-empty Tasks for align & scroll actions
        {
            let mut ctrl = VirtualStreamController::<()>::new();
            ctrl.stream.viewport_height = 500.0;
            for act in [
                scry_core::STREAM_ACTION_ALIGN_TOP,
                scry_core::STREAM_ACTION_ALIGN_BOTTOM,
                scry_core::STREAM_ACTION_SCROLL_UP,
                scry_core::STREAM_ACTION_SCROLL_DOWN,
                scry_core::STREAM_ACTION_PAGE_UP,
                scry_core::STREAM_ACTION_PAGE_DOWN,
            ] {
                let (_, t) = ctrl.handle_stream_keybind(
                    act,
                    5,
                    "test_scroller",
                    |idx, _| iced::widget::Id::from(format!("card_{idx}")),
                    |m| m,
                );
                assert!(
                    t.units() > 0,
                    "VirtualStreamController::handle_stream_keybind('{act}') must emit a scroll Task"
                );
            }
        }

        // 2. Iced BrowserShell UnifiedFeed end-to-end stream actions
        let sandbox = TestSandbox::new("scry_iced_uf_full_parity");
        let thumb_path = sandbox.path().join("thumb.png");
        image::RgbaImage::from_pixel(160, 120, image::Rgba([20, 80, 160, 255]))
            .save(&thumb_path)
            .expect("save png");

        let profile = ShellProfile::sandboxed("scry-iced-uf", "UF", false, &sandbox);
        let router = ViewRouter::new()
            .with_plugin((
                UfTestPlugin {
                    id: "alpha",
                    thumb: Some(MediaKey::disk(&thumb_path)),
                    refreshed: Vec::new(),
                },
                UfTestView,
            ))
            .with_plugin((
                UfTestPlugin {
                    id: "beta",
                    thumb: Some(MediaKey::disk(&thumb_path)),
                    refreshed: Vec::new(),
                },
                UfTestView,
            ));
        let (mut shell, _) = BrowserShell::new(profile, router);
        let win_id = shell.focused_window_id();

        let cid = shell
            .modify_focused_tab(TabModifyOp::AddContainer {
                parent_id: None,
                title: "Feed".to_string(),
                select: true,
            })
            .0
            .unwrap();
        let a_route = UfRoute("one".to_string());
        let a_meta = shell.plugin::<UfTestPlugin>("alpha").unwrap().route_meta(&a_route);
        let a_tid = shell
            .modify_focused_tab(TabModifyOp::AddTab {
                parent_id: Some(cid),
                title: "alpha".to_string(),
                kind: ShellTabKind::View(PluginRoute::from_typed("alpha", a_meta, &a_route).unwrap()),
                force_private: false,
                select: false,
            })
            .0
            .unwrap();
        let b_route = UfRoute("two".to_string());
        let b_meta = shell.plugin::<UfTestPlugin>("beta").unwrap().route_meta(&b_route);
        let b_tid = shell
            .modify_focused_tab(TabModifyOp::AddTab {
                parent_id: Some(cid),
                title: "beta".to_string(),
                kind: ShellTabKind::View(PluginRoute::from_typed("beta", b_meta, &b_route).unwrap()),
                force_private: false,
                select: false,
            })
            .0
            .unwrap();
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(cid)));
        let _ = shell.update(ShellMessage::DefaultView(
            DefaultViewMessage::SetContainerMode(cid, ContainerViewMode::UnifiedFeed),
        ));

        // ArrowDown & Ctrl+d must return real Iced scroll Tasks (units() > 0)!
        let scroll_down_task = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::named(DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown),
            is_input_focused: false,
        });
        assert!(scroll_down_task.units() > 0, "ArrowDown on UnifiedFeed must emit Iced scroll_by Task");

        let page_down_task = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("d", DomainKeyCode::KeyD).with_ctrl(),
            is_input_focused: false,
        });
        assert!(page_down_task.units() > 0, "Ctrl+d on UnifiedFeed must emit Iced page scroll Task");

        // Step to idx 3, record scroll_y = 260.0, press 'g' -> idx 0, then 'Ctrl+o' -> restores idx 3 & ScrollToY(260.0)!
        for _ in 0..3 {
            let _ = shell.update(ShellMessage::KeyPressed {
                window_id: win_id,
                input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
                is_input_focused: false,
            });
        }
        shell.shell_core_mut().unified_feed_stream_mut(cid, false).scroll_y = 260.0;
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("g", DomainKeyCode::KeyG),
            is_input_focused: false,
        });
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(0));

        let jb_task = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
            is_input_focused: false,
        });
        assert!(jb_task.units() > 0, "Ctrl+o JumpBack on UnifiedFeed must emit Iced scroll_to Task");
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(3));
        assert_eq!(shell.unified_feed_scroll_y(cid), Some(260.0));

        // 'e' expands focused card media; 'E' expands all 6 items; 'y' copies summary; 'w' opens external URL; 'r' refreshes children
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("E", DomainKeyCode::KeyE).with_shift(),
            is_input_focused: false,
        });
        assert_eq!(
            shell.shell_core().unified_feed_stream(cid).unwrap().expanded_media.len(),
            6
        );
        let first_key = shell
            .shell_core()
            .unified_feed_stream(cid)
            .unwrap()
            .expanded_media
            .iter()
            .next()
            .unwrap()
            .item_key;
        assert_eq!(
            shell.unified_feed_media_expansion_mode(cid, first_key),
            Some(MediaExpansionMode::Fit)
        );

        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("r", DomainKeyCode::KeyR),
            is_input_focused: false,
        });
        assert_eq!(shell.plugin::<UfTestPlugin>("alpha").unwrap().refreshed, vec![a_tid]);
        assert_eq!(shell.plugin::<UfTestPlugin>("beta").unwrap().refreshed, vec![b_tid]);

        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: win_id,
            input: KeyPressInput::char("w", DomainKeyCode::KeyW),
            is_input_focused: false,
        });
        assert_eq!(shell.shell_core().recorded_external_urls().len(), 1);
    }

    #[test]
    fn test_scry_iced_settings_route_and_pane_ids() {
        assert_eq!(SETTINGS_DETAIL_PANE_ID, "scry_settings_detail_pane");
        assert_eq!(SETTINGS_STATUS_FOOTER_ID, "scry_settings_status_footer");

        let sandbox = scry_core::TestSandbox::new("scry_iced_route_seam");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let (mut shell, _) = BrowserShell::new(profile, ViewRouter::new());
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            "scry://settings/privacy".to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        assert_eq!(shell.active_url_input(), "scry://settings/privacy");
    }

    #[test]
    fn test_standalone_launcher_iced_shell_profile_and_single_plugin_chrome() {
        let sandbox = scry_core::TestSandbox::new("scry_iced_standalone_launcher");
        let profile = ShellProfile::standalone("scry-notes", "scry Notes")
            .with_url_placeholder("Open note://slug...")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(false);
        let (shell, _) =
            BrowserShell::new_standalone(profile, (DummyNotesPlugin::default(), DummyNotesView));

        assert!(shell.profile().is_standalone);
        assert_eq!(shell.profile().toolkit_id, "iced");
        assert_eq!(shell.profile().url_placeholder, "Open note://slug...");
        assert!(
            shell
                .profile()
                .runtime_socket_path
                .ends_with("scry-notes-iced.sock")
        );
        let summaries = shell
            .shell_core()
            .router()
            .settings_summaries(shell.settings(), true);
        let sections = ordered_settings_sections(true, &summaries);
        assert!(!sections.iter().any(|id| id == "plugins"));

        type DummyBuilder = fn() -> (DummyNotesPlugin, DummyNotesView);
        let run_ptr: fn(ShellProfile, DummyBuilder) -> iced::Result = BrowserShell::run_standalone;
        let _ = run_ptr;
    }

    #[tokio::test]
    async fn test_sidebar_scrolls_to_reveal_offscreen_selected_tab() {
        use iced::advanced::graphics::core::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::{Operation, Tree, operation::Outcome};
        use iced::advanced::Layout;
        use iced::widget::operation::scrollable::AbsoluteOffset;

        let sandbox = scry_core::TestSandbox::new("iced_sidebar_offscreen_tab_scroll");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let (mut shell, _) = BrowserShell::new(profile, ViewRouter::new());

        // Open 75 tabs so the bottom tab sits well below a 600px window's sidebar viewport
        for _ in 0..74 {
            let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
        }
        let visible_ids: Vec<scry_core::TabId> = shell
            .focused_tree()
            .expect("tree")
            .flatten_visible()
            .iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(visible_ids.len(), 75);
        let first_tid = visible_ids[0];
        let last_tid = *visible_ids.last().expect("last tid");

        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(first_tid)));

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("headless renderer");
        let win_size = iced::Size::new(1200.0, 600.0);
        let limits = Limits::new(iced::Size::ZERO, win_size);
        let vp = iced::Rectangle::with_size(win_size);
        let mut tree = Tree::empty();

        let query_row_placement =
            |shell: &BrowserShell, tree: &mut Tree, tid: scry_core::TabId| -> WidgetPlacement {
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, &renderer, &limits);
                let sz = tree.size;
                let mut op = find_bounds(sidebar_tab_row_id(shell.focused_window_id(), tid));
                root.operate(
                    tree,
                    Layout::new(sz),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                match op.finish() {
                    Outcome::Some(Some(pl)) => pl,
                    other => panic!("expected sidebar row placement for {tid}, got {other:?}"),
                }
            };

        // At scroll_y = 0, first_tid is visible while last_tid is far below the sidebar viewport
        let first_pl = query_row_placement(&shell, &mut tree, first_tid);
        assert_eq!(
            compute_placement_scroll_delta_with_inset(
                &first_pl,
                ScrollAlignmentMode::CollapsedCard,
                0.0,
            ),
            None
        );
        let last_pl_before = query_row_placement(&shell, &mut tree, last_tid);
        let delta_to_last = compute_placement_scroll_delta_with_inset(
            &last_pl_before,
            ScrollAlignmentMode::CollapsedCard,
            0.0,
        )
        .expect("last_tid must initially be off-screen below sidebar viewport");
        assert!(delta_to_last > 1200.0, "expected large positive delta, got {delta_to_last}");

        // Switching to `last_tid` via `SelectPrevTab` emits a non-empty sidebar scroll Task
        let scroll_task = shell.update(ShellMessage::ShellCmd(ShellCommand::SelectPrevTab));
        assert_eq!(
            shell.focused_tree().and_then(|t| t.active_tab_id),
            Some(last_tid)
        );
        assert!(
            scroll_task.units() > 0,
            "Switching to off-screen tab must emit a sidebar scroll Task"
        );

        let pump_scroll =
            |shell: &mut BrowserShell, tree: &mut Tree, dy: f32| {
                let mut root = shell.view();
                tree.diff(&mut root);
                root.layout(tree, &renderer, &limits);
                let sz = tree.size;
                let mut op = scroll_by_offset_op(
                    sidebar_tabs_scrollable_id(shell.focused_window_id()),
                    AbsoluteOffset { x: 0.0, y: dy },
                );
                root.operate(
                    tree,
                    Layout::new(sz),
                    &vp,
                    &renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                let mut bus = iced::advanced::shell::Bus::new();
                let mut ui_shell = iced::advanced::Shell::new(
                    &iced::window::Headless,
                    iced::advanced::shell::Waker::noop(),
                    &mut bus,
                );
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
                drop(root);
                for m in bus {
                    let _ = shell.update(m);
                }
            };

        pump_scroll(&mut shell, &mut tree, delta_to_last);

        let last_pl_after = query_row_placement(&shell, &mut tree, last_tid);
        assert_eq!(
            compute_placement_scroll_delta_with_inset(
                &last_pl_after,
                ScrollAlignmentMode::CollapsedCard,
                0.0,
            ),
            None,
            "After sidebar scroll, last_tid must sit cleanly inside sidebar viewport: {last_pl_after:?}"
        );

        // Switching back to `first_tid` via `SelectNextTab` emits a negative scroll delta back to top
        let back_task = shell.update(ShellMessage::ShellCmd(ShellCommand::SelectNextTab));
        assert_eq!(
            shell.focused_tree().and_then(|t| t.active_tab_id),
            Some(first_tid)
        );
        assert!(back_task.units() > 0);
        let first_pl_scrolled = query_row_placement(&shell, &mut tree, first_tid);
        let delta_to_first = compute_placement_scroll_delta_with_inset(
            &first_pl_scrolled,
            ScrollAlignmentMode::CollapsedCard,
            0.0,
        )
        .expect("first_tid must be above viewport while scrolled to bottom");
        assert!(delta_to_first < -1200.0);
        pump_scroll(&mut shell, &mut tree, delta_to_first);
        let first_pl_restored = query_row_placement(&shell, &mut tree, first_tid);
        assert_eq!(
            compute_placement_scroll_delta_with_inset(
                &first_pl_restored,
                ScrollAlignmentMode::CollapsedCard,
                0.0,
            ),
            None,
            "After scrolling back up, first_tid must sit cleanly inside sidebar viewport"
        );
    }
}
