//! Idiomatic `egui` / `eframe` `0.37` `BrowserShell`, `ViewRouter`, and `PluginView` frontend for scry.

pub mod archive_explorer;
pub mod archive_toolbar;
pub mod auth_recovery;
pub mod catalog;
pub mod default_views;
pub mod dockable_panel;
pub(crate) mod expanded_media;
pub mod fonts;
pub mod icons;
pub mod input;
pub mod keybind_help;
pub mod media;
pub mod media_grid;
pub mod media_lightbox;
pub mod plugin;
pub mod open_tabs_search;
pub mod quick_switcher;
pub mod rich_text;
pub mod router;
pub mod screenshot;
pub mod scroll_ops;
pub mod search_bar;
pub mod settings_view;
pub mod shell;
pub mod sidebar;
pub mod theme;
pub mod toolbar;
pub mod universal_card;
pub mod virtual_stream;
pub mod x11_wm_class;

pub use scry_core::{
    AuthRecoveryAction, AuthRecoveryKind, AuthRecoveryState, CARD_MEDIA_GRID_GAP,
    CardMediaGridLayout, CardMediaGridSpec, CardMediaTileKind, CardMediaTileLayout,
    CardMediaTileSpec, CookieClass, CookieDomainSpec, CookieImportBatch, CookieImportFormat,
    CookieImportSource, CookieImportSourceOption, CookieStore, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
    DomainKey, DomainKeyCode, DomainNamedKey, FeedMediaAttachment, FeedMediaLayout, FeedQuotedCard,
    KeyModifiers, KeyPressInput, MAX_CARD_MEDIA_GRID_TILES, MAX_STREAM_JUMP_ENTRIES,
    OriginCookieJar, QuickSwitcherItem, QuickSwitcherKind, STREAM_ACTION_JUMP_BACK,
    STREAM_ACTION_JUMP_FORWARD, ShellCommand,
    SidebarTabStyle, StoredCookie, StreamJumpEntry, StreamJumpList, TabId, TestSandbox,
    UNIFIED_FEED_THUMB_MAX_BOX, compute_card_media_grid_layout, compute_cover_uv_bounds,
};
pub use scry_runtime::{
    ALL_PLUGINS_COOKIE_SCOPE, ActiveKeybindRecording, ActiveSurface, AuthRecoveryRequest,
    AuthRecoveryResolution, BYPASS_MEDIA_CONCURRENCY_CEILING, BrowserCookieImportReport,
    BrowserKind, DEFAULT_BACKGROUND_QUOTA_FLOOR, DEFAULT_KEYBIND_RECORD_TIMEOUT,
    EndpointBucketConfig, EndpointInflightHandle, EndpointMediaPermit, EndpointRateLimitConfig,
    EndpointRateLimiter, ExternalLaunchRecord, HostCapabilities, HostEffects, LogicalPanelId,
    LogicalPanelState, LogicalPanelUiAction, MediaLightboxAction, MediaLightboxItem,
    MediaLightboxRequest, MediaLightboxState, MediaLightboxZoom, PanelFrame, PluginContext,
    PluginCore, PluginEvent,
    PluginOutcome, PluginRoute, PluginRouteMeta, PluginSnapshot, PluginStateRef, PluginTask,
    PluginUpdateContext, QuickSwitcherAction, QuickSwitcherState, RateLimitWindowState,
    RecordingTarget, RenderedScreenshot,
    RequestPriority, RouterHeaderAction, RouterMessage, RuntimeWindowChrome, RuntimeWindowId,
    ScrollIntent, SettingsWindowFrame, SharedCookieStore, ShellAction, ShellBoot, ShellCore,
    ShellFocusRequest, ShellFrame, ShellProfile, ShellWorkspace, TabSearchState, WindowFrame,
    import_cookies_from_browser_dirs, import_cookies_from_browser_dirs_with_secret_provider,
    import_from_local_browsers, parse_rate_limit_headers, seed_sandbox_chromium_profile,
    seed_sandbox_gecko_profile,
};

pub use archive_explorer::show_archive_explorer;
pub use archive_toolbar::{ArchiveToolbarAction, ui_archive_toolbar_controls};
pub use auth_recovery::{AuthRecoveryBanner, AuthRecoveryBannerResponse};
pub use dockable_panel::{
    DockablePanelId, DockablePanelState, DockablePanelUiAction, panel_egui_window_id,
    panel_viewport_id,
};
pub use fonts::{
    FontPreset, FontRegion, FontStyle, add_system_fonts_auto, build_crisp_font_definitions,
    crisp_font_tweak, install_scry_fonts, set_system_fonts_auto,
};
pub use input::{focus_and_select_all_text_edit, key_press_input_from_egui, modifiers_from_egui, unfocus_all};
pub use media::{
    CardMedia, CardMediaKind, CardMediaResponse, EguiCardMedia, ExternalMediaPlayer,
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, MIN_SIDE_BY_SIDE_TEXT_WIDTH, PrivateMediaBytesLoader,
    SharedTabPrivateMedia, active_private_rendering_tab, compute_fitted_expanded_image_dims,
    compute_thumbnail_pixel_dims, forget_private_media_keys, install_scry_image_loaders,
    install_scry_image_loaders_with_registry, is_expanded_image_oversized, media_hscroll_offset,
    media_hscroll_offset_by_id_hash, media_key_to_uri, min_side_by_side_text_width,
    open_native_media_player, record_tab_private_media, set_active_private_rendering_tab,
    should_push_down_expanded_media, trilinear_mipmap_texture_options,
};
pub use toolbar::{
    record_toolbar_item_width, ui_responsive_toolbar, ui_responsive_toolbar_titled,
    ui_responsive_toolbar_titled_with_refresh, ui_toolbar_button, ui_toolbar_button_sized,
    ui_toolbar_disabled_button, ui_toolbar_filter_input, ui_toolbar_pill, ui_primary_button,
    ui_toolbar_refresh_button, ui_toolbar_toggle_button, ui_toolbar_toggle_button_sized,
};
pub use media_grid::{
    CardMediaGrid, CardMediaGridResponse, CardMediaGridTile, CardMediaTileResponse,
};
pub use media_lightbox::show_media_lightbox;
pub use plugin::{
    EguiPanelMeta, EguiViewContext, OffscreenScreenshotRenderer, PlaceholderPluginView, PluginView,
    ViewPlugin, unimplemented_route_placeholder,
};
pub use keybind_help::{render_keybind_cheat_sheet_png, show_keybind_help};
pub use quick_switcher::show_quick_switcher;
pub use rich_text::{
    CachedRichText, RenderedRichTextInspection, RichTextCache, RichTextCacheKey,
    RichTextInteraction, build_rich_text_layout_job, find_span_screen_rect, hit_test_galley_span,
    palette_rich_text_signature, rich_code_text_color, rich_pinktext_color,
    show_selectable_rich_text,
};
pub use x11_wm_class::format_wm_class_bytes;
pub use router::{
    IntoRegisteredPlugin, RegisteredPluginBundle, ViewRouter, ViewRouterMut, ViewRouterRef,
};
pub use screenshot::{
    NO_WGPU_SCREENSHOT_ERROR, OffscreenRenderOptions, is_offscreen_wgpu_available,
    render_egui_offscreen_to_png, render_egui_offscreen_with_options,
    render_unified_feed_screenshot,
};
pub use scroll_ops::{
    with_solid_vertical_scrollbar,
    DEFAULT_SCROLL_INSET, EguiScrollSurface, EguiScrollSurfaceOutput, ExpandedMediaPlacement,
    NonVirtualScrollPlan, ScrollAlignmentMode, WidgetPlacement,
    compute_expanded_media_scroll_delta, compute_expanded_media_scroll_delta_with_inset,
    compute_placement_scroll_delta, compute_placement_scroll_delta_with_inset,
    compute_placement_scroll_delta_with_options, is_rect_substantially_visible_in_viewport,
    load_known_max_scroll_y, resolve_clamped_focus_by_rects, show_virtual_uniform_grid_rows,
    store_known_max_scroll_y,
};
pub use settings_view::{
    KEYBIND_ROW_HEIGHT, KEYBIND_TRACK2_WIDTH, KEYBIND_TRACK3_GAP, KEYBIND_TRACK3_RECORD_WIDTH,
    KEYBIND_TRACK3_RESET_WIDTH, KEYBIND_TRACK3_WIDTH, PathRowInteraction,
    SETTINGS_CARD_HEADER_HEIGHT, SETTINGS_ROW_STACK_BREAKPOINT, SETTINGS_STATUS_FOOTER_HEIGHT,
    SETTINGS_TOP_NAV_BREAKPOINT, render_settings_section_spec, ui_settings_badge_spec,
    ui_settings_button, ui_settings_button_spec, ui_settings_card, ui_settings_danger_button,
    ui_settings_disabled_button, ui_settings_path_row_controls, ui_settings_pill,
    ui_settings_reset_chip, ui_settings_row, ui_settings_surface, ui_settings_toggle_button,
    ui_settings_toggle_row,
};
pub use shell::{
    BrowserShell, EguiWindowChrome, KeybindRecordingState, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH,
};
pub use sidebar::{sidebar_rename_input_id, sidebar_tab_row_rect, sidebar_url_input_id};
pub use theme::{
    AppPalette, BODY_LINE_HEIGHT_FACTOR, CustomColorsExt, DARK_PALETTE, EguiPalette,
    EguiTextMeasurer, LIGHT_PALETTE, apply_palette_to_style, apply_scroll_prefs_to_style,
    apply_scroll_settings_to_style, apply_typography_to_style, apply_typography_with_size_to_style,
    body_line_height, color32_to_hex, contrast_text_on_color, contrast_text_on_highlight,
    hex_to_color32, palette_to_visuals, resolve_palette, text_selection_color,
    ui_chrome_font_sizes,
};
pub use universal_card::{
    CardMediaSpec, CardOuterWidth, CardPadding, CardWidthMode, CollapsedCardStubSpec,
    CollapsibleBodyResponse, DEFAULT_COLLAPSED_STUB_EXPAND_LABEL,
    DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL, DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
    DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL, HeaderItemSpec, MIN_NESTED_CARD_WIDTH_PX,
    MULTI_MEDIA_ITEM_GAP, NESTED_CARD_RAIL_INDENT, NESTED_CARD_RAIL_INDENT_PX,
    NESTED_CARD_RAIL_OVERHEAD_PX, NESTED_CARD_RAIL_WIDTH, NestedCardRailResponse,
    NestedCardWidthTree, UniversalCard, UniversalCardResponse, UniversalCardSpec, WrappedPillsSpec,
    card_padding_to_margin, card_rect_by_id, child_nested_avail_width, compute_egui_card_geometry,
    compute_egui_card_width, compute_nested_card_outer_width, mark_card_pointer_consumed,
    mark_middle_press_consumed, mark_middle_reserved_for_autoscroll, nested_card_rail_color,
    nested_card_rail_overhead, note_inner_response_consumption, reset_card_interaction_flags,
    resolve_card_outer_width, resolve_nested_tree_outer_widths, show_collapsible_body,
    show_nested_card_rail, show_nested_card_rail_with_indent, universal_card_action_button,
    universal_card_clickable_pill, universal_card_colored_pill, universal_card_pill,
    universal_card_select_checkbox_toggled, was_card_pointer_consumed, was_middle_press_consumed,
    was_middle_reserved_for_autoscroll,
};
pub use virtual_stream::{
    CardSlotRects, EguiVirtualStreamState, MiddleClickAutoScroll, compute_egui_stream_geometry_key,
    has_physical_wheel_event,
};

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{NavAction, PluginTabStore, ThemePreset};
    use scry_runtime::{
        ClipboardPayload, ClipboardReadKind, ClipboardReadRequest, FileDialogRequest,
        SettingsEvent, ShellSettingsMessage,
    };
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct DemoRoute {
        slug: String,
    }

    #[derive(Debug, Clone)]
    enum DemoMsg {
        AsyncDone(String),
        ReplaceSlug(String),
        SetTabBadge(TabId, scry_core::TabBadge),
        WriteClip(String),
        ReadClip,
        ClipRead(Option<String>),
        PickFile,
        FilePicked(Option<std::path::PathBuf>),
    }

    #[derive(Default)]
    struct DemoCore {
        async_value: Option<String>,
        clip_read_value: Option<String>,
        picked_files: Vec<Option<std::path::PathBuf>>,
    }

    impl PluginCore for DemoCore {
        type Route = DemoRoute;
        type Settings = ();
        type Message = DemoMsg;
        type TabState = ();

        fn id(&self) -> &'static str {
            "demo"
        }

        fn name(&self) -> &'static str {
            "Demo Plugin"
        }

        fn settings(&self) -> Self::Settings {}

        fn apply_settings(&mut self, _: Self::Settings, _: &mut PluginTabStore<Self::TabState>) {}

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("demo://{}", route.slug)),
                default_title: format!("Demo: {}", route.slug),
                icon: "🧪".to_string(),
                display_type: "Demo".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("demo://")?;
            let s = slug.to_string();
            let task = PluginTask::perform(async move { format!("loaded:{s}") }, DemoMsg::AsyncDone);
            Some((
                NavAction::FocusOrOpen {
                    route: DemoRoute {
                        slug: slug.to_string(),
                    },
                    title: format!("Demo: {slug}"),
                    focus: true,
                },
                task,
            ))
        }

        fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
            vec![(
                "Demo Home".to_string(),
                DemoRoute {
                    slug: "home".to_string(),
                },
            )]
        }

        fn update(
            &mut self,
            ctx: PluginUpdateContext,
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
            msg: Self::Message,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            match msg {
                DemoMsg::AsyncDone(v) => {
                    self.async_value = Some(v);
                    PluginOutcome::none()
                }
                DemoMsg::ReplaceSlug(slug) => PluginOutcome::none().with_nav(
                    ctx.active_tab,
                    NavAction::ReplaceActive {
                        title: format!("Demo: {slug}"),
                        route: DemoRoute { slug },
                    },
                ),
                DemoMsg::SetTabBadge(tid, badge) => PluginOutcome::none().with_badge(tid, badge),
                DemoMsg::WriteClip(s) => {
                    PluginOutcome::none().with_clipboard(ClipboardPayload::Text(s))
                }
                DemoMsg::ReadClip => PluginOutcome::none().with_clipboard_read(
                    ClipboardReadRequest::new(ClipboardReadKind::Text, |d| DemoMsg::ClipRead(d.text)),
                ),
                DemoMsg::ClipRead(v) => {
                    self.clip_read_value = v;
                    PluginOutcome::none()
                }
                DemoMsg::PickFile => PluginOutcome::none().with_file_dialog(
                    FileDialogRequest::open_file("Pick", None, "All", ["*"], DemoMsg::FilePicked),
                ),
                DemoMsg::FilePicked(p) => {
                    self.picked_files.push(p);
                    PluginOutcome::none()
                }
            }
        }

        fn init(
            &mut self,
            _ctx: &PluginContext,
            _settings: Self::Settings,
            _tabs: &mut PluginTabStore<Self::TabState>,
        ) -> PluginTask<Self::Message> {
            PluginTask::none()
        }
    }

    #[test]
    fn test_shell_boot_visuals_theme_override_sidebar_lock_and_async_effects() {
        let sandbox = TestSandbox::new("egui_shell_boot_visuals");
        let profile = ShellProfile::sandboxed("demo-app", "Demo App", true, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);

        assert_eq!(shell.profile().toolkit_id, "egui");
        assert!(
            shell
                .profile()
                .runtime_socket_path
                .to_string_lossy()
                .ends_with("demo-app-egui.sock")
        );

        // Configure global Dark theme + Light plugin override for "demo", with sidebar lock ON
        let _ = shell.settings_mut().set_global_theme("dark");
        let _ = shell.settings_mut().set_plugin_theme_override(
            "demo",
            Some(ThemePreset::Light.id().to_string()),
        );
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleKeepSidebarGlobal(true),
            false,
        ));

        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        assert_eq!(
            shell.sidebar_palette().bg_base,
            DARK_PALETTE.bg_base,
            "sidebar must stay locked to global Dark theme when keep_sidebar_global_theme = true"
        );
        assert_eq!(
            shell.content_palette().bg_base,
            LIGHT_PALETTE.bg_base,
            "content pane must use active plugin's Light PluginThemeOverride"
        );

        // Unlock sidebar global theme -> sidebar adopts active plugin's Light override too
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleKeepSidebarGlobal(false),
            false,
        ));
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(shell.sidebar_palette().bg_base, LIGHT_PALETTE.bg_base);

        // Navigate to demo://alpha -> triggers async PluginTask; drain on next frame!
        shell.submit_url("demo://alpha");
        std::thread::sleep(std::time::Duration::from_millis(20));
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(
            shell
                .plugin::<DemoCore>("demo")
                .and_then(|c| c.async_value.as_deref()),
            Some("loaded:alpha")
        );

        // Sandboxed clipboard write + read + sandboxed file dialog (returns None without OS dialog)
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::WriteClip("hello-egui".to_string()));
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::ReadClip);
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::PickFile);
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        let demo = shell.plugin::<DemoCore>("demo").expect("demo core");
        assert_eq!(demo.clip_read_value.as_deref(), Some("hello-egui"));
        assert_eq!(demo.picked_files, vec![None]);
    }

    #[test]
    fn test_sidebar_tst_drag_and_drop_route_history_rolled_up_badges_and_closed_undo() {
        use scry_core::TabBadge;

        let sandbox = TestSandbox::new("egui_tst_dnd_history_badges");
        let profile = ShellProfile::sandboxed("demo-tst", "Demo TST", true, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let base_input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };

        shell.run_headless_frame(&ctx, base_input());
        let wid = shell.workspace().focused_id().expect("primary window");
        let home_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("home tid");

        // 1. In-place route replacement records RouteHistory (`◀` Back / `▶` Forward)
        shell.send_plugin_message::<DemoCore>("demo", DemoMsg::ReplaceSlug("step2".to_string()));
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.active_url_input(), "demo://step2");
        assert!(shell.focused_tree().expect("tree").can_go_back(home_tid));

        shell.navigate_back();
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.active_url_input(), "demo://home");
        assert!(shell.focused_tree().expect("tree").can_go_forward(home_tid));

        shell.navigate_forward();
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.active_url_input(), "demo://step2");

        // 2. Open two sibling root tabs via ExternalOpen and reparent via pointer drag-and-drop!
        shell.handle_external_open(scry_core::ExternalOpenRequest {
            urls: vec!["demo://alpha".to_string(), "demo://beta".to_string()],
            ..Default::default()
        });
        shell.run_headless_frame(&ctx, base_input());

        let flat_before = shell.focused_tree().expect("tree").flatten_visible();
        let alpha_tid = flat_before
            .iter()
            .find(|i| i.title.contains("alpha"))
            .expect("alpha tab")
            .id;
        let beta_tid = flat_before
            .iter()
            .find(|i| i.title.contains("beta"))
            .expect("beta tab")
            .id;

        let alpha_rect = sidebar_tab_row_rect(&ctx, wid, alpha_tid).expect("alpha row rect");
        let beta_rect = sidebar_tab_row_rect(&ctx, wid, beta_tid).expect("beta row rect");
        let drag_start = egui::pos2(beta_rect.center().x, beta_rect.center().y);
        let drop_into_alpha = egui::pos2(alpha_rect.center().x, alpha_rect.center().y);

        // Press on beta row -> drag onto center of alpha row -> release (`SubtreeDropPos::Into(alpha_tid)`)
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(drag_start),
                    egui::Event::PointerButton {
                        pos: drag_start,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(drop_into_alpha)],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: drop_into_alpha,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );

        assert_eq!(
            shell
                .focused_tree()
                .and_then(|t| t.get_node(beta_tid))
                .and_then(|n| n.parent_id),
            Some(alpha_tid),
            "dragging beta row onto center of alpha row must reparent beta under alpha"
        );

        // 3. Rolled-up TabBadge across collapsed parent branch
        shell.send_plugin_message::<DemoCore>(
            "demo",
            DemoMsg::SetTabBadge(
                beta_tid,
                TabBadge {
                    primary_count: 5,
                    highlight_count: 2,
                    highlight_label: Some("(You)".to_string()),
                    alert_label: None,
                },
            ),
        );
        shell.execute_shell_command(Some(wid), ShellCommand::SelectPrevTab);
        // Collapse alpha_tid so beta_tid's badge rolls up onto alpha_tid!
        let fx = shell
            .workspace_mut()
            .modify_tab(wid, scry_core::TabModifyOp::ToggleCollapse(alpha_tid));
        shell.commit(fx);
        shell.run_headless_frame(&ctx, base_input());

        let flat_collapsed = shell.focused_tree().expect("tree").flatten_visible();
        let alpha_flat = flat_collapsed
            .iter()
            .find(|i| i.id == alpha_tid)
            .expect("collapsed alpha");
        assert!(alpha_flat.is_collapsed);
        assert_eq!(alpha_flat.total_primary_count, 5);
        assert_eq!(alpha_flat.total_highlight_count, 2);

        // 4. Close alpha subtree -> stashes ClosedTabEntry -> ReopenClosedTab restores subtree!
        shell.close_tab_by_id(alpha_tid);
        shell.run_headless_frame(&ctx, base_input());
        assert!(shell.focused_tree().expect("tree").get_node(alpha_tid).is_none());
        assert_eq!(shell.workspace().closed_history(Some(wid)).tabs.len(), 1);

        shell.execute_shell_command(Some(wid), ShellCommand::ReopenClosedTab);
        shell.run_headless_frame(&ctx, base_input());
        assert!(shell.focused_tree().expect("tree").get_node(alpha_tid).is_some());
        assert!(shell.focused_tree().expect("tree").get_node(beta_tid).is_some());

        // 5. Expand alpha_tid and click beta_tid's right-aligned `'✕'` close button in the tab tree!
        let fx_expand = shell
            .workspace_mut()
            .modify_tab(wid, scry_core::TabModifyOp::ToggleCollapse(alpha_tid));
        shell.commit(fx_expand);
        shell.run_headless_frame(&ctx, base_input());
        let beta_row_rect = crate::sidebar::sidebar_tab_row_rect(&ctx, wid, beta_tid)
            .expect("expanded beta_tid row rect");
        let close_btn_pos = egui::pos2(beta_row_rect.max.x - 10.0, beta_row_rect.center().y);
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(close_btn_pos),
                    egui::Event::PointerButton {
                        pos: close_btn_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: close_btn_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        assert!(
            shell.focused_tree().expect("tree").get_node(beta_tid).is_none(),
            "clicking '✕' button on tab row must close beta_tid"
        );
        assert!(
            shell.focused_tree().expect("tree").get_node(alpha_tid).is_some(),
            "closing beta_tid via '✕' must leave parent alpha_tid open"
        );
    }

    #[test]
    fn test_private_tab_private_window_media_eviction_and_tearoff_multi_viewport() {
        use scry_core::MediaKey;
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::io::Cursor;

        let sandbox = TestSandbox::new("egui_private_isolation_and_viewports");
        let profile = ShellProfile::sandboxed("demo-priv", "Demo Priv", true, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);

        // Open a normal second tab and tear it off into a secondary window (`show_viewport_immediate`)
        shell.handle_external_open(scry_core::ExternalOpenRequest {
            urls: vec!["demo://torn-off".to_string()],
            ..Default::default()
        });
        let torn_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("torn tid");
        shell.move_tab_subtree_to_new_window(torn_tid);
        assert_eq!(shell.workspace().len(), 2);

        // Open a PrivateWindow and store ephemeral private bytes in MediaStore
        shell.execute_shell_command(None, ShellCommand::NewPrivateWindow);
        assert_eq!(shell.workspace().len(), 3);
        let priv_wid = shell.workspace().focused_id().expect("priv wid");
        assert!(
            shell
                .workspace()
                .window(priv_wid)
                .expect("priv win")
                .is_private_window()
        );
        shell.submit_url("demo://secret-topic");

        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([250, 40, 90, 255])))
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .expect("encode png");
        let ephem_key = MediaKey::ephemeral("priv_thread/999.png");
        shell
            .media_store_mut()
            .store_private_bytes(&ephem_key, png_bytes.clone());

        // Verify `PrivateMediaBytesLoader` serves `private://priv_thread/999.png` from RAM
        let loaded = ctx
            .try_load_bytes("private://priv_thread/999.png")
            .expect("load private:// bytes");
        match loaded {
            egui::load::BytesPoll::Ready { bytes, .. } => {
                assert_eq!(&*bytes, png_bytes.as_slice());
            }
            egui::load::BytesPoll::Pending { .. } => panic!("expected immediate Ready bytes"),
        }

        // Render full multi-viewport frame (primary + torn-off secondary + PrivateWindow)
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        // Persisted session JSON on disk must exclude PrivateWindow & PrivateTabs!
        let session_raw = std::fs::read_to_string(shell.profile().session_file_path())
            .expect("persisted session file");
        assert!(
            !session_raw.contains("secret-topic"),
            "PrivateWindow route must never leak into tab_tree_session.json"
        );
        assert!(session_raw.contains("torn-off"));

        // Close the PrivateWindow -> triggers `all_private_closed` -> clears MediaStore AND `ctx.forget_image`!
        let close_fx = shell.workspace_mut().close_window(priv_wid);
        assert!(close_fx.all_private_closed);
        shell.commit(close_fx);
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        assert!(!shell.media_store().has_private_bytes(&ephem_key));
        assert!(
            ctx.try_load_bytes("private://priv_thread/999.png").is_err(),
            "ctx.forget_image must purge cached private:// bytes upon PrivateWindow close!"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_egui_vs_iced_socket_ipc_isolation_into_live_browser_shell() {
        use scry_core::ExternalOpenRequest;
        use scry_runtime::{bind_ipc_listener, try_forward_for_profile};

        let sandbox = TestSandbox::new("egui_shell_live_ipc_isolation");
        let iced_prof = ShellProfile::multi_plugin("scry", "scry")
            .with_toolkit_id("iced")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);
        let egui_prof = ShellProfile::multi_plugin("scry", "scry")
            .with_toolkit_id("egui")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);

        // Bind an iced listener on `scry-iced.sock` alongside a live `scry_egui::BrowserShell` on `scry-egui.sock`
        let iced_listener = bind_ipc_listener(&iced_prof.runtime_socket_path)
            .await
            .expect("bind iced socket");

        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(egui_prof.clone(), router);
        shell.start_ipc_listener();

        // Wait briefly for background listener task to bind `scry-egui.sock`
        for _ in 0..50 {
            if egui_prof.runtime_socket_path.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(egui_prof.runtime_socket_path.exists());

        // Forward URL to `egui` instance -> accepted by `scry-egui.sock`, opens tab on headless frame!
        let egui_prof_send = egui_prof.clone();
        let forwarded_egui = tokio::task::spawn_blocking(move || {
            try_forward_for_profile(
                &egui_prof_send,
                &ExternalOpenRequest {
                    urls: vec!["demo://via-egui-ipc".to_string()],
                    ..Default::default()
                },
            )
        })
        .await
        .expect("join egui ipc sender");
        assert!(forwarded_egui);

        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let ctx = egui::Context::default();
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(shell.active_url_input(), "demo://via-egui-ipc");

        // Forward URL to `iced` instance -> goes strictly to `scry-iced.sock`, leaving `scry-egui` untouched!
        let iced_prof_send = iced_prof.clone();
        let send_iced = tokio::task::spawn_blocking(move || {
            try_forward_for_profile(
                &iced_prof_send,
                &ExternalOpenRequest {
                    urls: vec!["demo://via-iced-ipc".to_string()],
                    ..Default::default()
                },
            )
        });
        let got_iced = iced_listener.next_request().await.expect("iced recv");
        assert!(send_iced.await.expect("join iced sender"));
        assert_eq!(got_iced.urls, vec!["demo://via-iced-ipc".to_string()]);

        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert_eq!(
            shell.active_url_input(),
            "demo://via-egui-ipc",
            "iced IPC traffic must never cross into scry-egui"
        );
    }

    #[test]
    fn test_universal_card_width_modes_collapsible_body_and_recursive_nested_cards() {
        use std::borrow::Cow;

        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));

        let short_spec = UniversalCardSpec {
            header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("#100"),
                font_size: 12.0,
                horizontal_padding: 8.0,
            }],
            body_text: Some(Cow::Borrowed("Short body.")),
            ..UniversalCardSpec::default()
        };
        let wide_spec = UniversalCardSpec {
            header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("#101"),
                font_size: 12.0,
                horizontal_padding: 8.0,
            }],
            body_text: Some(Cow::Borrowed(
                "A much longer single-line paragraph that stretches natural Tight card width considerably wider across the stream.",
            )),
            ..UniversalCardSpec::default()
        };

        let mut short_w = 0.0;
        let mut wide_w = 0.0;
        let mut fixed_w = 0.0;
        let mut expand_w = 0.0;
        let mut collapsed_card_h = 0.0;
        let mut expanded_card_h = 0.0;
        let mut parent_clicked = false;
        let mut child_clicked = false;
        let mut child_rect = egui::Rect::NOTHING;

        let render_pass = |ctx: &egui::Context,
                           raw: egui::RawInput,
                           body_expanded: bool,
                           short_w: &mut f32,
                           wide_w: &mut f32,
                           fixed_w: &mut f32,
                           expand_w: &mut f32,
                           card_h_out: &mut f32,
                           parent_clicked: &mut bool,
                           child_clicked: &mut bool,
                           child_rect_out: &mut egui::Rect| {
            let mut out = ctx.run_ui(raw, |ui| {
                reset_card_interaction_flags(ui.ctx());
                egui::CentralPanel::default().show(ui, |ui| {
                    let r_short = UniversalCard::new(0, &DARK_PALETTE)
                        .width_mode(CardWidthMode::Tight, 760.0, Some(&short_spec))
                        .header_left(|ui| universal_card_pill(ui, "#100", &DARK_PALETTE))
                        .body(|ui| {
                            ui.label("Short body.");
                        })
                        .show(ui);
                    *short_w = r_short.card_rect.width();

                    let r_wide = UniversalCard::new(1, &DARK_PALETTE)
                        .width_mode(CardWidthMode::Tight, 760.0, Some(&wide_spec))
                        .matched(true)
                        .header_left(|ui| universal_card_pill(ui, "#101", &DARK_PALETTE))
                        .body(|ui| {
                            ui.label("A much longer single-line paragraph that stretches natural Tight card width considerably wider across the stream.");
                        })
                        .show(ui);
                    *wide_w = r_wide.card_rect.width();

                    let r_fixed = UniversalCard::new(2, &DARK_PALETTE)
                        .width_mode(CardWidthMode::Fixed, 520.0, None)
                        .focused(true)
                        .body(|ui| {
                            ui.label("Fixed width card.");
                        })
                        .show(ui);
                    *fixed_w = r_fixed.card_rect.width();

                    let tall_lines = (0..18)
                        .map(|i| format!("Line {i}: collapsible content row inside UniversalCard"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let r_parent = UniversalCard::new(3, &DARK_PALETTE)
                        .width_mode(CardWidthMode::Expand, 0.0, None)
                        .sense_click(true)
                        .semantic_border(Some((DARK_PALETTE.accent_orange, 2.0)))
                        .header_right(|ui| {
                            let _ = universal_card_action_button(ui, "Open →", true, &DARK_PALETTE);
                        })
                        .collapsible_body(
                            egui::Id::unique("tall_body_card_3"),
                            64.0,
                            body_expanded,
                            |ui| {
                                ui.label(&tall_lines);
                            },
                        )
                        .extra_children(|ui| {
                            let r_child = UniversalCard::new(0, &DARK_PALETTE)
                                .compact(true)
                                .sense_click(true)
                                .header_left(|ui| {
                                    universal_card_pill(ui, "Nested Reply", &DARK_PALETTE);
                                })
                                .body(|ui| {
                                    ui.label("Inline nested child card.");
                                })
                                .show(ui);
                            *child_rect_out = r_child.card_rect;
                            if r_child.clicked {
                                *child_clicked = true;
                            }
                        })
                        .show(ui);
                    *expand_w = r_parent.card_rect.width();
                    *card_h_out = r_parent.card_rect.height();
                    if r_parent.clicked {
                        *parent_clicked = true;
                    }
                });
            });
            out.textures_delta.clear();
        };

        render_pass(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            false,
            &mut short_w,
            &mut wide_w,
            &mut fixed_w,
            &mut expand_w,
            &mut collapsed_card_h,
            &mut parent_clicked,
            &mut child_clicked,
            &mut child_rect,
        );

        assert!(
            short_w < wide_w && wide_w <= 760.5,
            "Tight mode must shrink short card ({short_w}) narrower than wide card ({wide_w}) within max_card_width"
        );
        assert!(
            (fixed_w - 520.0).abs() <= 1.5,
            "Fixed mode must lay out at 520px (got {fixed_w})"
        );
        assert!(
            expand_w > 1100.0,
            "Expand mode must fill available stream width (got {expand_w})"
        );

        // Expand collapsible body first so nested child card settles at its expanded position
        render_pass(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            true,
            &mut short_w,
            &mut wide_w,
            &mut fixed_w,
            &mut expand_w,
            &mut expanded_card_h,
            &mut parent_clicked,
            &mut child_clicked,
            &mut child_rect,
        );

        // Now click the nested child card at its settled rect!
        let click_pos = child_rect.center();
        render_pass(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            true,
            &mut short_w,
            &mut wide_w,
            &mut fixed_w,
            &mut expand_w,
            &mut expanded_card_h,
            &mut parent_clicked,
            &mut child_clicked,
            &mut child_rect,
        );
        render_pass(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            true,
            &mut short_w,
            &mut wide_w,
            &mut fixed_w,
            &mut expand_w,
            &mut expanded_card_h,
            &mut parent_clicked,
            &mut child_clicked,
            &mut child_rect,
        );

        assert!(
            expanded_card_h > collapsed_card_h + 120.0,
            "Expanding tall collapsible body must grow card height ({collapsed_card_h} -> {expanded_card_h})"
        );
        assert!(
            child_clicked && !parent_clicked,
            "Clicking nested child UniversalCard must fire child click without bubbling to parent card"
        );
    }

    #[test]
    fn test_card_media_mipmaps_zoom_hscroll_zero_http_and_per_private_tab_eviction() {
        use scry_core::{MediaExpansionMode, MediaKey};
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::io::Cursor;

        // 1. Hardware trilinear mipmap TextureOptions verification
        let opts = trilinear_mipmap_texture_options();
        assert_eq!(opts.magnification, egui::TextureFilter::Linear);
        assert_eq!(opts.minification, egui::TextureFilter::Linear);
        assert_eq!(opts.mipmap_mode, Some(egui::TextureFilter::Linear));

        let encode_png = |w: u32, h: u32, color: [u8; 4]| -> Vec<u8> {
            let mut bytes = Vec::new();
            image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(color)))
                .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
                .expect("encode png");
            bytes
        };

        // 2. Zero HTTP loader + Thumbnail <-> Fit <-> 1:1 media-scoped horizontal ScrollArea
        struct MediaDemoView;
        impl PluginView<DemoCore> for MediaDemoView {
            fn ui(
                &mut self,
                ui: &mut egui::Ui,
                _core: &DemoCore,
                tab_id: TabId,
                route: &DemoRoute,
                snap: PluginSnapshot<'_, DemoRoute, ()>,
                ctx: &EguiViewContext<'_>,
                _emit: &mut dyn FnMut(DemoMsg),
            ) {
                let ephem = MediaKey::ephemeral(format!("{}/pic.png", route.slug));
                let _ = CardMedia::for_item(1)
                    .tab_id(Some(tab_id))
                    .thumbnail(ephem.clone())
                    .full_media(ephem)
                    .natural_dims(Some((64, 64)))
                    .show(ui, snap.media, &ctx.palette);
            }
        }

        let sandbox = TestSandbox::new("egui_card_media_zoom_and_priv_evict");
        let thumb_path = sandbox.path().join("thumb_100x80.png");
        let full_path = sandbox.path().join("full_1400x900.png");
        std::fs::write(&thumb_path, encode_png(100, 80, [80, 120, 200, 255])).expect("write thumb");
        std::fs::write(&full_path, encode_png(1400, 900, [40, 180, 120, 255])).expect("write full");

        let profile = ShellProfile::sandboxed("demo-media", "Demo Media", true, &sandbox);
        let router = ViewRouter::new().with_core_and_view(DemoCore::default(), MediaDemoView);
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);

        // Remote HTTP URIs must NEVER be supported by egui loaders (all network I/O stays in ChanClient)
        assert!(
            matches!(
                ctx.try_load_bytes("https://example.com/remote.png"),
                Err(
                    egui::load::LoadError::NoMatchingBytesLoader
                        | egui::load::LoadError::NotSupported
                )
            ),
            "egui_extras http loader must remain strictly disabled"
        );

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));
        let thumb_key = MediaKey::disk(&thumb_path);
        let full_key = MediaKey::disk(&full_path);

        let mut mode = MediaExpansionMode::Thumbnail;

        let step_media_card =
            |events: Vec<egui::Event>, mode: &mut MediaExpansionMode| -> (f32, CardMediaResponse) {
                let cur_mode = *mode;
                let store = shell.media_store();
                let mut card_w = 0.0;
                let mut media_resp = CardMediaResponse::default();
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        reset_card_interaction_flags(ui.ctx());
                        egui::CentralPanel::default().show(ui, |ui| {
                            let inner_max_w = 600.0;
                            let max_exp_h = 500.0;
                            let cm = CardMedia::for_item(42)
                                .thumbnail(thumb_key.clone())
                                .full_media(full_key.clone())
                                .thumbnail_dims(Some((100, 80)))
                                .natural_dims(Some((1400, 900)))
                                .expansion_mode(cur_mode)
                                .layout_bounds(inner_max_w, max_exp_h);
                            let push_down = cm.should_push_down(store);
                            let c_resp = UniversalCard::new(0, &DARK_PALETTE)
                                .width_mode(CardWidthMode::Fixed, 632.0, None)
                                .media(push_down, |ui| {
                                    media_resp = cm.show(ui, store, &DARK_PALETTE);
                                })
                                .body(|ui| {
                                    ui.label("Post body alongside or beneath media.");
                                })
                                .show(ui);
                            card_w = c_resp.card_rect.width();
                        });
                    },
                );
                out.textures_delta.clear();
                let mut next_mode = cur_mode;
                if media_resp.toggle_zoom_clicked {
                    next_mode = match cur_mode {
                        MediaExpansionMode::FullResolution => MediaExpansionMode::Fit,
                        _ => MediaExpansionMode::FullResolution,
                    };
                } else if media_resp.toggle_expand_clicked {
                    next_mode = if cur_mode.is_expanded() {
                        MediaExpansionMode::Thumbnail
                    } else {
                        MediaExpansionMode::Fit
                    };
                }
                *mode = next_mode;
                (card_w, media_resp)
            };

        // Initial Thumbnail pass
        let (_, last_media_resp) = step_media_card(Vec::new(), &mut mode);
        assert_eq!(mode, MediaExpansionMode::Thumbnail);
        assert!(!last_media_resp.hscroll_active);
        assert!(last_media_resp.rect.width() <= 130.0);

        // Left-click thumbnail -> expands to Fit
        let thumb_center = last_media_resp.rect.center();
        let _ = step_media_card(
            vec![
                egui::Event::PointerMoved(thumb_center),
                egui::Event::PointerButton {
                    pos: thumb_center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut mode,
        );
        let _ = step_media_card(
            vec![
                egui::Event::PointerMoved(thumb_center),
                egui::Event::PointerButton {
                    pos: thumb_center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut mode,
        );
        assert_eq!(mode, MediaExpansionMode::Fit);

        // Settle Fit layout -> `[1:1]` button must appear because 1400x900 > 600x500
        let (_, fit_resp) = step_media_card(Vec::new(), &mut mode);
        let zoom_btn_rect = fit_resp
            .zoom_button_rect
            .expect("[1:1] zoom button rect on oversized Fit image");

        // Click `[1:1]` overlay button -> switches to FullResolution with media-scoped horizontal ScrollArea!
        let zoom_center = zoom_btn_rect.center();
        let _ = step_media_card(
            vec![
                egui::Event::PointerMoved(zoom_center),
                egui::Event::PointerButton {
                    pos: zoom_center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut mode,
        );
        let _ = step_media_card(
            vec![
                egui::Event::PointerMoved(zoom_center),
                egui::Event::PointerButton {
                    pos: zoom_center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut mode,
        );
        assert_eq!(mode, MediaExpansionMode::FullResolution);

        // Render FullResolution frame -> hscroll_active is true AND outer UniversalCard stays <= 632px!
        let (last_card_w, full_resp) = step_media_card(Vec::new(), &mut mode);
        assert!(full_resp.hscroll_active);
        assert!(
            last_card_w <= 634.0,
            "1:1 horizontal ScrollArea must stay scoped to media slot without stretching card width (got {last_card_w})"
        );

        // Left-click 1:1 image (away from [Fit] button) -> collapses back to Thumbnail!
        let img_left_pt = egui::pos2(full_resp.rect.min.x + 24.0, full_resp.rect.min.y + 40.0);
        let _ = step_media_card(
            vec![
                egui::Event::PointerMoved(img_left_pt),
                egui::Event::PointerButton {
                    pos: img_left_pt,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut mode,
        );
        let _ = step_media_card(
            vec![
                egui::Event::PointerMoved(img_left_pt),
                egui::Event::PointerButton {
                    pos: img_left_pt,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut mode,
        );
        assert_eq!(mode, MediaExpansionMode::Thumbnail);

        // 3. Individual PrivateTab close evicts ONLY that tab's private:// texture while another PrivateTab stays open!
        let key_a = MediaKey::ephemeral("priv_a/pic.png");
        let key_b = MediaKey::ephemeral("priv_b/pic.png");
        shell
            .media_store_mut()
            .store_private_bytes(&key_a, encode_png(16, 16, [220, 30, 60, 255]));
        shell
            .media_store_mut()
            .store_private_bytes(&key_b, encode_png(16, 16, [30, 160, 220, 255]));

        shell.handle_external_open(scry_core::ExternalOpenRequest {
            urls: vec!["demo://priv_a".to_string()],
            private_tab: true,
            ..Default::default()
        });
        let priv_tid_a = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("priv_a tab");
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        shell.handle_external_open(scry_core::ExternalOpenRequest {
            urls: vec!["demo://priv_b".to_string()],
            private_tab: true,
            ..Default::default()
        });
        let priv_tid_b = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("priv_b tab");
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        assert!(ctx.try_load_bytes("private://priv_a/pic.png").is_ok());
        assert!(ctx.try_load_bytes("private://priv_b/pic.png").is_ok());

        // Close ONLY priv_tid_a (priv_tid_b is still open, so all_private_closed == false!)
        shell.close_tab_by_id(priv_tid_a);
        shell.run_headless_frame(&ctx, egui::RawInput::default());

        assert!(!shell.media_store().has_private_bytes(&key_a));
        assert!(
            ctx.try_load_bytes("private://priv_a/pic.png").is_err(),
            "closing PrivateTab A must immediately evict private://priv_a/pic.png even while PrivateTab B stays open"
        );
        assert!(
            ctx.try_load_bytes("private://priv_b/pic.png").is_ok(),
            "PrivateTab B's private://priv_b/pic.png must remain intact while PrivateTab B is still open"
        );

        // Close priv_tid_b -> triggers AllPrivateClosed -> evicts private://priv_b/pic.png too!
        shell.close_tab_by_id(priv_tid_b);
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert!(!shell.media_store().has_private_bytes(&key_b));
        assert!(ctx.try_load_bytes("private://priv_b/pic.png").is_err());
    }

    #[test]
    fn test_virtualized_unified_feed_340_items_navigation_autoscroll_search_and_private_purge() {
        use scry_core::{ContainerViewMode, FeedItem, TabModifyOp};

        #[derive(Default)]
        struct FeedProducerCore {
            id_str: &'static str,
            name_str: &'static str,
            scheme: &'static str,
            count: usize,
        }

        impl PluginCore for FeedProducerCore {
            type Route = DemoRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id_str
            }

            fn name(&self) -> &'static str {
                self.name_str
            }

            fn settings(&self) {}

            fn apply_settings(&mut self, _: (), _: &mut PluginTabStore<()>) {}

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{}", self.scheme, route.slug)),
                    default_title: format!("{}: {}", self.name_str, route.slug),
                    icon: "📰".to_string(),
                    display_type: self.name_str.to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let prefix = format!("{}://", self.scheme);
                let slug = input.strip_prefix(&prefix)?;
                Some((
                    NavAction::FocusOrOpen {
                        route: DemoRoute {
                            slug: slug.to_string(),
                        },
                        title: format!("{}: {slug}", self.name_str),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn feed_items(
                &self,
                tab_id: TabId,
                route: &Self::Route,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                if !route.slug.contains("stream") {
                    return Vec::new();
                }
                (0..self.count)
                    .map(|i| {
                        let global_n = if self.id_str == "alpha_feed" {
                            i * 2
                        } else {
                            i * 2 + 1
                        };
                        let marker = if global_n == 210 {
                            " needle-210"
                        } else {
                            ""
                        };
                        FeedItem {
                            plugin_id: self.id_str.to_string(),
                            plugin_badge: format!("[{}]", self.name_str),
                            source_tab_id: tab_id,
                            source_label: route.slug.clone(),
                            id: format!("{}-{global_n}", self.id_str),
                            author: Some(format!("Author {global_n}")),
                            title: Some(format!("Item #{global_n}")),
                            body_summary: format!(
                                "Cross-plugin virtualized feed summary #{global_n}{marker} with multi-word content."
                            ),
                            timestamp_unix: 1_700_000_000 + (340 - global_n) as i64,
                            timestamp_display: format!("{}m ago", global_n + 1),
                            thumbnail_path: None,
                            target_url: format!("{}://item-{global_n}", self.scheme),
                            is_unread: global_n % 5 == 0,
                            is_highlighted: global_n % 17 == 0,
                            ..Default::default()
                        }
                    })
                    .collect()
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: (),
            ) -> PluginOutcome<Self::Route, ()> {
                PluginOutcome::none()
            }

            fn init(
                &mut self,
                _ctx: &PluginContext,
                _settings: (),
                _tabs: &mut PluginTabStore<()>,
            ) -> PluginTask<()> {
                PluginTask::none()
            }
        }

        let sandbox = TestSandbox::new("egui_virtual_unified_feed_340");
        let profile = ShellProfile::sandboxed("scry-feed", "scry Feed", false, &sandbox);
        let router = ViewRouter::new()
            .with_core_only(FeedProducerCore {
                id_str: "alpha_feed",
                name_str: "Alpha",
                scheme: "alpha",
                count: 170,
            })
            .with_core_only(FeedProducerCore {
                id_str: "beta_feed",
                name_str: "Beta",
                scheme: "beta",
                count: 170,
            });
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let base_input = || egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.038,
            ..Default::default()
        };

        shell.run_headless_frame(&ctx, base_input());
        let wid = shell.workspace().focused_id().expect("wid");

        // Create a Container tab and open two cross-plugin child tabs inside it (170 + 170 = 340 FeedItems!)
        let add_fx = shell.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddContainer {
                parent_id: None,
                title: "Cross Feed".to_string(),
                select: true,
            },
        );
        let cid = add_fx.affected_tab.expect("container id");
        shell.commit(add_fx);

        for child_url in ["alpha://stream", "beta://stream"] {
            let sel_fx = shell.workspace_mut().modify_tab(wid, TabModifyOp::Select(cid));
            shell.commit(sel_fx);
            shell.submit_url(child_url);
        }

        // Select the Container tab in UnifiedFeed mode
        let mut mode_fx = shell.workspace_mut().modify_tab(wid, TabModifyOp::Select(cid));
        mode_fx.merge(shell.workspace_mut().modify_tab(
            wid,
            TabModifyOp::SetContainerViewMode {
                tab_id: cid,
                mode: ContainerViewMode::UnifiedFeed,
            },
        ));
        shell.commit(mode_fx);

        // Render two frames so VirtualList measures initial visible rows
        shell.run_headless_frame(&ctx, base_input());
        shell.run_headless_frame(&ctx, base_input());

        // 1. Verify VirtualList mounts only visible + overscan rows (<< 340!)
        let mounted = shell
            .unified_feed_mounted_range(cid)
            .expect("mounted range");
        assert!(
            !mounted.is_empty() && mounted.len() < 50,
            "VirtualList must mount only visible + overscan slice out of 340 items, got {mounted:?}"
        );
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(0));

        // 2. Stream keyboard navigation: `j`, `j`, `k`
        let send_key = |shell: &mut BrowserShell, ctx: &egui::Context, key: egui::Key, shift: bool| {
            shell.run_headless_frame(
                ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            shift,
                            ..egui::Modifiers::NONE
                        },
                    }],
                    ..Default::default()
                },
            );
            shell.run_headless_frame(ctx, base_input());
        };

        send_key(&mut shell, &ctx, egui::Key::J, false);
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(1));
        send_key(&mut shell, &ctx, egui::Key::J, false);
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(2));
        send_key(&mut shell, &ctx, egui::Key::K, false);
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(1));

        // `G` jumps to bottom (index 339), `g g` multi-key chord jumps back to top (index 0)
        send_key(&mut shell, &ctx, egui::Key::G, true);
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(339));
        assert!(
            shell.unified_feed_scroll_y(cid).unwrap_or(0.0) > 5_000.0,
            "G must scroll stream to bottom"
        );

        send_key(&mut shell, &ctx, egui::Key::G, false);
        send_key(&mut shell, &ctx, egui::Key::G, false);
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(0));
        assert!(shell.unified_feed_scroll_y(cid).unwrap_or(999.0) <= 1.0);

        // 3. `Enter` opens focused item #0 (`alpha://item-0`) as a focused child tab
        send_key(&mut shell, &ctx, egui::Key::Enter, false);
        assert_eq!(shell.active_url_input(), "alpha://item-0");

        // Switch back to Container `cid` and middle-click item #1 card -> opens in BACKGROUND without auto-scroll!
        let back_fx = shell.workspace_mut().modify_tab(wid, TabModifyOp::Select(cid));
        shell.commit(back_fx);
        shell.run_headless_frame(&ctx, base_input());

        let card1_rect =
            card_rect_by_id(&ctx, crate::default_views::unified_feed_card_id(cid, 1))
                .expect("card 1 rect");
        let mid_pt = egui::pos2(card1_rect.min.x + 80.0, card1_rect.center().y);
        let tab_count_before = shell.focused_tree().expect("tree").nodes.len();

        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(mid_pt),
                    egui::Event::PointerButton {
                        pos: mid_pt,
                        button: egui::PointerButton::Middle,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(mid_pt),
                    egui::Event::PointerButton {
                        pos: mid_pt,
                        button: egui::PointerButton::Middle,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );

        assert_eq!(
            shell.focused_tree().and_then(|t| t.active_tab_id),
            Some(cid),
            "middle-clicking FeedItem card must keep Container tab active (background open)"
        );
        assert_eq!(
            shell.focused_tree().expect("tree").nodes.len(),
            tab_count_before + 1,
            "middle-clicking FeedItem card must open background child tab"
        );
        assert!(
            shell.unified_feed_autoscroll_origin(cid).is_none(),
            "middle-click auto-scroll must yield to child background-open clicks!"
        );

        // 4. Middle-click empty stream margin -> activates velocity auto-scroll, paints indicator, & clamps focus!
        let empty_stream_pt = egui::pos2(card1_rect.min.x - 8.0, 220.0);
        let out_anchor = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.038,
                events: vec![
                    egui::Event::PointerMoved(empty_stream_pt),
                    egui::Event::PointerButton {
                        pos: empty_stream_pt,
                        button: egui::PointerButton::Middle,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: empty_stream_pt,
                        button: egui::PointerButton::Middle,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        assert!(
            shell.unified_feed_autoscroll_origin(cid).is_some(),
            "middle-clicking empty stream space must anchor velocity auto-scroll"
        );
        assert!(
            !out_anchor.shapes.is_empty(),
            "active auto-scroll must paint foreground origin indicator shapes"
        );

        // Deflect pointer downward (`+360px`) for 8 frames -> velocity auto-scroll advances scroll_y & clamps focus!
        let deflect_pt = egui::pos2(empty_stream_pt.x, empty_stream_pt.y + 360.0);
        for _ in 1..=8 {
            shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    predicted_dt: 0.05,
                    events: vec![egui::Event::PointerMoved(deflect_pt)],
                    ..Default::default()
                },
            );
        }
        let scrolled_y = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
        assert!(
            scrolled_y > 600.0,
            "middle-click velocity auto-scroll must advance scroll_y (got {scrolled_y})"
        );
        assert!(
            shell.unified_feed_focused_idx(cid).unwrap_or(0) > 2,
            "user/auto scrolling must symmetrically clamp focused_idx into visible viewport"
        );

        // Escape cancels active middle-click auto-scroll!
        send_key(&mut shell, &ctx, egui::Key::Escape, false);
        assert!(shell.unified_feed_autoscroll_origin(cid).is_none());

        // 5. In-page search (`Ctrl+f` / `/`) finds `needle-210` and scrolls item 210 into view!
        shell.execute_shell_command(Some(wid), ShellCommand::OpenSearch);
        shell.run_headless_frame(&ctx, base_input());
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::Text("needle-210".to_string()),
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, base_input());
        shell.run_headless_frame(&ctx, base_input());

        assert_eq!(
            shell.unified_feed_focused_idx(cid),
            Some(210),
            "in-page search Enter must focus matching FeedItem #210"
        );

        // 6. Private Container tab UnifiedFeed state is purged immediately on close!
        shell.execute_shell_command(Some(wid), ShellCommand::NewPrivateWindow);
        let priv_wid = shell.workspace().focused_id().expect("priv wid");
        let priv_add = shell.workspace_mut().modify_tab(
            priv_wid,
            TabModifyOp::AddContainer {
                parent_id: None,
                title: "Priv Feed".to_string(),
                select: true,
            },
        );
        let priv_cid = priv_add.affected_tab.expect("priv cid");
        shell.commit(priv_add);
        shell.submit_url("alpha://priv-stream");
        let priv_sel = shell
            .workspace_mut()
            .modify_tab(priv_wid, TabModifyOp::Select(priv_cid));
        shell.commit(priv_sel);
        let priv_mode = shell.workspace_mut().modify_tab(
            priv_wid,
            TabModifyOp::SetContainerViewMode {
                tab_id: priv_cid,
                mode: ContainerViewMode::UnifiedFeed,
            },
        );
        shell.commit(priv_mode);
        shell.run_headless_frame(&ctx, base_input());
        assert!(shell.has_unified_feed_state(priv_cid));

        let close_priv = shell.workspace_mut().close_window(priv_wid);
        shell.commit(close_priv);
        shell.run_headless_frame(&ctx, base_input());
        assert!(
            !shell.has_unified_feed_state(priv_cid),
            "closing PrivateWindow/PrivateTab must purge UnifiedFeed VirtualStream state"
        );
    }

    #[test]
    fn test_settings_window_and_tab_appearance_live_keybind_capture_plugins_and_bundle_roundtrip() {
        use scry_core::{ImageScalingMode, STREAM_ACTION_BOTTOM, STREAM_ACTION_TOP};
        use scry_runtime::{KeybindDraftKey, PendingSettingsReset};

        struct StubSettingsCore {
            id_str: &'static str,
            name_str: &'static str,
            scheme: &'static str,
        }

        impl PluginCore for StubSettingsCore {
            type Route = DemoRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id_str
            }

            fn name(&self) -> &'static str {
                self.name_str
            }

            fn apply_settings(&mut self, _: (), _: &mut PluginTabStore<()>) {}

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{}", self.scheme, route.slug)),
                    default_title: format!("{}: {}", self.name_str, route.slug),
                    icon: "⚙".to_string(),
                    display_type: self.name_str.to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let prefix = format!("{}://", self.scheme);
                let slug = input.strip_prefix(&prefix)?;
                Some((
                    NavAction::FocusOrOpen {
                        route: DemoRoute {
                            slug: slug.to_string(),
                        },
                        title: format!("{}: {slug}", self.name_str),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: (),
            ) -> PluginOutcome<Self::Route, ()> {
                PluginOutcome::none()
            }

            fn init(
                &mut self,
                _ctx: &PluginContext,
                _settings: (),
                _tabs: &mut PluginTabStore<()>,
            ) -> PluginTask<()> {
                PluginTask::none()
            }
        }

        let sandbox = TestSandbox::new("egui-settings-full");
        let profile =
            ShellProfile::sandboxed("scry", "scry", false, &sandbox).with_toolkit_id("egui");

        let router = ViewRouter::new()
            .with_core_only(StubSettingsCore {
                id_str: "alpha",
                name_str: "Alpha Board",
                scheme: "alpha",
            })
            .with_core_only(StubSettingsCore {
                id_str: "beta",
                name_str: "Beta Notes",
                scheme: "beta",
            });

        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));
        let base_input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };

        // Open both SettingsWindow (`Ctrl+,` / `OpenSettings`) and `scry://settings` (`SettingsTab`)
        shell.open_settings(Some("appearance"));
        shell.open_settings_tab(Some("appearance"));
        shell.run_headless_frame(&ctx, base_input());
        assert!(shell.settings().is_window_open());

        // 1. Appearance: Custom hex color, preset loader, ImageScalingMode, & PluginThemeOverride
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetGlobalTheme("custom".to_string()),
            true,
        ));
        shell.run_headless_frame(&ctx, base_input());
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetCustomColorField {
                field: "accent".to_string(),
                value: "#ff3366".to_string(),
            },
            true,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetImageScalingMode(ImageScalingMode::DirectGpu),
            true,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetPluginThemeOverride {
                plugin_id: "alpha".to_string(),
                theme: Some("custom".to_string()),
            },
            false,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetPluginCustomColorField {
                plugin_id: "alpha".to_string(),
                field: "bg_base".to_string(),
                value: "#112233".to_string(),
            },
            false,
        ));
        shell.run_headless_frame(&ctx, base_input());

        assert_eq!(
            shell.global_palette().accent,
            egui::Color32::from_rgb(0xff, 0x33, 0x66)
        );
        assert_eq!(
            shell.settings().image_scaling_mode,
            ImageScalingMode::DirectGpu
        );
        assert_eq!(
            shell.settings().content_colors(Some("alpha")).bg_base,
            "#112233"
        );

        // 2. Keybindings: Live chord capture (`Ctrl+w` on `new_tab` strips `Ctrl+w` from `close_active_tab`!)
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("keybindings".to_string()),
            true,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("keybindings".to_string()),
            false,
        ));
        shell.run_headless_frame(&ctx, base_input());

        shell.begin_keybind_recording(KeybindDraftKey::Shell("new_tab".to_string()), true);
        assert!(shell.active_keybind_recording().is_some());

        let ctrl_mods = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: egui::Key::W,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_mods,
                }],
                ..Default::default()
            },
        );
        // Commit recording with Enter
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        assert!(shell.active_keybind_recording().is_none());
        assert_eq!(
            shell
                .settings()
                .shell_keybinds
                .get("new_tab")
                .map(Vec::as_slice),
            Some(["Ctrl+w".to_string()].as_slice())
        );
        let close_tab_seqs = shell
            .settings()
            .shell_keybinds
            .get("close_active_tab")
            .cloned()
            .unwrap_or_default();
        assert!(
            !close_tab_seqs
                .iter()
                .any(|s| s.eq_ignore_ascii_case("Ctrl+w")),
            "live chord capture must strip conflicting Ctrl+w from close_active_tab"
        );

        // Multi-chord live capture (`m g` on `bottom` must NOT strip `g` from `top`!)
        shell.begin_keybind_recording(
            KeybindDraftKey::Stream(STREAM_ACTION_BOTTOM.to_string()),
            true,
        );
        for key in [egui::Key::M, egui::Key::G, egui::Key::Enter] {
            shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            shell
                .settings()
                .stream_keybinds
                .get(STREAM_ACTION_BOTTOM)
                .map(Vec::as_slice),
            Some(["m g".to_string()].as_slice())
        );
        assert!(
            !shell
                .settings()
                .stream_keybinds
                .contains_key(STREAM_ACTION_TOP),
            "recording multi-chord `m g` must preserve default `g` on `top` without false prefix stripping"
        );

        // Escape cancels live chord capture without mutating binding
        shell.begin_keybind_recording(KeybindDraftKey::Shell("open_search".to_string()), true);
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: egui::Key::P,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl_mods,
                }],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        assert!(shell.active_keybind_recording().is_none());
        assert!(!shell.settings().shell_keybinds.contains_key("open_search"));

        // 3. Plugins: enable/disable and priority reordering
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("plugins".to_string()),
            false,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::TogglePluginEnabled {
                plugin_id: "beta".to_string(),
                enabled: false,
            },
            false,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::MovePluginPriority {
                plugin_id: "beta".to_string(),
                up: true,
            },
            false,
        ));
        shell.run_headless_frame(&ctx, base_input());
        assert!(
            shell
                .settings()
                .disabled_plugins
                .iter()
                .any(|p| p == "beta")
        );
        assert_eq!(
            shell.settings().plugin_order.first().map(String::as_str),
            Some("beta")
        );

        // 4. Backup & SettingsBundle export -> mutate -> import -> factory reset
        let bundle_path = std::path::Path::new(&sandbox).join("exported-bundle.json");
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("backup".to_string()),
            false,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::BackupPathChanged(bundle_path.to_string_lossy().into_owned()),
            false,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ExportAllSettings,
            false,
        ));
        shell.run_headless_frame(&ctx, base_input());
        assert!(
            bundle_path.is_file(),
            "SettingsBundle export must write JSON inside sandbox"
        );

        // Mutate settings away from exported snapshot
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::SetGlobalTheme("light".to_string()),
            false,
        ));
        assert_eq!(shell.settings().theme, "light");

        // Import exported bundle and verify full restore
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ImportAllSettings,
            false,
        ));
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.settings().theme, "custom");
        assert_eq!(
            shell.global_palette().accent,
            egui::Color32::from_rgb(0xff, 0x33, 0x66)
        );
        assert_eq!(
            shell.settings().image_scaling_mode,
            ImageScalingMode::DirectGpu
        );

        // Two-step factory reset (`RequestResetAllSettings` -> `ConfirmPendingReset`)
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::RequestResetAllSettings,
            false,
        ));
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(
            shell.settings().pending_reset(),
            Some(&PendingSettingsReset::AllSettings)
        );
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ConfirmPendingReset,
            false,
        ));
        shell.run_headless_frame(&ctx, base_input());
        assert!(shell.settings().pending_reset().is_none());
        assert_eq!(shell.settings().theme, "dark");
        assert_eq!(
            shell.settings().image_scaling_mode,
            ImageScalingMode::default()
        );
        assert!(
            !shell
                .settings()
                .disabled_plugins
                .iter()
                .any(|p| p == "beta")
        );
    }

    #[test]
    fn test_declarative_settings_section_spec_all_10_control_variants() {
        use scry_runtime::{
            SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
            SettingsControlSpec, SettingsInlineInput, SettingsInputField, SettingsPathRowData,
            SettingsSectionSpec, SettingsTone,
        };

        #[derive(Debug, Clone, PartialEq, Eq)]
        enum SpecMsg {
            Toggled(bool),
            StepDec,
            StepInc,
            StepInline(String),
            StepChip,
            StepReset,
            TextChanged(String),
            TextSubmitted,
            TextTrailing,
            TextReset,
            RowFieldA(String),
            RowFieldB(String),
            RowTrailing,
            ChoicePicked(&'static str),
            ChoiceReset,
            PathDraft(String),
            PathSave,
            PathPicked(Option<std::path::PathBuf>),
            PathOpen,
            PathReset,
            AreaChanged(String),
            AreaReset,
            CalloutBtn,
            BtnPrimary,
            BtnDanger,
            ColorHexChanged(String),
            ColorHexReset,
            KeybindCsv(String),
            KeybindStartRecord,
            KeybindCommitRecord,
            KeybindCancelRecord,
            KeybindReset,
            CardReset,
        }

        let path_row = SettingsPathRowData::new(
            "Archive Folder",
            "/path/to/archive",
            "/tmp/draft-archive",
            "/tmp/active-archive",
            SpecMsg::PathDraft,
        )
        .with_description("Sandbox-safe folder picker row.")
        .with_browse_dialog(FileDialogRequest::pick_directory(
            "Pick Archive Folder",
            None,
            SpecMsg::PathPicked,
        ))
        .with_save(SpecMsg::PathSave)
        .with_open_folder(SpecMsg::PathOpen)
        .with_reset(Some(SpecMsg::PathReset));

        let spec = SettingsSectionSpec::new(vec![
            SettingsCardSpec::new(
                "All Ten Declarative Controls",
                vec![
                    SettingsControlSpec::toggle(
                        "Auto Refresh",
                        Some("Background polling toggle.".to_string()),
                        false,
                        SpecMsg::Toggled,
                    ),
                    SettingsControlSpec::Stepper {
                        label: "Card Width".to_string(),
                        description: Some("Stepper with inline input and chips.".to_string()),
                        value_display: "640px".to_string(),
                        inline_input: Some(
                            SettingsInlineInput::new("640", "0", 60.0, SpecMsg::StepInline)
                                .with_submit(SpecMsg::StepChip),
                        ),
                        decrement_label: "−40".to_string(),
                        on_decrement: Some(SpecMsg::StepDec),
                        increment_label: "+40".to_string(),
                        on_increment: Some(SpecMsg::StepInc),
                        extra_chips: vec![SettingsButtonSpec::chip("0px", SpecMsg::StepChip)],
                        reset: Some(SettingsButtonSpec::chip("Reset", SpecMsg::StepReset)),
                    },
                    SettingsControlSpec::TextInput {
                        label: "API Token".to_string(),
                        description: Some("Password input with trailing button.".to_string()),
                        value: "secret".to_string(),
                        placeholder: "Enter token...".to_string(),
                        is_password: true,
                        input_width: Some(200.0),
                        on_input: std::sync::Arc::new(SpecMsg::TextChanged),
                        on_submit: Some(SpecMsg::TextSubmitted),
                        trailing_button: Some(SettingsButtonSpec::secondary(
                            "Verify",
                            SpecMsg::TextTrailing,
                        )),
                        reset: Some(SettingsButtonSpec::chip("Reset", SpecMsg::TextReset)),
                    },
                    SettingsControlSpec::InputRow {
                        fields: vec![
                            SettingsInputField::new("Anon", "Name", SpecMsg::RowFieldA)
                                .with_label("Name")
                                .with_portion(2),
                            SettingsInputField::new("1234", "PIN", SpecMsg::RowFieldB)
                                .with_label("PIN")
                                .password(true)
                                .with_portion(1),
                        ],
                        trailing_buttons: vec![SettingsButtonSpec::primary(
                            "Apply Row",
                            SpecMsg::RowTrailing,
                        )],
                    },
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Filter Category".to_string()),
                        description: Some("Segmented choices with rule count badges.".to_string()),
                        options: vec![
                            SettingsChoiceOption::new(
                                "subject",
                                "Subject",
                                true,
                                SpecMsg::ChoicePicked("subject"),
                            )
                            .with_badge("3"),
                            SettingsChoiceOption::new(
                                "comment",
                                "Comment",
                                false,
                                SpecMsg::ChoicePicked("comment"),
                            )
                            .with_badge("12"),
                        ],
                        trailing_badges: vec![SettingsBadgeSpec::new(
                            "15 Active Rules",
                            SettingsTone::Info,
                        )],
                        reset: Some(SettingsButtonSpec::chip("Reset", SpecMsg::ChoiceReset)),
                    },
                    SettingsControlSpec::PathRow(path_row),
                    SettingsControlSpec::TextArea {
                        id: "filter_rules_editor".to_string(),
                        label: Some("Filter Rules".to_string()),
                        description: Some("One rule per line.".to_string()),
                        summary_badge: Some("3 active".to_string()),
                        value: "/spam/i\n/bot/i".to_string(),
                        placeholder: "# Enter 4chan X rules...".to_string(),
                        min_height: 96.0,
                        on_change: std::sync::Arc::new(SpecMsg::AreaChanged),
                        header_reset: Some(SettingsButtonSpec::chip("Clear", SpecMsg::AreaReset)),
                        footer_caption: Some("Supports /regex/i;boards:g;op:only".to_string()),
                    },
                    SettingsControlSpec::StatusBadges {
                        badges: vec![
                            SettingsBadgeSpec::new("✓ Verified", SettingsTone::Success),
                            SettingsBadgeSpec::new("⚠ Rate Limited", SettingsTone::Warning),
                            SettingsBadgeSpec::muted("Idle"),
                        ],
                    },
                    SettingsControlSpec::InfoCallout {
                        id: None,
                        text: "Preview: g_110203754.png".to_string(),
                        tone: SettingsTone::Info,
                        trailing_button: Some(SettingsButtonSpec::secondary(
                            "Copy Preview",
                            SpecMsg::CalloutBtn,
                        )),
                    },
                    SettingsControlSpec::ButtonRow {
                        label: Some("Danger Zone".to_string()),
                        description: Some("Action buttons row.".to_string()),
                        buttons: vec![
                            SettingsButtonSpec::primary("Save All", SpecMsg::BtnPrimary),
                            SettingsButtonSpec::disabled("Unavailable"),
                            SettingsButtonSpec::danger("Purge Cache", SpecMsg::BtnDanger),
                        ],
                    },
                    SettingsControlSpec::color_hex_row(
                        "Primary Accent",
                        Some("Valid hex preview swatch.".to_string()),
                        "#ff3366",
                        Some("#1a1a24"),
                        SpecMsg::ColorHexChanged,
                        Some(SettingsButtonSpec::chip("Reset", SpecMsg::ColorHexReset)),
                    ),
                    SettingsControlSpec::color_hex_row(
                        "Danger Accent",
                        Some("Invalid hex draft error badge.".to_string()),
                        "not-a-hex",
                        Some("#e04444"),
                        SpecMsg::ColorHexChanged,
                        None,
                    ),
                    SettingsControlSpec::section_header("Navigation & History"),
                    SettingsControlSpec::KeybindCaptureRow {
                        label: "New Tab".to_string(),
                        description: Some("new_tab".to_string()),
                        sequences: vec!["Ctrl+t".to_string()],
                        is_modified: true,
                        is_recording: false,
                        recording_prompt: "Press keys… (Esc to cancel)".to_string(),
                        collision_badge: Some(
                            SettingsBadgeSpec::new("⚠ Notes", SettingsTone::Warning)
                                .with_tooltip("Overlaps Workspace Notes 'New Note'"),
                        ),
                        csv_value: "Ctrl+t".to_string(),
                        has_dirty_draft: false,
                        is_invalid: false,
                        on_csv_change: Some(std::sync::Arc::new(SpecMsg::KeybindCsv)),
                        on_csv_submit: Some(SpecMsg::KeybindCommitRecord),
                        on_csv_blur: Some(SpecMsg::KeybindCommitRecord),
                        on_csv_cancel: Some(SpecMsg::KeybindCancelRecord),
                        on_start_record: SpecMsg::KeybindStartRecord,
                        on_commit_record: None,
                        on_cancel_record: SpecMsg::KeybindCancelRecord,
                        on_reset: Some(SpecMsg::KeybindReset),
                    },
                    SettingsControlSpec::KeybindCaptureRow {
                        label: "Open Search".to_string(),
                        description: Some("open_search".to_string()),
                        sequences: vec!["/".to_string()],
                        is_modified: false,
                        is_recording: true,
                        recording_prompt: "Press keys… (Esc to cancel)".to_string(),
                        collision_badge: None,
                        csv_value: "/".to_string(),
                        has_dirty_draft: false,
                        is_invalid: false,
                        on_csv_change: Some(std::sync::Arc::new(SpecMsg::KeybindCsv)),
                        on_csv_submit: Some(SpecMsg::KeybindCommitRecord),
                        on_csv_blur: Some(SpecMsg::KeybindCommitRecord),
                        on_csv_cancel: Some(SpecMsg::KeybindCancelRecord),
                        on_start_record: SpecMsg::KeybindStartRecord,
                        on_commit_record: Some(SpecMsg::KeybindCommitRecord),
                        on_cancel_record: SpecMsg::KeybindCancelRecord,
                        on_reset: None,
                    },
                ],
            )
            .with_subtitle("Verifies 100% SettingsControlSpec<M> coverage.")
            .with_reset("Reset Card", SpecMsg::CardReset),
        ]);

        let ctx = egui::Context::default();
        let mut msgs = Vec::new();
        let mut dialogs = Vec::new();

        // Render at both wide (`780px`) and narrow (`380px` < `SETTINGS_ROW_STACK_BREAKPOINT`) widths!
        for width in [780.0_f32, 380.0_f32] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1600.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        crate::render_settings_section_spec(
                            ui,
                            &spec,
                            ui.available_width(),
                            &DARK_PALETTE,
                            &mut msgs,
                            &mut dialogs,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            assert!(
                out.shapes.len() >= 15,
                "all 10 SettingsControlSpec variants must render rich shapes at width {width}"
            );
        }
    }

    #[test]
    fn test_viewport_resize_sync_sidebar_drag_persist_and_detached_panel_geometry_sync() {
        use scry_core::ShellSettings;
        use scry_runtime::PluginPanelAction;

        #[derive(Default)]
        struct ResizePanelProbeCore {
            resize_events: Vec<(Option<TabId>, f32, f32)>,
        }

        impl PluginCore for ResizePanelProbeCore {
            type Route = DemoRoute;
            type Settings = ();
            type Message = bool;
            type TabState = ();

            fn id(&self) -> &'static str {
                "probe"
            }

            fn name(&self) -> &'static str {
                "Resize & Panel Probe"
            }

            fn apply_settings(&mut self, _: (), _: &mut PluginTabStore<()>) {}

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("probe://{}", route.slug)),
                    default_title: format!("Probe: {}", route.slug),
                    icon: "📐".to_string(),
                    display_type: "Probe".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let slug = input.strip_prefix("probe://")?;
                Some((
                    NavAction::FocusOrOpen {
                        route: DemoRoute {
                            slug: slug.to_string(),
                        },
                        title: format!("Probe: {slug}"),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
                vec![(
                    "Probe Home".to_string(),
                    DemoRoute {
                        slug: "home".to_string(),
                    },
                )]
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                open_detached: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                let mut out = PluginOutcome::none();
                if open_detached {
                    out.panel_actions.push(PluginPanelAction::Open {
                        panel_key: "inspector".to_string(),
                        pin_to_tab: None,
                    });
                    out.panel_actions.push(PluginPanelAction::SetDetached {
                        panel_key: "inspector".to_string(),
                        tab_id: None,
                        detached: true,
                    });
                }
                out
            }

            fn on_event(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                if let PluginEvent::WindowResized {
                    active_tab,
                    content_width,
                    content_height,
                } = event
                {
                    self.resize_events
                        .push((active_tab, content_width, content_height));
                }
                PluginOutcome::none()
            }

            fn is_panel_active(
                &self,
                panel_key: &str,
                _target_tab: Option<TabId>,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> bool {
                panel_key == "inspector"
            }

            fn init(
                &mut self,
                _ctx: &PluginContext,
                _settings: (),
                _tabs: &mut PluginTabStore<()>,
            ) -> PluginTask<bool> {
                PluginTask::none()
            }
        }

        struct ResizePanelProbeView;

        impl PluginView<ResizePanelProbeCore> for ResizePanelProbeView {
            fn ui(
                &mut self,
                ui: &mut egui::Ui,
                _core: &ResizePanelProbeCore,
                _tab_id: TabId,
                route: &DemoRoute,
                _snap: PluginSnapshot<'_, DemoRoute, (), scry_runtime::MediaStore>,
                _ctx: &EguiViewContext<'_>,
                _emit: &mut dyn FnMut(bool),
            ) {
                ui.label(format!("Probe view: {}", route.slug));
            }

            fn panel_meta(
                &self,
                _core: &ResizePanelProbeCore,
                panel_key: &str,
                _target_tab: Option<TabId>,
                _snap: PluginSnapshot<'_, DemoRoute, (), scry_runtime::MediaStore>,
            ) -> Option<EguiPanelMeta> {
                (panel_key == "inspector").then(|| {
                    EguiPanelMeta::new("Inspector Panel").with_min_size(240.0, 160.0)
                })
            }

            fn ui_panel(
                &mut self,
                ui: &mut egui::Ui,
                core: &ResizePanelProbeCore,
                panel_key: &str,
                target_tab: Option<TabId>,
                snap: PluginSnapshot<'_, DemoRoute, (), scry_runtime::MediaStore>,
                _palette: &AppPalette,
                _is_detached: bool,
                _emit: &mut dyn FnMut(bool),
            ) -> Option<EguiPanelMeta> {
                let meta = self.panel_meta(core, panel_key, target_tab, snap)?;
                ui.label("Detached inspector body");
                Some(meta)
            }
        }

        let sandbox = TestSandbox::new("egui_resize_sidebar_detached_geom");
        let profile = ShellProfile::sandboxed("probe-app", "Probe App", true, &sandbox);
        let router = ViewRouter::new().with_core_and_view(
            ResizePanelProbeCore::default(),
            ResizePanelProbeView,
        );
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();

        // 1. Primary window resize: 1280x840 -> 1440x920 updates ShellWorkspace, persists shell.json, & notifies plugin
        let primary_wid = shell.workspace().focused_id().expect("primary wid");
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 840.0),
                )),
                ..Default::default()
            },
        );
        let initial_resizes = shell
            .plugin::<ResizePanelProbeCore>("probe")
            .expect("probe")
            .resize_events
            .len();

        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 920.0),
                )),
                ..Default::default()
            },
        );
        let p_geom = shell
            .workspace()
            .window(primary_wid)
            .expect("primary win")
            .geometry;
        assert!((p_geom.width - 1440.0).abs() < 1.0 && (p_geom.height - 920.0).abs() < 1.0);

        let disk_settings_1: ShellSettings = serde_json::from_str(
            &std::fs::read_to_string(shell.profile().shell_settings_path())
                .expect("read shell.json after resize"),
        )
        .expect("parse shell.json");
        assert!((disk_settings_1.window_width - 1440.0).abs() < 1.0);
        assert!((disk_settings_1.window_height - 920.0).abs() < 1.0);

        let probe_events = &shell
            .plugin::<ResizePanelProbeCore>("probe")
            .expect("probe")
            .resize_events;
        assert!(
            probe_events.len() > initial_resizes,
            "ViewRouter::notify_window_resized must fire when primary content pane dimensions change"
        );
        let (_, last_cw, last_ch) = *probe_events.last().expect("last resize event");
        assert!((last_cw - (1440.0 - 250.0)).abs() < 4.0);
        assert!((last_ch - 920.0).abs() < 4.0);

        // 2. Drag sidebar resize handle from x=250 to x=340 and release -> persists sidebar_width to shell.json!
        let screen_1440 = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 920.0));
        let handle_start = egui::pos2(250.0, 400.0);
        let handle_end = egui::pos2(340.0, 400.0);
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen_1440),
                events: vec![
                    egui::Event::PointerMoved(handle_start),
                    egui::Event::PointerButton {
                        pos: handle_start,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen_1440),
                events: vec![egui::Event::PointerMoved(handle_end)],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen_1440),
                events: vec![egui::Event::PointerButton {
                    pos: handle_end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        // Run one settled frame after pointer release
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen_1440),
                ..Default::default()
            },
        );

        let disk_settings_sb: ShellSettings = serde_json::from_str(
            &std::fs::read_to_string(shell.profile().shell_settings_path())
                .expect("read shell.json after sidebar resize"),
        )
        .expect("parse shell.json");
        assert!(
            (disk_settings_sb.sidebar_width - 340.0).abs() < 6.0,
            "Sidebar drag release must persist updated sidebar_width to shell.json, got {}",
            disk_settings_sb.sidebar_width
        );

        // 3. Secondary BrowserShell window viewport resize sync
        shell.execute_shell_command(Some(primary_wid), ShellCommand::NewWindow);
        let sec_wid = shell.workspace().focused_id().expect("sec wid");
        assert_ne!(sec_wid, primary_wid);
        let sec_vp_id = shell.viewport_id_for_window(sec_wid);

        let mut sec_raw = egui::RawInput {
            screen_rect: Some(screen_1440),
            ..Default::default()
        };
        sec_raw.viewports.insert(
            sec_vp_id,
            egui::ViewportInfo {
                inner_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(80.0, 60.0),
                    egui::vec2(1020.0, 680.0),
                )),
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, sec_raw);
        let sec_geom = shell
            .workspace()
            .window(sec_wid)
            .expect("sec win")
            .geometry;
        assert!((sec_geom.width - 1020.0).abs() < 1.0 && (sec_geom.height - 680.0).abs() < 1.0);

        // 4. Detached AuxiliaryWindow DockablePanel: initial size only on spawn + OS move/resize persisted to shell.json
        shell.send_plugin_message::<ResizePanelProbeCore>("probe", true);
        let panel_id = DockablePanelId::new("probe", "inspector");
        let panel_vp_id = panel_viewport_id(&panel_id);

        // Frame 1 spawns the detached viewport
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen_1440),
                ..Default::default()
            },
        );

        // Frame 2 simulates OS move/resize of the detached panel viewport (`inner_rect` + `outer_rect`)
        let mut panel_raw = egui::RawInput {
            screen_rect: Some(screen_1440),
            ..Default::default()
        };
        panel_raw.viewports.insert(
            panel_vp_id,
            egui::ViewportInfo {
                inner_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(220.0, 140.0),
                    egui::vec2(560.0, 460.0),
                )),
                outer_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(210.0, 110.0),
                    egui::vec2(580.0, 490.0),
                )),
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, panel_raw);

        // Frame 3 (no new resize): builder must NOT re-emit stale InnerSize/OuterPosition commands
        let out_settled = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen_1440),
                ..Default::default()
            },
        );
        if let Some(vp_out) = out_settled.viewport_output.get(&panel_vp_id) {
            assert!(
                !vp_out
                    .commands
                    .iter()
                    .any(|c| matches!(
                        c,
                        egui::ViewportCommand::InnerSize(_) | egui::ViewportCommand::OuterPosition(_)
                    )),
                "Steady-state detached panel frames must not emit stale InnerSize/OuterPosition commands: {:?}",
                vp_out.commands
            );
        }

        let disk_settings_panel: ShellSettings = serde_json::from_str(
            &std::fs::read_to_string(shell.profile().shell_settings_path())
                .expect("read shell.json after detached panel move/resize"),
        )
        .expect("parse shell.json");
        let prefs = disk_settings_panel
            .dockable_panels
            .get(&panel_id.prefs_key())
            .expect("persisted probe:inspector prefs");
        assert!((prefs.width - 560.0).abs() < 1.0);
        assert!((prefs.height - 460.0).abs() < 1.0);
        assert_eq!(prefs.detached_x, Some(210.0));
        assert_eq!(prefs.detached_y, Some(110.0));
    }

    #[test]
    fn test_egui_smooth_scrolling_disabled_by_default_wheel_and_keyboard_physics() {
        use scry_core::ShellSettings;
        use scry_runtime::ScrollOp;
        use std::sync::{Arc, Mutex};

        struct ScrollPhysicsCore;

        impl PluginCore for ScrollPhysicsCore {
            type Route = DemoRoute;
            type Message = ScrollOp;
            type TabState = ();
            type Settings = ();

            fn id(&self) -> &'static str {
                "scroll_phys"
            }

            fn name(&self) -> &'static str {
                "Scroll Physics"
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("phys:{}", route.slug)),
                    default_title: format!("Phys {}", route.slug),
                    icon: "📜".to_string(),
                    display_type: "Phys".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let slug = input.strip_prefix("phys:")?;
                Some((
                    NavAction::FocusOrOpen {
                        route: DemoRoute {
                            slug: slug.to_string(),
                        },
                        title: format!("Phys {slug}"),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
                vec![(
                    "Phys One".to_string(),
                    DemoRoute {
                        slug: "one".to_string(),
                    },
                )]
            }

            fn init(
                &mut self,
                _ctx: &PluginContext,
                _settings: (),
                _tabs: &mut PluginTabStore<()>,
            ) -> PluginTask<ScrollOp> {
                PluginTask::none()
            }

            fn update(
                &mut self,
                ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                op: ScrollOp,
            ) -> PluginOutcome<Self::Route, ScrollOp> {
                let tid = ctx.active_tab.unwrap_or(1);
                PluginOutcome::none().with_scroll_intent(ScrollIntent {
                    tab_id: tid,
                    scroller: scry_runtime::StreamScrollerKind::Thread,
                    op,
                })
            }
        }

        struct ScrollPhysicsView {
            stream: EguiVirtualStreamState<()>,
            heights: Vec<f32>,
            last_scroll_y: Arc<Mutex<f32>>,
            observed_flags: Arc<Mutex<(bool, bool)>>,
        }

        impl PluginView<ScrollPhysicsCore> for ScrollPhysicsView {
            fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
                self.stream.queue_scroll_intent(intent);
            }

            fn ui(
                &mut self,
                ui: &mut egui::Ui,
                _core: &ScrollPhysicsCore,
                tab_id: TabId,
                _route: &DemoRoute,
                _snap: PluginSnapshot<'_, DemoRoute, (), scry_runtime::MediaStore>,
                ctx: &EguiViewContext<'_>,
                _emit: &mut dyn FnMut(ScrollOp),
            ) {
                if let Ok(mut g) = self.observed_flags.lock() {
                    *g = (ctx.smooth_wheel_scrolling, ctx.smooth_keyboard_scrolling);
                }
                self.stream
                    .set_smooth_keyboard_scrolling(ctx.smooth_keyboard_scrolling);
                self.stream.show_virtual_cards(
                    ui,
                    ("phys_scroll", tab_id),
                    self.heights.len(),
                    &self.heights,
                    |i| (i + 1) as u64,
                    8.0,
                    8.0,
                    8.0,
                    &ctx.palette,
                    |row_ui, idx| {
                        let (_, rect) =
                            row_ui.allocate_space(egui::vec2(row_ui.available_width(), 80.0));
                        row_ui.painter().rect_filled(rect, 4.0, ctx.palette.bg_card);
                        (
                            (idx + 1) as u64,
                            CardSlotRects {
                                card_rect: rect,
                                body_rect: rect,
                                media_rect: None,
                            },
                        )
                    },
                );
                if let Ok(mut y) = self.last_scroll_y.lock() {
                    *y = self.stream.stream.scroll_y;
                }
            }
        }

        let sandbox = TestSandbox::new("egui_smooth_scrolling_physics");
        let profile = ShellProfile::sandboxed("phys-app", "Phys App", true, &sandbox);
        let last_y = Arc::new(Mutex::new(0.0_f32));
        let flags = Arc::new(Mutex::new((true, true)));
        let router = ViewRouter::new().with_core_and_view(
            ScrollPhysicsCore,
            ScrollPhysicsView {
                stream: EguiVirtualStreamState::new(),
                heights: vec![80.0; 60],
                last_scroll_y: Arc::clone(&last_y),
                observed_flags: Arc::clone(&flags),
            },
        );
        let mut shell = BrowserShell::new(profile.clone(), router);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let hover_pos = egui::pos2(700.0, 400.0);

        // 1. Disabled by default: style has ScrollAnimation::none() and rubber_band == false
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.0),
                events: vec![egui::Event::PointerMoved(hover_pos)],
                ..Default::default()
            },
        );
        assert!(!shell.settings().smooth_wheel_scrolling);
        assert!(!shell.settings().smooth_keyboard_scrolling);
        assert_eq!(*flags.lock().expect("flags"), (false, false));
        assert_eq!(
            ctx.global_style().scroll_animation,
            egui::style::ScrollAnimation::none()
        );
        assert!(!ctx.global_style().spacing.scroll.kinetic.rubber_band);

        // 2. Instant mouse-wheel notch when disabled: 3 lines (`3 * 40 = 120` pt) applied 100% on Frame 1, 0 pt on Frame 2
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.016),
                events: vec![
                    egui::Event::PointerMoved(hover_pos),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, -3.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        let y_wheel_instant_f1 = *last_y.lock().expect("y");
        assert!(
            (y_wheel_instant_f1 - 120.0).abs() < 1.5,
            "Disabled smooth wheel scrolling must apply full 120pt delta on Frame 1, got {y_wheel_instant_f1}"
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.032),
                events: vec![egui::Event::PointerMoved(hover_pos)],
                ..Default::default()
            },
        );
        let y_wheel_instant_f2 = *last_y.lock().expect("y");
        assert!(
            (y_wheel_instant_f2 - y_wheel_instant_f1).abs() < 0.01,
            "Disabled smooth wheel scrolling must have zero residual motion on Frame 2 ({y_wheel_instant_f1} vs {y_wheel_instant_f2})"
        );

        // 3. Instant keyboard/programmatic scroll when disabled: ScrollBy(200.0) jumps to 320.0 in 1 frame
        shell.send_plugin_message::<ScrollPhysicsCore>("scroll_phys", ScrollOp::ScrollBy(200.0));
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.048),
                ..Default::default()
            },
        );
        let y_kb_instant = *last_y.lock().expect("y");
        assert!(
            (y_kb_instant - 320.0).abs() < 1.5,
            "Disabled smooth keyboard scrolling must jump full 200pt in 1 frame, got {y_kb_instant}"
        );

        // 4. Enable both smooth scrolling options via SettingsController -> style & live physics switch to smooth interpolation
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleSmoothWheelScrolling(true),
            false,
        ));
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ToggleSmoothKeyboardScrolling(true),
            false,
        ));
        assert!(shell.settings().smooth_wheel_scrolling);
        assert!(shell.settings().smooth_keyboard_scrolling);
        let disk = ShellSettings::load_from(&profile.shell_settings_path())
            .expect("load shell.json after enabling smooth scrolling");
        assert!(disk.smooth_wheel_scrolling);
        assert!(disk.smooth_keyboard_scrolling);

        // Smooth wheel: at 60Hz (`dt = 0.016s`), Frame 1 moves ~31% (~37pt < 120pt) and Frame 2 continues gliding
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.984),
                events: vec![egui::Event::PointerMoved(hover_pos)],
                ..Default::default()
            },
        );
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.0),
                events: vec![
                    egui::Event::PointerMoved(hover_pos),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, -3.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        assert_eq!(*flags.lock().expect("flags"), (true, true));
        assert!(ctx.global_style().spacing.scroll.kinetic.rubber_band);
        assert!(ctx.global_style().scroll_animation.duration.max > 0.0);
        let y_smooth_w1 = *last_y.lock().expect("y");
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(1.016),
                events: vec![egui::Event::PointerMoved(hover_pos)],
                ..Default::default()
            },
        );
        let y_smooth_w2 = *last_y.lock().expect("y");
        assert!(
            y_smooth_w1 > y_kb_instant + 2.0
                && y_smooth_w1 < y_kb_instant + 100.0
                && y_smooth_w2 > y_smooth_w1 + 2.0,
            "Enabled smooth wheel scrolling must interpolate smoothly across frames ({y_kb_instant} -> {y_smooth_w1} -> {y_smooth_w2})"
        );

        // Settle wheel, then verify smooth keyboard ScrollBy(240.0) interpolates across frames
        for step in 2..20 {
            shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(1.0 + (step as f64) * 0.016),
                    ..Default::default()
                },
            );
        }
        let base_kb = *last_y.lock().expect("y");
        shell.send_plugin_message::<ScrollPhysicsCore>("scroll_phys", ScrollOp::ScrollBy(240.0));
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(2.0),
                ..Default::default()
            },
        );
        let y_smooth_kb1 = *last_y.lock().expect("y");
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(2.08),
                ..Default::default()
            },
        );
        let y_smooth_kb2 = *last_y.lock().expect("y");
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(2.40),
                ..Default::default()
            },
        );
        let y_smooth_kb_settled = *last_y.lock().expect("y");
        assert!(
            y_smooth_kb1 > base_kb + 0.5
                && y_smooth_kb2 > y_smooth_kb1 + 5.0
                && (y_smooth_kb_settled - (base_kb + 240.0)).abs() < 2.0,
            "Enabled smooth keyboard scrolling must interpolate across frames and settle at +240pt ({base_kb} -> {y_smooth_kb1} -> {y_smooth_kb2} -> {y_smooth_kb_settled})"
        );

        // 5. Render `scry://settings` Appearance tab cleanly and verify ResetSmoothScrolling
        shell.open_settings_tab(Some("appearance"));
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(2.5),
                ..Default::default()
            },
        );
        shell.apply_settings_event(SettingsEvent::ui(
            ShellSettingsMessage::ResetSmoothScrolling,
            false,
        ));
        assert!(!shell.settings().smooth_wheel_scrolling);
        assert!(!shell.settings().smooth_keyboard_scrolling);
    }

    #[test]
    fn test_egui_plugin_callbacks_have_active_tokio_reactor_on_plain_ui_thread() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        struct ReactorProbeCore {
            spawned_count: Arc<AtomicUsize>,
        }

        impl PluginCore for ReactorProbeCore {
            type Route = DemoRoute;
            type Message = ();
            type TabState = ();
            type Settings = ();

            fn id(&self) -> &'static str {
                "reactor_probe"
            }

            fn name(&self) -> &'static str {
                "Reactor Probe"
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("reactor:{}", route.slug)),
                    default_title: "Reactor".to_string(),
                    icon: "⚡".to_string(),
                    display_type: "Reactor".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<()>)> {
                let slug = input.strip_prefix("reactor:")?;
                Some((
                    NavAction::FocusOrOpen {
                        route: DemoRoute {
                            slug: slug.to_string(),
                        },
                        title: "Reactor".to_string(),
                        focus: true,
                    },
                    PluginTask::future(async {}),
                ))
            }

            fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
                vec![(
                    "Reactor".to_string(),
                    DemoRoute {
                        slug: "main".to_string(),
                    },
                )]
            }

            fn init(
                &mut self,
                _ctx: &PluginContext,
                _settings: (),
                _tabs: &mut PluginTabStore<()>,
            ) -> PluginTask<()> {
                let c = Arc::clone(&self.spawned_count);
                // Direct `tokio::spawn` inside `init` on a non-Tokio OS thread must succeed!
                tokio::spawn(async move {
                    c.fetch_add(1, Ordering::SeqCst);
                });
                PluginTask::future(async {})
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: (),
            ) -> PluginOutcome<Self::Route, ()> {
                let c = Arc::clone(&self.spawned_count);
                // Direct `tokio::spawn` inside `update` during `drain_async_events` must succeed!
                tokio::spawn(async move {
                    c.fetch_add(1, Ordering::SeqCst);
                });
                PluginOutcome::none()
            }
        }

        let spawned = Arc::new(AtomicUsize::new(0));
        let spawned_check = Arc::clone(&spawned);
        std::thread::spawn(move || {
            assert!(
                tokio::runtime::Handle::try_current().is_err(),
                "plain UI thread starts without a Tokio reactor"
            );
            let sandbox = TestSandbox::new("egui_tokio_reactor_guard");
            let profile = ShellProfile::sandboxed("reactor-app", "Reactor App", true, &sandbox);
            let router = ViewRouter::new().with_core_and_view(
                ReactorProbeCore {
                    spawned_count: spawned_check,
                },
                PlaceholderPluginView::new(),
            );
            let mut shell = BrowserShell::new(profile, router);
            let ctx = egui::Context::default();
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(5));
                shell.run_headless_frame(&ctx, egui::RawInput::default());
            }
        })
        .join()
        .expect("plugin calling tokio::spawn on plain egui UI thread must not panic");

        assert!(
            spawned.load(Ordering::SeqCst) >= 2,
            "both init and update tokio::spawn tasks must execute"
        );
    }

    #[test]
    fn test_opening_settings_and_immediate_viewports_never_deadlocks_or_freezes() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, mpsc};

        let (done_tx, done_rx) = mpsc::channel();
        let immediate_renders = Arc::new(AtomicUsize::new(0));
        let renders_counter = Arc::clone(&immediate_renders);

        std::thread::spawn(move || {
            egui::Context::set_immediate_viewport_renderer(move |egui_ctx, mut immediate_viewport| {
                renders_counter.fetch_add(1, Ordering::SeqCst);
                let vp_rect =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 560.0));
                let mut raw = egui::RawInput {
                    viewport_id: immediate_viewport.ids.this,
                    screen_rect: Some(vp_rect),
                    events: vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, -2.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    }],
                    ..Default::default()
                };
                raw.viewports.insert(
                    immediate_viewport.ids.this,
                    egui::ViewportInfo {
                        parent: Some(immediate_viewport.ids.parent),
                        inner_rect: Some(vp_rect),
                        ..Default::default()
                    },
                );
                let mut out = egui_ctx.run_ui(raw, |ui| {
                    (immediate_viewport.viewport_ui_cb)(ui);
                });
                out.textures_delta.clear();
            });

            let sandbox = TestSandbox::new("egui_immediate_settings_viewport_no_deadlock");
            let profile = ShellProfile::sandboxed("settings-app", "Settings App", true, &sandbox);
            let router = ViewRouter::new().with_core_only(DemoCore::default());
            let mut shell = BrowserShell::new(profile, router);

            let ctx = egui::Context::default();
            // Match native `eframe` where child viewports render via `ViewportClass::Immediate`
            // rather than `ViewportClass::Embedded`!
            ctx.set_embed_viewports(false);
            shell.install_loaders(&ctx);

            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
            let make_raw = || egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };

            shell.run_headless_frame(&ctx, make_raw());

            // Open standalone Settings window (`ViewportClass::Immediate`) + secondary window,
            // and cycle through every Settings section under Immediate viewport rendering!
            shell.execute_shell_command(None, ShellCommand::OpenSettings);
            shell.execute_shell_command(None, ShellCommand::NewPrivateWindow);
            assert!(shell.settings().is_window_open());

            for sec in ["appearance", "keybindings", "privacy", "plugins", "backup"] {
                shell.apply_settings_event(SettingsEvent::ui(
                    ShellSettingsMessage::SelectSection(sec.to_string()),
                    true,
                ));
                shell.run_headless_frame(&ctx, make_raw());
            }

            let _ = done_tx.send(());
        });

        done_rx
            .recv_timeout(std::time::Duration::from_millis(1500))
            .expect("opening SettingsWindow / Immediate child viewports deadlocked on egui::Context RwLock!");
        assert!(
            immediate_renders.load(Ordering::SeqCst) >= 10,
            "both SettingsWindow and secondary BrowserWindow must render via ViewportClass::Immediate"
        );
    }

    #[test]
    fn test_expanding_image_keeps_thumbnail_texture_painted_without_blank_flash_while_full_decodes() {
        use scry_core::{MediaExpansionMode, MediaKey};
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::io::Cursor;

        fn collect_painted_user_textures(
            ctx: &egui::Context,
            shapes: Vec<egui::epaint::ClippedShape>,
        ) -> Vec<egui::TextureId> {
            let prims = ctx.tessellate(shapes, 1.0);
            let mut ids = Vec::new();
            for p in prims {
                if let egui::epaint::Primitive::Mesh(mesh) = p.primitive
                    && mesh.texture_id != egui::TextureId::default()
                    && !ids.contains(&mesh.texture_id)
                {
                    ids.push(mesh.texture_id);
                }
            }
            ids
        }

        let sandbox = TestSandbox::new("egui_expand_media_zero_blank_flash");
        let thumb_path = sandbox.join("thumb.png");
        let full_path = sandbox.join("full_hd.png");

        let mut thumb_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(64, 64, Rgba([60, 140, 240, 255])))
            .write_to(&mut Cursor::new(&mut thumb_bytes), ImageFormat::Png)
            .expect("encode thumb png");
        std::fs::write(&thumb_path, &thumb_bytes).expect("write thumb png");

        let mut full_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(512, 384, Rgba([40, 210, 110, 255])))
            .write_to(&mut Cursor::new(&mut full_bytes), ImageFormat::Png)
            .expect("encode full png");
        std::fs::write(&full_path, &full_bytes).expect("write full png");

        let store = scry_runtime::MediaStore::new();
        let ctx = egui::Context::default();
        install_scry_image_loaders(&ctx, store.private_bytes().clone());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 720.0));

        // 1. Warm the thumbnail in collapsed `Thumbnail` mode until its GPU texture is Ready
        let mut thumb_textures = Vec::new();
        for _ in 0..200 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = CardMedia::for_item(42)
                            .thumbnail(MediaKey::Disk(thumb_path.clone()))
                            .thumbnail_dims(Some((64, 64)))
                            .natural_dims(Some((512, 384)))
                            .expansion_mode(MediaExpansionMode::Thumbnail)
                            .show(ui, &store, &DARK_PALETTE);
                    });
                },
            );
            out.textures_delta.clear();
            thumb_textures = collect_painted_user_textures(&ctx, out.shapes);
            if !thumb_textures.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            thumb_textures.len(),
            1,
            "thumbnail texture must be Ready before user clicks expand"
        );
        let thumb_tex_id = thumb_textures[0];

        // 2. Expand to `Fit` with cold `full_hd.png` on disk: on the VERY FIRST expansion frame
        //    (while `egui_extras` is still asynchronously reading/decoding `full_hd.png`),
        //    `CardMedia` MUST keep `thumb_tex_id` painted instead of flashing a blank box!
        let mut first_expand_out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = CardMedia::for_item(42)
                        .thumbnail(MediaKey::Disk(thumb_path.clone()))
                        .full_media(MediaKey::Disk(full_path.clone()))
                        .thumbnail_dims(Some((64, 64)))
                        .natural_dims(Some((512, 384)))
                        .expansion_mode(MediaExpansionMode::Fit)
                        .show(ui, &store, &DARK_PALETTE);
                });
            },
        );
        first_expand_out.textures_delta.clear();
        let first_expand_textures = collect_painted_user_textures(&ctx, first_expand_out.shapes);
        assert!(
            !first_expand_textures.is_empty(),
            "first frame of image expansion flashed blank (0 user textures painted) while full media was decoding!"
        );

        // 3. Once background decoding finishes, `CardMedia` seamlessly swaps from `thumb_tex_id` to `full_tex_id`
        //    without ANY intermediate blank frame!
        let mut swapped_to_full = first_expand_textures[0] != thumb_tex_id;
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = CardMedia::for_item(42)
                            .thumbnail(MediaKey::Disk(thumb_path.clone()))
                            .full_media(MediaKey::Disk(full_path.clone()))
                            .thumbnail_dims(Some((64, 64)))
                            .natural_dims(Some((512, 384)))
                            .expansion_mode(MediaExpansionMode::Fit)
                            .show(ui, &store, &DARK_PALETTE);
                    });
                },
            );
            out.textures_delta.clear();
            let tex_ids = collect_painted_user_textures(&ctx, out.shapes);
            assert!(
                !tex_ids.is_empty(),
                "intermediate expansion frame flashed blank during thumbnail -> full swap!"
            );
            if tex_ids[0] != thumb_tex_id {
                swapped_to_full = true;
                break;
            }
        }
        assert!(
            swapped_to_full,
            "expanded image must swap from thumbnail fallback to decoded full-resolution texture"
        );
    }

    #[test]
    fn test_egui_session_and_privacy_cookie_manager_multi_plugin_isolation_and_warnings() {
        use scry_core::DEFAULT_SHELL_USER_AGENT;

        struct CookiePlugin {
            id: &'static str,
            name: &'static str,
            domain: &'static str,
            store: SharedCookieStore,
            updates: usize,
        }

        impl CookiePlugin {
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

        impl PluginCore for CookiePlugin {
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
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                PluginOutcome::none()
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

        fn collect_texts_and_rects(
            shapes: &[egui::epaint::ClippedShape],
            out: &mut Vec<(String, egui::Rect)>,
        ) {
            fn visit(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
                match shape {
                    egui::epaint::Shape::Text(ts) => {
                        let txt = ts.galley.job.text.clone();
                        let rect = egui::Rect::from_min_size(ts.pos, ts.galley.size());
                        out.push((txt, rect));
                    }
                    egui::epaint::Shape::Vec(list) => {
                        for s in list {
                            visit(s, out);
                        }
                    }
                    _ => {}
                }
            }
            for cs in shapes {
                visit(&cs.shape, out);
            }
        }

        let sandbox = TestSandbox::new("egui_privacy_cookie_manager");
        let gecko_dir = sandbox.join("browsers/firefox-prof");
        let chrome_dir = sandbox.join("browsers/google-chrome");
        seed_sandbox_gecko_profile(
            &gecko_dir,
            "140.0_20260601000000/20260601000000",
            &[
                ("cf_clearance", "ff_alpha_cf", ".alpha.example", "/", 1999999999, true),
                ("stranger_tok", "drop_me", ".stranger.example", "/", 1999999999, true),
            ],
        )
        .expect("seed gecko");
        seed_sandbox_chromium_profile(
            &chrome_dir,
            "136.0.7103.92",
            &[
                (".beta.example", "beta_acct", "cr_beta_acct", "/", 1999999999, true),
                (".other.example", "other_tok", "drop_me", "/", 1999999999, true),
            ],
        )
        .expect("seed chromium");

        let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
        let router = ViewRouter::new()
            .with_core_only(CookiePlugin::new("alpha", "Alpha", "alpha.example"))
            .with_core_only(CookiePlugin::new("beta", "Beta", "beta.example"));
        let mut shell = BrowserShell::new(profile, router);
        shell
            .settings_mut()
            .set_sandbox_browser_dirs(vec![gecko_dir, chrome_dir]);

        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 1800.0));
        let base_input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };

        let click_label = |shell: &mut BrowserShell, needle: &str| {
            let out = shell.run_headless_frame(&ctx, base_input());
            let mut texts = Vec::new();
            collect_texts_and_rects(&out.shapes, &mut texts);
            let (_, rect) = texts
                .iter()
                .find(|(t, _)| t.trim() == needle)
                .or_else(|| texts.iter().find(|(t, _)| t.contains(needle)))
                .unwrap_or_else(|| {
                    panic!(
                        "expected rendered egui label containing '{needle}', saw: {:?}",
                        texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>()
                    )
                });
            let center = rect.center();
            shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(center),
                        egui::Event::PointerButton {
                            pos: center,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
            );
            shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(center),
                        egui::Event::PointerButton {
                            pos: center,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
            );
        };

        // 1. Navigate to scry://settings/privacy AND open SettingsWindow -> verify all 3 new cards render cleanly!
        shell.submit_url("scry://settings/privacy");
        shell.open_settings(Some("privacy"));
        let out0 = shell.run_headless_frame(&ctx, base_input());
        let mut root_texts = Vec::new();
        collect_texts_and_rects(&out0.shapes, &mut root_texts);
        for expected_card in [
            "Privacy & HTTP User-Agent Policy",
            "Import Cookies & Browser Clearance",
            "Stored Cookies & Per-Domain User-Agent",
            "Fallback External Browser Command",
            "Desktop Notifications",
            "Closed Tabs & Windows History",
        ] {
            assert!(
                root_texts.iter().any(|(t, _)| t.contains(expected_card)),
                "scry://settings/privacy must render '{expected_card}'"
            );
        }
        assert!(shell.settings().is_window_open());
        assert_eq!(shell.settings().window_section(), "privacy");
        // Also verify standalone SettingsWindow surface renders all Session & Privacy cards cleanly
        {
            let global_p = shell.global_palette();
            let mut win_out = ctx.run_ui(base_input(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui_settings_surface(&mut shell, ui, "privacy", true, &global_p);
                });
            });
            win_out.textures_delta.clear();
            let mut win_texts = Vec::new();
            collect_texts_and_rects(&win_out.shapes, &mut win_texts);
            assert!(
                win_texts
                    .iter()
                    .any(|(t, _)| t.contains("Import Cookies & Browser Clearance")),
                "SettingsWindow must also render Session & Privacy cookie cards"
            );
        }
        // Close SettingsWindow so clicks hit the root SettingsTab cleanly
        shell.apply_settings(|s, h| {
            s.handle(
                SettingsEvent::ui(ShellSettingsMessage::CloseSettingsWindow, true),
                h,
            )
        });

        // 2. Toggle "Use Account Cookies in Private Tabs" + edit default_user_agent -> persists to shell.json
        click_label(&mut shell, "Disabled");
        assert!(
            shell
                .settings()
                .shell_settings()
                .use_account_cookies_in_private_tabs
        );
        shell.apply_settings(|s, h| {
            s.handle(
                SettingsEvent::ui(
                    ShellSettingsMessage::SetDefaultUserAgent("EguiCustomUA/1.0".to_string()),
                    false,
                ),
                h,
            )
        });
        let shell_json = std::fs::read_to_string(shell.profile().shell_settings_path())
            .expect("read shell.json");
        assert!(shell_json.contains("EguiCustomUA/1.0"));
        assert!(shell_json.contains("\"use_account_cookies_in_private_tabs\": true"));
        shell.apply_settings(|s, h| {
            s.handle(
                SettingsEvent::ui(ShellSettingsMessage::ResetDefaultUserAgent, false),
                h,
            )
        });
        assert_eq!(
            shell.settings().shell_settings().default_user_agent,
            DEFAULT_SHELL_USER_AGENT
        );

        // 3. Global "All Enabled Plugins" clipboard import (cookies.txt without UA):
        //    - Clicks "Paste & Import Clipboard" button on screen!
        //    - Routes alpha.example ONLY to alpha/cookies.json and beta.example ONLY to beta/cookies.json
        //    - Renders missing-UA warning badge & callout for alpha.example!
        let cookies_txt = concat!(
            "# Netscape HTTP Cookie File\n",
            ".alpha.example\tTRUE\t/\tTRUE\t1999999999\tcf_clearance\ttxt_cf_no_ua\n",
            ".beta.example\tTRUE\t/\tTRUE\t1999999999\tbeta_pass\ttxt_beta_pass\n",
        );
        shell.set_sandbox_clipboard_text(cookies_txt);
        click_label(&mut shell, "Paste & Import Clipboard");

        let alpha_path = shell
            .profile()
            .plugin_context_for("alpha", shell.settings().shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let beta_path = shell
            .profile()
            .plugin_context_for("beta", shell.settings().shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let alpha_json = std::fs::read_to_string(&alpha_path).expect("alpha cookies.json");
        let beta_json = std::fs::read_to_string(&beta_path).expect("beta cookies.json");
        assert!(alpha_json.contains("txt_cf_no_ua"));
        assert!(!alpha_json.contains("txt_beta_pass"));
        assert!(beta_json.contains("txt_beta_pass"));
        assert!(!beta_json.contains("txt_cf_no_ua"));
        assert_eq!(shell.plugin::<CookiePlugin>("alpha").unwrap().updates, 1);
        assert_eq!(shell.plugin::<CookiePlugin>("beta").unwrap().updates, 1);

        // Check missing-UA warning callout appears for alpha.example and clears once domain UA is set!
        let out_warn = shell.run_headless_frame(&ctx, base_input());
        let mut warn_texts = Vec::new();
        collect_texts_and_rects(&out_warn.shapes, &mut warn_texts);
        assert!(
            warn_texts.iter().any(|(t, _)| t.contains("Unmatched UA")),
            "expected Unmatched UA badge when cf_clearance lacks a verified User-Agent"
        );
        shell.apply_settings(|s, h| {
            s.handle(
                SettingsEvent::ui(
                    ShellSettingsMessage::SetCookieDomainUserAgent {
                        plugin_id: "alpha".to_string(),
                        domain_key: "alpha.example".to_string(),
                        user_agent: "Mozilla/5.0 VerifiedAlphaUA/1.0".to_string(),
                    },
                    false,
                ),
                h,
            )
        });
        let out_cleared = shell.run_headless_frame(&ctx, base_input());
        let mut cleared_texts = Vec::new();
        collect_texts_and_rects(&out_cleared.shapes, &mut cleared_texts);
        assert!(
            !cleared_texts.iter().any(|(t, _)| t.contains("Unmatched UA")),
            "Unmatched UA badge must clear once domain User-Agent is set"
        );

        // 4. Click "Access" pill on alpha's cf_clearance -> toggles to "Account" and persists!
        click_label(&mut shell, "Access");
        assert_eq!(
            shell
                .plugin::<CookiePlugin>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins["alpha.example"]
                .cookies["cf_clearance"]
                .class,
            CookieClass::Account
        );

        // 5. Click "Import from Local Browser" -> imports sandbox Firefox DB isolated per plugin!
        click_label(&mut shell, "Import from Local Browser");
        assert_eq!(
            shell
                .plugin::<CookiePlugin>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins["alpha.example"]
                .cookies["cf_clearance"]
                .value,
            "ff_alpha_cf"
        );
        assert_eq!(
            shell
                .plugin::<CookiePlugin>("beta")
                .unwrap()
                .store
                .snapshot()
                .origins["beta.example"]
                .cookies["beta_acct"]
                .value,
            "cr_beta_acct"
        );

        // 6. Click "Clear Domain" on alpha.example -> clears ONLY alpha.example while beta stays intact!
        click_label(&mut shell, "Clear Domain");
        assert!(
            shell
                .plugin::<CookiePlugin>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins
                .is_empty()
        );
        assert!(
            !shell
                .plugin::<CookiePlugin>("beta")
                .unwrap()
                .store
                .snapshot()
                .origins
                .is_empty()
        );

        // 7. PrivateWindow Set-Cookie overlay purges automatically on AllPrivateClosed!
        shell.handle_external_open(scry_core::ExternalOpenRequest {
            urls: vec!["beta://priv".to_string()],
            private_window: true,
            ..Default::default()
        });
        let priv_tid = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();
        shell
            .plugin::<CookiePlugin>("beta")
            .unwrap()
            .store
            .ingest_set_cookie_headers_for_url(
                "https://beta.example/",
                &["__cf_bm=ephemeral_priv_bm; Path=/; Secure".to_string()],
                true,
                true,
            );
        assert!(
            !shell
                .plugin::<CookiePlugin>("beta")
                .unwrap()
                .store
                .snapshot()
                .private_overlay
                .is_empty()
        );
        shell.close_tab_by_id(priv_tid);
        shell.run_headless_frame(&ctx, base_input());
        assert!(
            shell
                .plugin::<CookiePlugin>("beta")
                .unwrap()
                .store
                .snapshot()
                .private_overlay
                .is_empty(),
            "AllPrivateClosed must purge PrivateTab Set-Cookie RAM overlay"
        );
    }

    #[test]
    fn test_egui_close_child_tabs_and_close_404_threads_context_menu_and_keybinds() {
        let sandbox = TestSandbox::new("egui_close_children_and_404");
        let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let base_input = move || egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        };

        let wid = shell.workspace().focused_id().unwrap();
        let root_board = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();

        let make_demo_route = |slug: &str| {
            scry_core::ShellTabKind::View(
                scry_runtime::PluginRoute::from_typed(
                    "demo",
                    scry_runtime::PluginRouteMeta {
                        canonical_uri: Some(format!("demo://{slug}")),
                        default_title: slug.to_string(),
                        icon: "📄".to_string(),
                        display_type: "Demo".to_string(),
                    },
                    &DemoRoute {
                        slug: slug.to_string(),
                    },
                )
                .expect("demo route"),
            )
        };

        let fx1 = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddTab {
                parent_id: Some(root_board),
                title: "Dead Thread".to_string(),
                kind: make_demo_route("dead-1"),
                force_private: false,
                select: false,
            },
        );
        let dead_child = fx1.affected_tab.unwrap();
        shell.commit(fx1);

        let fx2 = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddTab {
                parent_id: Some(dead_child),
                title: "Live Grandchild".to_string(),
                kind: make_demo_route("live-2"),
                force_private: false,
                select: false,
            },
        );
        let live_grandchild = fx2.affected_tab.unwrap();
        shell.commit(fx2);

        let fx3 = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddTab {
                parent_id: None,
                title: "Other Dead Root".to_string(),
                kind: make_demo_route("dead-99"),
                force_private: false,
                select: false,
            },
        );
        let other_dead_root = fx3.affected_tab.unwrap();
        shell.commit(fx3);

        let dead_badge = scry_core::TabBadge {
            alert_label: Some("404".to_string()),
            ..Default::default()
        };
        for tid in [dead_child, other_dead_root] {
            let fx = shell.workspace_mut().modify_tab(
                wid,
                scry_core::TabModifyOp::SetBadge {
                    tab_id: tid,
                    badge: dead_badge.clone(),
                },
            );
            shell.commit(fx);
        }

        // Render frame so sidebar row rects are populated, then right-click `root_board`!
        shell.run_headless_frame(&ctx, base_input());
        assert_eq!(
            ctx.global_style().animation_time,
            0.0,
            "Global egui style must have animation_time = 0.0 so context menus never fade in"
        );
        let row_rect = crate::sidebar_tab_row_rect(&ctx, wid, root_board)
            .expect("sidebar row rect for root_board");
        let rclick_pos = egui::pos2(row_rect.center().x, row_rect.center().y);
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(10.0),
                predicted_dt: 0.0,
                events: vec![
                    egui::Event::PointerMoved(rclick_pos),
                    egui::Event::PointerButton {
                        pos: rclick_pos,
                        button: egui::PointerButton::Secondary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: rclick_pos,
                        button: egui::PointerButton::Secondary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        // Zero elapsed time (`time: Some(10.0), predicted_dt: 0.0`): any fade-in animation would yield opacity 0.0!
        let menu_out = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(10.0),
                predicted_dt: 0.0,
                ..Default::default()
            },
        );

        fn find_substr_center_and_alpha(
            shapes: &[egui::epaint::ClippedShape],
            needle: &str,
        ) -> Option<(egui::Pos2, u8)> {
            fn walk(shape: &egui::epaint::Shape, needle: &str) -> Option<(egui::Pos2, u8)> {
                match shape {
                    egui::epaint::Shape::Text(t) if t.galley.text().contains(needle) => {
                        let alpha = t
                            .override_text_color
                            .map(|c| c.a())
                            .or_else(|| t.galley.rows.first().and_then(|r| r.glyphs.first().map(|_| 255)))
                            .unwrap_or(255);
                        let row_alpha = t
                            .galley
                            .job
                            .sections
                            .first()
                            .map_or(alpha, |sec| sec.format.color.a().min(alpha));
                        Some((
                            egui::Rect::from_min_size(t.pos, t.galley.size()).center(),
                            row_alpha.min(
                                (t.opacity_factor.clamp(0.0, 1.0) * 255.0).round() as u8,
                            ),
                        ))
                    }
                    egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
                    _ => None,
                }
            }
            shapes.iter().find_map(|c| walk(&c.shape, needle))
        }

        let (_, close_children_alpha) =
            find_substr_center_and_alpha(&menu_out.shapes, "Close Child Tabs")
                .expect("Tab right-click context menu must render 'Close Child Tabs' on frame 0");
        assert_eq!(
            close_children_alpha, 255,
            "Context menu must render immediately at 100% opacity with zero fade-in animation (even with predicted_dt = 0.0)"
        );
        let (close_404_pos, close_404_alpha) =
            find_substr_center_and_alpha(&menu_out.shapes, "Close 404'd Threads")
                .expect("Tab right-click context menu must render 'Close 404'd Threads' on frame 0");
        assert_eq!(
            close_404_alpha, 255,
            "Context menu item must have opacity_factor == 1.0 (alpha 255) on the very first frame"
        );

        // Click "Close 404'd Threads" in context menu -> closes `dead_child`, promotes `live_grandchild`, leaves `other_dead_root`!
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![
                    egui::Event::PointerMoved(close_404_pos),
                    egui::Event::PointerButton {
                        pos: close_404_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: close_404_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        shell.run_headless_frame(&ctx, base_input());

        assert!(shell.focused_tree().unwrap().get_node(dead_child).is_none());
        assert_eq!(
            shell
                .focused_tree()
                .unwrap()
                .get_node(root_board)
                .unwrap()
                .children,
            vec![live_grandchild],
            "Live grandchild must be promoted up to root_board when 404 parent closes"
        );
        assert!(shell.focused_tree().unwrap().get_node(other_dead_root).is_some());

        // Execute CloseWindowDeadTabs -> closes `other_dead_root`!
        shell.execute_shell_command(Some(wid), scry_core::ShellCommand::CloseWindowDeadTabs);
        assert!(shell.focused_tree().unwrap().get_node(other_dead_root).is_none());

        // Execute CloseChildTabs (`X`) -> closes `live_grandchild` while keeping `root_board`!
        shell.execute_shell_command(Some(wid), scry_core::ShellCommand::CloseChildTabs);
        assert!(shell.focused_tree().unwrap().get_node(live_grandchild).is_none());
        assert!(shell.focused_tree().unwrap().get_node(root_board).is_some());
    }

    #[test]
    fn test_egui_primary_and_secondary_window_titles_follow_active_tab() {
        let sandbox = TestSandbox::new("egui_dynamic_window_title");
        let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, &sandbox);
        let mut shell = BrowserShell::new(
            profile,
            ViewRouter::new().with_core_only(DemoCore::default()),
        );
        let wid = shell.workspace().focused_id().expect("primary wid");
        let init_tab_title = shell
            .focused_tree()
            .and_then(|t| t.get_active_tab())
            .expect("initial active tab")
            .title
            .clone();
        let expected_init = format!("scry-chan - {init_tab_title}");

        let make_demo_route = |slug: &str| {
            scry_core::ShellTabKind::View(
                scry_runtime::PluginRoute::from_typed(
                    "demo",
                    scry_runtime::PluginRouteMeta {
                        canonical_uri: Some(format!("demo://{slug}")),
                        default_title: slug.to_string(),
                        icon: "📄".to_string(),
                        display_type: "Demo".to_string(),
                    },
                    &DemoRoute {
                        slug: slug.to_string(),
                    },
                )
                .expect("demo route"),
            )
        };

        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let base_input = move || egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        };
        let extract_root_title_cmd = |out: &egui::FullOutput| -> Option<String> {
            out.viewport_output
                .get(&egui::ViewportId::ROOT)?
                .commands
                .iter()
                .find_map(|cmd| match cmd {
                    egui::ViewportCommand::Title(t) => Some(t.clone()),
                    _ => None,
                })
        };

        // 1. Initial frame emits `ViewportCommand::Title` matching the active default tab
        assert_eq!(shell.title(), expected_init);
        let out1 = shell.run_headless_frame(&ctx, base_input());
        assert_eq!(
            extract_root_title_cmd(&out1).as_deref(),
            Some(expected_init.as_str())
        );

        // Unchanged subsequent frame does not spam duplicate `ViewportCommand::Title`
        let out_idle = shell.run_headless_frame(&ctx, base_input());
        assert_eq!(extract_root_title_cmd(&out_idle), None);

        // 2. Opening & selecting a second tab updates `shell.title()` and emits `ViewportCommand::Title`
        let fx_add = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddTab {
                parent_id: None,
                title: "/g/ - Technology".to_string(),
                kind: make_demo_route("tech"),
                force_private: false,
                select: true,
            },
        );
        let tech_tid = fx_add.affected_tab.expect("tech tab");
        shell.commit(fx_add);
        let out2 = shell.run_headless_frame(&ctx, base_input());
        assert_eq!(shell.title(), "scry-chan - /g/ - Technology");
        assert_eq!(
            extract_root_title_cmd(&out2).as_deref(),
            Some("scry-chan - /g/ - Technology")
        );

        // 3. Renaming the active tab updates the window title
        let fx_rename = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::Rename {
                tab_id: tech_tid,
                title: "Custom Thread Name".to_string(),
            },
        );
        shell.commit(fx_rename);
        let out3 = shell.run_headless_frame(&ctx, base_input());
        assert_eq!(
            extract_root_title_cmd(&out3).as_deref(),
            Some("scry-chan - Custom Thread Name")
        );

        // 4. Opening & selecting a PrivateTab inside the normal window prefixes `🕶️`
        let fx_priv = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddTab {
                parent_id: None,
                title: "/wsg/ - #700".to_string(),
                kind: make_demo_route("priv700"),
                force_private: true,
                select: true,
            },
        );
        shell.commit(fx_priv);
        let out4 = shell.run_headless_frame(&ctx, base_input());
        assert_eq!(
            extract_root_title_cmd(&out4).as_deref(),
            Some("scry-chan - 🕶️ /wsg/ - #700")
        );

        // 5. Opening a secondary PrivateWindow tracks its own active tab title independently
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};
        let captured_child_titles: Arc<Mutex<HashMap<egui::ViewportId, Option<String>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let captured_clone = Arc::clone(&captured_child_titles);
        std::thread::spawn(move || {
            egui::Context::set_immediate_viewport_renderer(
                move |egui_ctx, mut immediate_viewport| {
                if let Ok(mut map) = captured_clone.lock() {
                    map.insert(
                        immediate_viewport.ids.this,
                        immediate_viewport.builder.title.clone(),
                    );
                }
                let vp_rect =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 640.0));
                let mut raw = egui::RawInput {
                    viewport_id: immediate_viewport.ids.this,
                    screen_rect: Some(vp_rect),
                    ..Default::default()
                };
                raw.viewports.insert(
                    immediate_viewport.ids.this,
                    egui::ViewportInfo {
                        parent: Some(immediate_viewport.ids.parent),
                        inner_rect: Some(vp_rect),
                        ..Default::default()
                    },
                );
                let mut out = egui_ctx.run_ui(raw, |ui| {
                    (immediate_viewport.viewport_ui_cb)(ui);
                });
                out.textures_delta.clear();
            });

            ctx.set_embed_viewports(false);
            shell.execute_shell_command(Some(wid), scry_core::ShellCommand::NewPrivateWindow);
            let priv_wid = shell.workspace().focused_id().expect("private wid");
            assert_ne!(priv_wid, wid);
            assert_eq!(shell.window_title(priv_wid), "scry-chan [Private] - New Tab");
            assert_eq!(shell.window_title(wid), "scry-chan - 🕶️ /wsg/ - #700");

            let priv_vp = shell.viewport_id_for_window(priv_wid);
            shell.run_headless_frame(&ctx, base_input());
            assert_eq!(
                captured_child_titles
                    .lock()
                    .expect("lock")
                    .get(&priv_vp)
                    .and_then(Option::as_deref),
                Some("scry-chan [Private] - New Tab")
            );

            // Navigating/adding a tab in the secondary PrivateWindow updates its title
            let fx_priv_win_tab = shell.workspace_mut().modify_tab(
                priv_wid,
                scry_core::TabModifyOp::AddTab {
                    parent_id: None,
                    title: "/a/ - Anime".to_string(),
                    kind: make_demo_route("anime"),
                    force_private: true,
                    select: true,
                },
            );
            shell.commit(fx_priv_win_tab);
            shell.run_headless_frame(&ctx, base_input());
            assert_eq!(
                captured_child_titles
                    .lock()
                    .expect("lock")
                    .get(&priv_vp)
                    .and_then(Option::as_deref),
                Some("scry-chan [Private] - /a/ - Anime")
            );
        })
        .join()
        .expect("join immediate viewport title test thread");
    }

    #[test]
    fn test_egui_sidebar_left_aligned_minimal_vs_filled_tab_style_and_no_route_emoji() {
        let sandbox = TestSandbox::new("egui_sidebar_tab_style");
        let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let base_input = move || egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        };

        let wid = shell.workspace().focused_id().unwrap();
        let root_blank = shell.focused_tree().and_then(|t| t.active_tab_id).unwrap();

        let make_demo_route = |slug: &str| {
            scry_core::ShellTabKind::View(
                scry_runtime::PluginRoute::from_typed(
                    "demo",
                    scry_runtime::PluginRouteMeta {
                        canonical_uri: Some(format!("demo://{slug}")),
                        default_title: slug.to_string(),
                        icon: "📄".to_string(),
                        display_type: "Demo".to_string(),
                    },
                    &DemoRoute {
                        slug: slug.to_string(),
                    },
                )
                .expect("demo route"),
            )
        };

        let fx_parent = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddTab {
                parent_id: None,
                title: "Alpha Root".to_string(),
                kind: make_demo_route("alpha"),
                force_private: false,
                select: true,
            },
        );
        let alpha_tab = fx_parent.affected_tab.unwrap();
        shell.commit(fx_parent);

        let fx_child = shell.workspace_mut().modify_tab(
            wid,
            scry_core::TabModifyOp::AddTab {
                parent_id: Some(alpha_tab),
                title: "Beta Child".to_string(),
                kind: make_demo_route("beta"),
                force_private: false,
                select: false,
            },
        );
        let beta_tab = fx_child.affected_tab.unwrap();
        shell.commit(fx_child);

        fn find_text_pos(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<egui::Pos2> {
            fn walk(shape: &egui::epaint::Shape, needle: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::epaint::Shape::Text(t) if t.galley.text().contains(needle) => Some(t.pos),
                    egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
                    _ => None,
                }
            }
            shapes.iter().find_map(|c| walk(&c.shape, needle))
        }

        fn has_filled_rect_matching(shapes: &[egui::epaint::ClippedShape], target: egui::Rect) -> bool {
            fn walk(shape: &egui::epaint::Shape, target: egui::Rect) -> bool {
                match shape {
                    egui::epaint::Shape::Rect(r) => {
                        r.fill.a() > 0
                            && (r.rect.min.x - target.min.x).abs() < 1.5
                            && (r.rect.min.y - target.min.y).abs() < 1.5
                            && (r.rect.width() - target.width()).abs() < 1.5
                            && (r.rect.height() - target.height()).abs() < 1.5
                    }
                    egui::epaint::Shape::Vec(v) => v.iter().any(|s| walk(s, target)),
                    _ => false,
                }
            }
            shapes.iter().any(|c| walk(&c.shape, target))
        }

        // 1. Default style is `SidebarTabStyle::Filled` (colored background on idle rows, left-aligned text, no `📄` route emoji)
        assert_eq!(
            shell.settings().shell_settings().sidebar_tab_style,
            SidebarTabStyle::Filled
        );
        let out_filled = shell.run_headless_frame(&ctx, base_input());
        assert!(
            find_text_pos(&out_filled.shapes, "📄").is_none(),
            "Tab rows must not clutter titles with per-route 📄 emojis"
        );
        let blank_rect_filled = crate::sidebar_tab_row_rect(&ctx, wid, root_blank).unwrap();
        assert!(
            has_filled_rect_matching(&out_filled.shapes, blank_rect_filled),
            "Filled sidebar tab style must render colored background on idle tab rows"
        );

        // 2. Switch to `SidebarTabStyle::Minimal` -> idle rows omit background fill while active tab stays clearly highlighted
        shell
            .settings_mut()
            .set_sidebar_tab_style(SidebarTabStyle::Minimal);
        assert_eq!(
            shell.settings().shell_settings().sidebar_tab_style,
            SidebarTabStyle::Minimal
        );
        let out_min = shell.run_headless_frame(&ctx, base_input());

        let blank_rect = crate::sidebar_tab_row_rect(&ctx, wid, root_blank).unwrap();
        let alpha_rect = crate::sidebar_tab_row_rect(&ctx, wid, alpha_tab).unwrap();
        let beta_rect = crate::sidebar_tab_row_rect(&ctx, wid, beta_tab).unwrap();

        let alpha_text_pos =
            find_text_pos(&out_min.shapes, "▼ Alpha Root").expect("parent tab text with ▼ prefix");
        let beta_text_pos =
            find_text_pos(&out_min.shapes, "↳ Beta Child").expect("child tab text with ↳ prefix");
        assert!(
            (alpha_text_pos.x - (alpha_rect.min.x + 6.0)).abs() < 1.5,
            "Parent tab title must be left-aligned (got x={}, expected {})",
            alpha_text_pos.x,
            alpha_rect.min.x + 6.0
        );
        assert!(
            (beta_text_pos.x - (beta_rect.min.x + 6.0)).abs() < 1.5,
            "Child tab title must be left-aligned after indent (got x={}, expected {})",
            beta_text_pos.x,
            beta_rect.min.x + 6.0
        );
        assert!(
            !has_filled_rect_matching(&out_min.shapes, blank_rect),
            "Minimal sidebar tab style must omit idle row background fill"
        );
        assert!(
            has_filled_rect_matching(&out_min.shapes, alpha_rect),
            "Active tab row must still render surface highlight + accent border in Minimal mode"
        );
    }

    #[test]
    fn test_egui_renaming_tab_never_expands_sidebar_and_reset_syncs_panel() {
        let sandbox = TestSandbox::new("egui_sidebar_rename_no_expand");
        let profile = ShellProfile::sandboxed("scry", "scry", false, &sandbox);
        let router = ViewRouter::new().with_core_only(DemoCore::default());
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        shell.install_loaders(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 840.0));
        let base_input = move || egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        };

        let wid = shell.workspace().focused_id().unwrap();
        let make_demo_route = |slug: &str, title: &str| {
            scry_core::ShellTabKind::View(
                scry_runtime::PluginRoute::from_typed(
                    "demo",
                    scry_runtime::PluginRouteMeta {
                        canonical_uri: Some(format!("demo://{slug}")),
                        default_title: title.to_string(),
                        icon: "📄".to_string(),
                        display_type: "Demo".to_string(),
                    },
                    &DemoRoute {
                        slug: slug.to_string(),
                    },
                )
                .expect("demo route"),
            )
        };

        let long_title = "/g/ - Friendly Linux & Systems Programming General — Super Long UnbrokenAndWrapped Tab Title That Far Exceeds 250px Sidebar Width";
        let mut parent_id = None;
        for depth in 0..5 {
            let fx = shell.workspace_mut().modify_tab(
                wid,
                scry_core::TabModifyOp::AddTab {
                    parent_id,
                    title: format!("{long_title} [depth={depth}]"),
                    kind: make_demo_route(&format!("d{depth}"), long_title),
                    force_private: false,
                    select: true,
                },
            );
            parent_id = fx.affected_tab;
            shell.commit(fx);
        }
        let deep_tid = parent_id.expect("deeply nested tab");

        for _ in 0..3 {
            let _ = shell.run_headless_frame(&ctx, base_input());
        }
        let initial_sb_w = shell.settings().sidebar_width;
        assert!(
            (initial_sb_w - 250.0).abs() < 1.0,
            "Initial sidebar width should be 250px, got {initial_sb_w}"
        );
        let before_row = crate::sidebar_tab_row_rect(&ctx, wid, deep_tid).expect("deep row before rename");

        // Trigger RenameActiveTab on the deeply nested long-titled tab and run 15 frames + type text!
        shell.execute_shell_command(Some(wid), ShellCommand::RenameActiveTab);
        for step in 0..15 {
            let mut input = base_input();
            if step == 3 {
                input.events.push(egui::Event::Text(
                    " — Extra Appended Rename Text That Keeps Going And Going".to_string(),
                ));
            }
            let _ = shell.run_headless_frame(&ctx, input);
            let cur_w = shell.settings().sidebar_width;
            assert!(
                (cur_w - initial_sb_w).abs() < 0.5,
                "Renaming tab must NEVER expand sidebar_width! frame={step}, got {cur_w} vs initial {initial_sb_w}"
            );
            let rename_row = crate::sidebar_tab_row_rect(&ctx, wid, deep_tid)
                .expect("rename row rect during rename");
            assert!(
                rename_row.max.x <= initial_sb_w + 0.5,
                "Rename row rect must stay strictly within 250px sidebar! got {rename_row:?}"
            );
            assert!(
                (rename_row.max.x - before_row.max.x).abs() < 2.0,
                "Rename row right edge must match normal tab row right edge! got {rename_row:?} vs {before_row:?}"
            );
        }

        // Commit rename via Enter and verify sidebar width is still 250.0
        let mut commit_in = base_input();
        commit_in.events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = shell.run_headless_frame(&ctx, commit_in);
        let _ = shell.run_headless_frame(&ctx, base_input());
        assert!(
            (shell.settings().sidebar_width - initial_sb_w).abs() < 0.5,
            "Sidebar width after committing rename must stay at {initial_sb_w}, got {}",
            shell.settings().sidebar_width
        );

        // Also verify programmatic `reset_sidebar_width()` immediately snaps `PanelState` back to 250px!
        shell.settings_mut().set_sidebar_width(420.0, false);
        let _ = shell.run_headless_frame(&ctx, base_input());
        let widened_row = crate::sidebar_tab_row_rect(&ctx, wid, deep_tid).unwrap();
        assert!(widened_row.max.x > 390.0, "Expected widened row at 420px sidebar: {widened_row:?}");

        shell.settings_mut().reset_sidebar_width();
        let _ = shell.run_headless_frame(&ctx, base_input());
        let reset_row = crate::sidebar_tab_row_rect(&ctx, wid, deep_tid).unwrap();
        assert!(
            (shell.settings().sidebar_width - 250.0).abs() < 0.5 && reset_row.max.x <= 250.5,
            "reset_sidebar_width() must snap egui PanelState back to 250px instead of being overwritten! width={}, rect={reset_row:?}",
            shell.settings().sidebar_width
        );
    }

    #[test]
    fn test_egui_auth_recovery_banner_all_states_and_button_callbacks() {
        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_string(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 600.0));
        let active_src = CookieImportSource::Auto;
        let src_opts = vec![
            CookieImportSourceOption::new(CookieImportSource::Auto, "Auto (Newest)"),
            CookieImportSourceOption::new(
                CookieImportSource::Browser(BrowserKind::Brave),
                "Brave",
            ),
        ];

        for state in [
            AuthRecoveryState::missing_session("x.com", "https://x.com/i/flow/login"),
            AuthRecoveryState::cloudflare_challenge("x.com", "https://x.com/rustlang")
                .with_unmatched_user_agent(true),
            AuthRecoveryState::site_challenge("8chan.moe", "https://8chan.moe/t/")
                .with_status_feedback("No matching cookies found in Brave."),
            AuthRecoveryState::account_locked("x.com", "https://x.com/account/access"),
            AuthRecoveryState::guest_partial_replies("x.com", "https://x.com/rustlang/status/42"),
        ] {
            let mut last_resp = AuthRecoveryBannerResponse::default();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        last_resp = AuthRecoveryBanner::new(&state, &DARK_PALETTE)
                            .id_salt(("test_auth_banner", state.kind))
                            .import_source(&active_src, &src_opts)
                            .show(ui);
                    });
                },
            );
            out.textures_delta.clear();
            assert!(last_resp.rect.width() > 100.0);

            let mut texts = Vec::new();
            for c in &out.shapes {
                collect_texts(&c.shape, &mut texts);
            }
            assert!(
                texts.iter().any(|(t, _)| t.contains(&state.domain)),
                "Banner title must render domain for {:?}",
                state.kind
            );
            assert_eq!(
                texts.iter().any(|(t, _)| t.contains("Unmatched User-Agent")),
                state.unmatched_user_agent
            );

            let find_center = |needle: &str| {
                texts
                    .iter()
                    .find(|(t, _)| t.contains(needle))
                    .unwrap_or_else(|| panic!("missing button text '{needle}' in {texts:?}"))
                    .1
                    .center()
            };
            let open_pos = find_center("Open in Browser");
            let import_pos = find_center("Import from Browser");
            let paste_pos = find_center("Paste from Clipboard");
            let retry_pos = find_center("Retry");
            let brave_pos = texts
                .iter()
                .find(|(t, _)| t == "Brave")
                .unwrap_or_else(|| panic!("missing exact 'Brave' chip in {texts:?}"))
                .1
                .center();

            let click_at = |pos: egui::Pos2| {
                let mut resp = AuthRecoveryBannerResponse::default();
                let mut click_out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events: vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: true,
                                modifiers: egui::Modifiers::NONE,
                            },
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: false,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            resp = AuthRecoveryBanner::new(&state, &DARK_PALETTE)
                                .id_salt(("test_auth_banner", state.kind))
                                .import_source(&active_src, &src_opts)
                                .show(ui);
                        });
                    },
                );
                click_out.textures_delta.clear();
                resp
            };

            let open_resp = click_at(open_pos);
            assert!(open_resp.open_browser_clicked);
            assert_eq!(open_resp.action, Some(AuthRecoveryAction::OpenBrowser));

            let import_resp = click_at(import_pos);
            assert!(import_resp.import_cookies_clicked);
            assert_eq!(
                import_resp.action,
                Some(AuthRecoveryAction::ImportFromBrowser)
            );

            let paste_resp = click_at(paste_pos);
            assert!(paste_resp.paste_cookies_clicked);
            assert_eq!(paste_resp.action, Some(AuthRecoveryAction::PasteCookies));

            let retry_resp = click_at(retry_pos);
            assert!(retry_resp.retry_clicked);
            assert_eq!(retry_resp.action, Some(AuthRecoveryAction::Retry));

            let brave_resp = click_at(brave_pos);
            assert_eq!(
                brave_resp.action,
                Some(AuthRecoveryAction::SelectSource(
                    CookieImportSource::Browser(BrowserKind::Brave),
                ))
            );
        }
    }

    #[test]
    fn test_egui_card_media_grid_1_to_4_heights_badges_sensitive_blur_and_per_tile_zoom() {
        use scry_core::{CardMediaTileKind, MediaExpansionMode, MediaKey};
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::borrow::Cow;
        use std::io::Cursor;

        fn encode_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
            let img = RgbaImage::from_pixel(w, h, Rgba(rgba));
            let mut out = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                .expect("encode png");
            out
        }

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let store = scry_runtime::MediaStore::new();
        install_scry_image_loaders(&ctx, store.private_bytes().clone());
        let mut warmup = ctx.run_ui(egui::RawInput::default(), |_| {});
        warmup.textures_delta.clear();
        let thumb_key = MediaKey::ephemeral("egui_grid_thumb.png");
        let full_key = MediaKey::ephemeral("egui_grid_full.png");
        store.store_private_bytes(&thumb_key, encode_png(320, 200, [40, 120, 220, 255]));
        store.store_private_bytes(&full_key, encode_png(1200, 800, [220, 90, 40, 255]));

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 1600.0));
        let card_max_w = 720.0;
        let egui_inner_w = card_max_w - 28.0 - 2.0;

        // 1. Verify 1, 1x2, 1+2, and 2x2 unmeasured heights match actual rendered UniversalCard heights in egui!
        for (count, after_body) in [
            (1usize, false),
            (2, false),
            (3, true),
            (4, true),
        ] {
            let make_grid = || {
                let mut g = CardMediaGrid::for_item(600 + count as u64)
                    .layout_bounds(egui_inner_w, 560.0)
                    .after_body(after_body);
                for i in 0..count {
                    let kind = match i {
                        1 if count >= 2 => CardMediaTileKind::Gif,
                        2 if count >= 3 => CardMediaTileKind::Video,
                        _ => CardMediaTileKind::Image,
                    };
                    g = g.push_tile(
                        CardMediaGridTile::new()
                            .kind(kind)
                            .thumbnail(thumb_key.clone())
                            .thumbnail_dims(Some((320, 200)))
                            .natural_dims(Some((1200, 800))),
                    );
                }
                g
            };

            let spec_media = make_grid().resolve_spec(&store);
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
            let (_, est_w, est_h) = compute_egui_card_geometry(
                &ctx,
                &card_spec,
                CardWidthMode::Fixed,
                card_max_w,
                960.0,
                1600.0,
                32.0,
                true,
            );

            let mut rendered_rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    reset_card_interaction_flags(ui.ctx());
                    egui::CentralPanel::default().show(ui, |ui| {
                        let grid = make_grid();
                        let mut card = UniversalCard::new(0, &DARK_PALETTE)
                            .width_mode(CardWidthMode::Fixed, card_max_w, Some(&card_spec))
                            .header_left(|ui| {
                                ui.label(
                                    egui::RichText::new("@rustlang")
                                        .size(13.0)
                                        .color(DARK_PALETTE.accent),
                                );
                            })
                            .body(|ui| {
                                ui.label(
                                    egui::RichText::new(body_str)
                                        .size(13.0)
                                        .color(DARK_PALETTE.text_primary),
                                );
                            });
                        if after_body {
                            card = card.media_after_body(|ui| {
                                let _ = grid.show(ui, &store, &DARK_PALETTE);
                            });
                        } else {
                            card = card.media(true, |ui| {
                                let _ = grid.show(ui, &store, &DARK_PALETTE);
                            });
                        }
                        rendered_rect = card.show(ui).card_rect;
                    });
                },
            );
            out.textures_delta.clear();
            assert!(
                (rendered_rect.width() - est_w).abs() <= 3.0,
                "egui count={count} after_body={after_body}: width {} vs est {est_w}",
                rendered_rect.width()
            );
            assert!(
                (rendered_rect.height() - est_h).abs() <= 12.0,
                "egui count={count} after_body={after_body}: height {} vs est {est_h}",
                rendered_rect.height()
            );

            if count >= 3 {
                let mut texts = Vec::new();
                for s in &out.shapes {
                    collect_texts(&s.shape, &mut texts);
                }
                assert!(texts.iter().any(|t| t.contains("▶ GIF")));
                assert!(texts.iter().any(|t| t.contains("▶ VIDEO")));
            }
        }

        // 2. Sensitive blur overlay + click to reveal + per-tile Fit/FullResolution height & [1:1] zoom click
        let render_grid_frame = |raw: egui::RawInput,
                                 blurred_0: bool,
                                 mode_1: MediaExpansionMode|
         -> (egui::Rect, CardMediaGridResponse, Vec<String>) {
            let mut card_rect = egui::Rect::NOTHING;
            let mut grid_resp = CardMediaGridResponse::default();
            let mut out = ctx.run_ui(raw, |ui| {
                reset_card_interaction_flags(ui.ctx());
                egui::CentralPanel::default().show(ui, |ui| {
                    let g = CardMediaGrid::for_item(888)
                        .layout_bounds(egui_inner_w, 480.0)
                        .after_body(true)
                        .push_tile(
                            CardMediaGridTile::new()
                                .kind(CardMediaTileKind::Image)
                                .thumbnail(thumb_key.clone())
                                .thumbnail_dims(Some((320, 200)))
                                .sensitive_blurred(blurred_0),
                        )
                        .push_tile(
                            CardMediaGridTile::new()
                                .kind(CardMediaTileKind::Image)
                                .thumbnail(thumb_key.clone())
                                .full_media(full_key.clone())
                                .thumbnail_dims(Some((320, 200)))
                                .natural_dims(Some((1200, 800)))
                                .expansion_mode(mode_1),
                        )
                        .push_tile(
                            CardMediaGridTile::new()
                                .kind(CardMediaTileKind::Video)
                                .thumbnail(thumb_key.clone())
                                .thumbnail_dims(Some((320, 200))),
                        );
                    card_rect = UniversalCard::new(0, &DARK_PALETTE)
                        .width_mode(CardWidthMode::Fixed, card_max_w, None)
                        .header_left(|ui| {
                            ui.label(egui::RichText::new("@x_user").size(13.0));
                        })
                        .body(|ui| {
                            ui.label(egui::RichText::new("3-attachment post").size(13.0));
                        })
                        .media_after_body(|ui| {
                            grid_resp = g.show(ui, &store, &DARK_PALETTE);
                        })
                        .show(ui)
                        .card_rect;
                });
            });
            out.textures_delta.clear();
            let mut texts = Vec::new();
            for s in &out.shapes {
                collect_texts(&s.shape, &mut texts);
            }
            (card_rect, grid_resp, texts)
        };

        let [lr, lg, lb, _] = crate::theme::LIGHT_PALETTE
            .bg_surface
            .to_srgba_unmultiplied();
        let light_blurred = crate::media_grid::blur_rgba_box(
            &scry_runtime::DecodedRgbaBuffer {
                width: 4,
                height: 4,
                rgba: std::sync::Arc::from(vec![0u8; 4 * 4 * 4]),
            },
            [lr, lg, lb],
        );
        assert_eq!(
            &light_blurred[0..4],
            &[lr / 2, lg / 2, lb / 2, 255],
            "egui blur_rgba_box must blend with AppPalette::bg_surface rather than hardcoded (24, 24, 28)"
        );

        let (_, initial_resp, blurred_texts) = render_grid_frame(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            true,
            MediaExpansionMode::Thumbnail,
        );
        assert!(blurred_texts.iter().any(|t| t.contains("Sensitive Media")));
        let tile0_center = initial_resp.tiles[0].rect.center();
        let (_, click_blur_resp, _) = render_grid_frame(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(tile0_center),
                    egui::Event::PointerButton {
                        pos: tile0_center,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: tile0_center,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            true,
            MediaExpansionMode::Thumbnail,
        );
        assert!(click_blur_resp.tiles[0].reveal_sensitive_clicked);
        assert!(!click_blur_resp.tiles[0].clicked);

        // Fit & FullResolution height parity + [1:1] zoom button click
        for mode in [MediaExpansionMode::Fit, MediaExpansionMode::FullResolution] {
            let g_spec = CardMediaGrid::for_item(888)
                .layout_bounds(egui_inner_w, 480.0)
                .after_body(true)
                .push_tile(
                    CardMediaGridTile::new()
                        .kind(CardMediaTileKind::Image)
                        .thumbnail(thumb_key.clone())
                        .thumbnail_dims(Some((320, 200))),
                )
                .push_tile(
                    CardMediaGridTile::new()
                        .kind(CardMediaTileKind::Image)
                        .thumbnail(thumb_key.clone())
                        .full_media(full_key.clone())
                        .thumbnail_dims(Some((320, 200)))
                        .natural_dims(Some((1200, 800)))
                        .expansion_mode(mode),
                )
                .push_tile(
                    CardMediaGridTile::new()
                        .kind(CardMediaTileKind::Video)
                        .thumbnail(thumb_key.clone())
                        .thumbnail_dims(Some((320, 200))),
                )
                .resolve_spec(&store);
            let spec = UniversalCardSpec {
                header_items: vec![HeaderItemSpec {
                    label: Cow::Borrowed("@x_user"),
                    font_size: 13.0,
                    horizontal_padding: 0.0,
                }],
                media_items: UniversalCardSpec::media_items_from_single(g_spec),
                body_text: Some(Cow::Borrowed("3-attachment post")),
                ..UniversalCardSpec::default()
            };
            let (_, _, est_h) = compute_egui_card_geometry(
                &ctx,
                &spec,
                CardWidthMode::Fixed,
                card_max_w,
                960.0,
                1600.0,
                32.0,
                true,
            );
            let (crect, gresp, _) = render_grid_frame(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                false,
                mode,
            );
            assert!(
                (crect.height() - est_h).abs() <= 6.0,
                "egui mode={mode:?}: height {} vs est {est_h}",
                crect.height()
            );
            if mode == MediaExpansionMode::Fit {
                let z_center = gresp.tiles[1]
                    .zoom_button_rect
                    .expect("Fit oversized tile must expose [1:1] zoom button")
                    .center();
                let (_, z_click_resp, _) = render_grid_frame(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events: vec![
                            egui::Event::PointerMoved(z_center),
                            egui::Event::PointerButton {
                                pos: z_center,
                                button: egui::PointerButton::Primary,
                                pressed: true,
                                modifiers: egui::Modifiers::NONE,
                            },
                            egui::Event::PointerButton {
                                pos: z_center,
                                button: egui::PointerButton::Primary,
                                pressed: false,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    false,
                    MediaExpansionMode::Fit,
                );
                assert!(z_click_resp.tiles[1].toggle_zoom_clicked);
            }
        }
    }

    #[test]
    fn test_egui_virtual_stream_state_self_anchors_mid_stream_insertions() {
        use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};

        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
        let raw_input = || egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        };

        let mut vstream = EguiVirtualStreamState::<()>::new();
        let mut items: Vec<(u64, f32)> = (0..60_u64)
            .map(|i| (1000 + i * 10, 90.0 + ((i % 4) as f32) * 20.0))
            .collect();

        let render_frame = |vstream: &mut EguiVirtualStreamState<()>, items: &[(u64, f32)]| {
            let est: Vec<f32> = items.iter().map(|&(_, h)| h).collect();
            let mut out = ctx.run_ui(raw_input(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    vstream.show_virtual_cards(
                        ui,
                        "test_self_anchor_scroll",
                        items.len(),
                        &est,
                        |idx| items[idx].0,
                        12.0,
                        12.0,
                        12.0,
                        &DARK_PALETTE,
                        |row_ui, idx| {
                            let (key, h) = items[idx];
                            let (rect, _) = row_ui.allocate_exact_size(
                                egui::vec2(row_ui.available_width(), h),
                                egui::Sense::hover(),
                            );
                            (
                                key,
                                CardSlotRects {
                                    card_rect: rect,
                                    body_rect: rect,
                                    media_rect: None,
                                },
                            )
                        },
                    );
                });
            });
            out.textures_delta.clear();
        };

        // Initial pass, then focus & align item key 1200 (index 20) to top of viewport
        render_frame(&mut vstream, &items);
        let _ = vstream.stream.set_focus(20, None);
        vstream.queue_scroll_op(ScrollOp::AlignItem {
            item_key: 1200,
            sub_path: None,
            slot: ScrollSlot::Card,
            mode: ScrollAlignMode::AlignEdge { align_top: true },
        });
        for _ in 0..3 {
            render_frame(&mut vstream, &items);
        }

        let rect_before = vstream
            .slot_rects
            .get(&(1200, None))
            .expect("item 1200 mounted before insertion")
            .card_rect;
        let scroll_before = vstream.stream.scroll_y;
        assert!(scroll_before > 1500.0, "expected scrolled stream, got {scroll_before}");
        assert_eq!(vstream.focused_idx(), 20);

        // Insert 4 items of varying heights above item 1200 WITHOUT any manual caller ScrollOp!
        items.insert(5, (1051, 140.0));
        items.insert(6, (1052, 210.0));
        items.insert(14, (1121, 95.0));
        items.insert(15, (1122, 180.0));

        render_frame(&mut vstream, &items);

        let rect_after = vstream
            .slot_rects
            .get(&(1200, None))
            .expect("item 1200 still mounted after mid-stream insertion")
            .card_rect;
        assert_eq!(
            vstream.focused_idx(),
            24,
            "EguiVirtualStreamState must track focused item key 1200 across mid-stream insertions"
        );
        assert!(
            (rect_after.min.y - rect_before.min.y).abs() <= 1.0,
            "Focused item 1200 screen Y must remain rock-steady after mid-stream insertion! before={:?}, after={:?}",
            rect_before,
            rect_after
        );
    }

    #[test]
    fn test_unified_feed_self_anchors_scroll_and_focus_on_live_item_insertions() {
        use scry_core::{ContainerViewMode, FeedItem, TabModifyOp};
        use scry_runtime::PluginSnapshot;

        struct DynamicFeedCore {
            id_str: &'static str,
            scheme: &'static str,
            base_count: usize,
            prepended_count: usize,
        }

        impl PluginCore for DynamicFeedCore {
            type Route = DemoRoute;
            type Settings = ();
            type Message = usize;
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id_str
            }

            fn name(&self) -> &'static str {
                self.id_str
            }

            fn settings(&self) {}

            fn apply_settings(&mut self, _: (), _: &mut PluginTabStore<()>) {}

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{}", self.scheme, route.slug)),
                    default_title: format!("{}: {}", self.id_str, route.slug),
                    icon: "📰".to_string(),
                    display_type: "Feed".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let prefix = format!("{}://", self.scheme);
                let slug = input.strip_prefix(&prefix)?;
                Some((
                    NavAction::FocusOrOpen {
                        route: DemoRoute {
                            slug: slug.to_string(),
                        },
                        title: slug.to_string(),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn feed_items(
                &self,
                tab_id: TabId,
                route: &Self::Route,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                let mut out = Vec::new();
                for p in (0..self.prepended_count).rev() {
                    out.push(FeedItem {
                        plugin_id: self.id_str.to_string(),
                        plugin_badge: "[Feed]".to_string(),
                        source_tab_id: tab_id,
                        source_label: route.slug.clone(),
                        id: format!("{}-prepended-{p}", self.id_str),
                        author: Some("Breaking".to_string()),
                        title: Some(format!("Prepended #{p}")),
                        body_summary: "Multi-line breaking update inserted above current reading position.\nLine 2\nLine 3".to_string(),
                        timestamp_unix: 1_800_000_000 + p as i64,
                        timestamp_display: "now".to_string(),
                        thumbnail_path: None,
                        target_url: format!("{}://prepended-{p}", self.scheme),
                        is_unread: true,
                        is_highlighted: false,
                        ..Default::default()
                    });
                }
                for i in 0..self.base_count {
                    out.push(FeedItem {
                        plugin_id: self.id_str.to_string(),
                        plugin_badge: "[Feed]".to_string(),
                        source_tab_id: tab_id,
                        source_label: route.slug.clone(),
                        id: format!("{}-base-{i}", self.id_str),
                        author: Some(format!("Author {i}")),
                        title: Some(format!("Entry #{i}")),
                        body_summary: format!("Feed entry body #{i} in unified timeline."),
                        timestamp_unix: 1_700_000_000 - i as i64,
                        timestamp_display: format!("{i}m"),
                        thumbnail_path: None,
                        target_url: format!("{}://base-{i}", self.scheme),
                        is_unread: false,
                        is_highlighted: false,
                        ..Default::default()
                    });
                }
                out
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: usize,
            ) -> PluginOutcome<Self::Route, usize> {
                self.prepended_count = msg;
                PluginOutcome::none()
            }

            fn init(
                &mut self,
                _ctx: &PluginContext,
                _settings: (),
                _tabs: &mut PluginTabStore<()>,
            ) -> PluginTask<usize> {
                PluginTask::none()
            }
        }

        let sandbox = TestSandbox::new("egui_unified_feed_self_anchor");
        let profile = ShellProfile::sandboxed("scry-uf-anchor", "scry UF", false, &sandbox);
        let router = ViewRouter::new()
            .with_core_only(DynamicFeedCore {
                id_str: "feed_a",
                scheme: "fa",
                base_count: 50,
                prepended_count: 0,
            })
            .with_core_only(DynamicFeedCore {
                id_str: "feed_b",
                scheme: "fb",
                base_count: 50,
                prepended_count: 0,
            });
        let mut shell = BrowserShell::new(profile, router);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 760.0));
        let base_input = || egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        };

        shell.run_headless_frame(&ctx, base_input());
        let wid = shell.workspace().focused_id().expect("wid");
        let add_fx = shell.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddContainer {
                parent_id: None,
                title: "Live Feed".to_string(),
                select: true,
            },
        );
        let cid = add_fx.affected_tab.expect("cid");
        shell.commit(add_fx);
        for url in ["fa://live", "fb://live"] {
            let sel = shell.workspace_mut().modify_tab(wid, TabModifyOp::Select(cid));
            shell.commit(sel);
            shell.submit_url(url);
        }
        let mut mode_fx = shell.workspace_mut().modify_tab(wid, TabModifyOp::Select(cid));
        mode_fx.merge(shell.workspace_mut().modify_tab(
            wid,
            TabModifyOp::SetContainerViewMode {
                tab_id: cid,
                mode: ContainerViewMode::UnifiedFeed,
            },
        ));
        shell.commit(mode_fx);

        for _ in 0..3 {
            shell.run_headless_frame(&ctx, base_input());
        }

        // Step down 18 items with 'j' so UnifiedFeed scrolls well down into the timeline
        for _ in 0..18 {
            let mut k_in = base_input();
            k_in.events.push(egui::Event::Key {
                key: egui::Key::J,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            shell.run_headless_frame(&ctx, k_in);
        }
        for _ in 0..3 {
            shell.run_headless_frame(&ctx, base_input());
        }

        let focused_before = shell
            .core
            .unified_feed_stream(cid)
            .expect("uf stream")
            .focused_idx;
        assert_eq!(focused_before, 18);
        let rect_before = card_rect_by_id(&ctx, default_views::unified_feed_card_id(cid, 18))
            .expect("focused card 18 rect before insertion");

        // Prepend 4 new items into feed_a -> inserted at indices 0..4 of UnifiedFeed!
        shell.send_plugin_message::<DynamicFeedCore>("feed_a", 4);
        shell.run_headless_frame(&ctx, base_input());

        let focused_after = shell
            .core
            .unified_feed_stream(cid)
            .expect("uf stream")
            .focused_idx;
        assert_eq!(
            focused_after, 22,
            "UnifiedFeed focused_idx must shift from 18 to 22 when 4 newer items prepend above it"
        );
        let rect_after = card_rect_by_id(&ctx, default_views::unified_feed_card_id(cid, 22))
            .expect("focused card 22 rect after insertion");
        assert!(
            (rect_after.min.y - rect_before.min.y).abs() <= 2.0,
            "UnifiedFeed focused card screen Y must stay anchored across live top insertions! before={rect_before:?}, after={rect_after:?}"
        );
    }

    #[test]
    fn test_egui_universal_card_multi_media_slots_active_highlight_and_click_selection() {
        use std::borrow::Cow;

        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 900.0));
        let thumb_0 = CardMediaSpec::Fixed {
            width: 150.0,
            height: 90.0,
        };
        let thumb_1 = CardMediaSpec::Fixed {
            width: 140.0,
            height: 120.0,
        };
        let spec_multi = UniversalCardSpec {
            header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("#900"),
                font_size: 13.0,
                horizontal_padding: 4.0,
            }],
            media_items: vec![thumb_0, thumb_1],
            body_text: Some(Cow::Borrowed("Post with two attachments.")),
            ..UniversalCardSpec::default()
        };

        let run_card = |active_att: Option<usize>, click_pos: Option<egui::Pos2>| -> UniversalCardResponse {
            let mut raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            if let Some(pos) = click_pos {
                raw.events.push(egui::Event::PointerMoved(pos));
                raw.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut resp_out = None;
            let mut out = ctx.run_ui(raw, |ui| {
                reset_card_interaction_flags(ui.ctx());
                egui::CentralPanel::default().show(ui, |ui| {
                    let r = UniversalCard::new(0, &DARK_PALETTE)
                        .width_mode(CardWidthMode::Tight, 760.0, Some(&spec_multi))
                        .sense_click(true)
                        .header_left(|ui| {
                            ui.label("#900");
                        })
                        .push_media_item(false, active_att == Some(0), |ui| {
                            ui.allocate_exact_size(egui::vec2(150.0, 90.0), egui::Sense::hover());
                        })
                        .push_media_item(false, active_att == Some(1), |ui| {
                            ui.allocate_exact_size(egui::vec2(140.0, 120.0), egui::Sense::hover());
                        })
                        .body(|ui| {
                            ui.label("Post with two attachments.");
                        })
                        .show(ui);
                    resp_out = Some(r);
                });
            });
            out.textures_delta.clear();
            resp_out.expect("card response")
        };

        let r_none = run_card(None, None);
        let r_att0 = run_card(Some(0), None);
        let r_att1 = run_card(Some(1), None);

        // Active-attachment highlight border must NEVER shift card outer size!
        assert_eq!(r_none.card_rect.size(), r_att0.card_rect.size());
        assert_eq!(r_none.card_rect.size(), r_att1.card_rect.size());
        // `media_rect` tracks the active attachment slot when one is active
        let m0 = r_att0.media_rect.expect("att 0 media_rect");
        let m1 = r_att1.media_rect.expect("att 1 media_rect");
        assert!((m0.height() - 90.0).abs() < 0.5);
        assert!((m1.height() - 120.0).abs() < 0.5);
        assert!((m1.min.y - m0.max.y - scry_core::MULTI_MEDIA_ITEM_GAP).abs() < 0.5);

        // Clicking on attachment 1 selects attachment_clicked == Some(1)
        let r_clicked_1 = run_card(Some(0), Some(m1.center()));
        assert_eq!(r_clicked_1.attachment_clicked, Some(1));
    }

    #[test]
    fn test_egui_unified_feed_jump_list_scroll_media_expand_copy_refresh_and_web_open() {
        use scry_core::{
            ContainerViewMode, FeedItem, MediaExpansionMode, MediaKey, NavAction, ShellTabKind,
            TabId, TabModifyOp, TestSandbox,
        };
        use scry_runtime::{
            ClipboardPayload, PluginCore, PluginEvent, PluginOutcome, PluginRoute, PluginRouteMeta,
            PluginSnapshot, PluginStateRef, PluginTask, PluginUpdateContext, ShellAction,
        };

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct EgUfRoute(String);

        struct EgUfPlugin {
            id: &'static str,
            thumb: Option<MediaKey>,
            refreshed: Vec<TabId>,
        }

        struct EgUfView;

        impl PluginCore for EgUfPlugin {
            type Route = EgUfRoute;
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
                            route: EgUfRoute(s.to_string()),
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
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                (0..10)
                    .map(|i| FeedItem {
                        id: format!("{}-{i}", self.id),
                        plugin_id: self.id.to_string(),
                        plugin_badge: "📰".to_string(),
                        source_tab_id: tab_id,
                        source_label: self.id.to_string(),
                        author: Some("Alice".to_string()),
                        title: Some(format!("Title {} #{i}", self.id)),
                        body_summary: format!("Body line 1\nBody line 2\nBody line 3 for {} #{i}", self.id),
                        timestamp_unix: (if self.id == "alpha" { 2000 } else { 1000 }) + i as i64,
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
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                PluginOutcome::none()
            }

            fn on_event(
                &mut self,
                ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                if let PluginEvent::KeybindAction(act) = event
                    && act == scry_core::STREAM_ACTION_REFRESH
                    && let Some(tid) = ctx.active_tab
                {
                    self.refreshed.push(tid);
                }
                PluginOutcome::none()
            }
        }

        impl PluginView<EgUfPlugin> for EgUfView {
            fn ui(
                &mut self,
                ui: &mut egui::Ui,
                _core: &EgUfPlugin,
                _tab_id: TabId,
                _route: &EgUfRoute,
                _snap: PluginSnapshot<'_, EgUfRoute, ()>,
                _ctx: &EguiViewContext<'_>,
                _emit: &mut dyn FnMut(()),
            ) {
                ui.label("feed");
            }
        }

        let sandbox = TestSandbox::new("scry_egui_uf_full_parity");
        let thumb_path = sandbox.path().join("thumb.png");
        image::RgbaImage::from_pixel(160, 120, image::Rgba([30, 90, 170, 255]))
            .save(&thumb_path)
            .expect("save png");

        let profile = ShellProfile::sandboxed("scry-egui-uf", "UF", false, &sandbox)
            .with_toolkit_id("egui");
        let router = ViewRouter::new()
            .with_plugin(ViewPlugin::new(
                EgUfPlugin {
                    id: "alpha",
                    thumb: Some(MediaKey::disk(&thumb_path)),
                    refreshed: Vec::new(),
                },
                EgUfView,
            ))
            .with_plugin(ViewPlugin::new(
                EgUfPlugin {
                    id: "beta",
                    thumb: Some(MediaKey::disk(&thumb_path)),
                    refreshed: Vec::new(),
                },
                EgUfView,
            ));
        let mut shell = BrowserShell::new(profile, router);
        let wid = shell.core.workspace().focused_id().unwrap();
        let ws_c = shell.core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddContainer {
                parent_id: None,
                title: "Mixed Feed".to_string(),
                select: true,
            },
        );
        let cid = ws_c.affected_tab.unwrap();
        let fx_c = shell.core.commit_workspace(ws_c);
        shell.apply_host_effects(fx_c);

        let a_route = EgUfRoute("one".to_string());
        let a_meta = shell.plugin::<EgUfPlugin>("alpha").unwrap().route_meta(&a_route);
        let ws_a = shell.core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: Some(cid),
                title: "alpha".to_string(),
                kind: ShellTabKind::View(PluginRoute::from_typed("alpha", a_meta, &a_route).unwrap()),
                force_private: false,
                select: false,
            },
        );
        let a_tid = ws_a.affected_tab.unwrap();
        let fx_a = shell.core.commit_workspace(ws_a);
        shell.apply_host_effects(fx_a);

        let b_route = EgUfRoute("two".to_string());
        let b_meta = shell.plugin::<EgUfPlugin>("beta").unwrap().route_meta(&b_route);
        let ws_b = shell.core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: Some(cid),
                title: "beta".to_string(),
                kind: ShellTabKind::View(PluginRoute::from_typed("beta", b_meta, &b_route).unwrap()),
                force_private: false,
                select: false,
            },
        );
        let b_tid = ws_b.affected_tab.unwrap();
        let fx_b = shell.core.commit_workspace(ws_b);
        shell.apply_host_effects(fx_b);
        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: Some(wid),
            tab_id: cid,
        });
        let _ = shell.dispatch_shell(ShellAction::SetContainerViewMode {
            container_id: cid,
            mode: ContainerViewMode::UnifiedFeed,
        });

        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 320.0));
        let send_key = |shell: &mut BrowserShell, key: egui::Key, modifiers: egui::Modifiers| {
            shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
            );
            for _ in 0..3 {
                shell.run_headless_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                );
            }
        };

        // Settle initial layout
        for _ in 0..3 {
            shell.run_headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
            );
        }

        // 1) ArrowDown scrolls by 80px!
        send_key(&mut shell, egui::Key::ArrowDown, egui::Modifiers::NONE);
        let y_after_down = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
        assert!(
            (y_after_down - 80.0).abs() < 2.0,
            "ArrowDown on egui UnifiedFeed must scroll ~80px, got {y_after_down}"
        );

        // 2) Ctrl+d page-scrolls further down and clamps focus into viewport!
        send_key(
            &mut shell,
            egui::Key::D,
            egui::Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        let y_after_pgdn = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
        assert!(y_after_pgdn > y_after_down + 100.0);

        // 3) 'g' jumps to top (0.0), then 'Ctrl+o' restores exact prior scroll_y via StreamJumpList!
        send_key(&mut shell, egui::Key::G, egui::Modifiers::NONE);
        assert_eq!(shell.unified_feed_focused_idx(cid), Some(0));
        assert!(shell.unified_feed_scroll_y(cid).unwrap_or(99.0) < 1.0);

        send_key(
            &mut shell,
            egui::Key::O,
            egui::Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        let y_restored = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
        assert!(
            (y_restored - y_after_pgdn).abs() < 2.0,
            "Ctrl+o in egui UnifiedFeed must restore exact scroll_y {y_after_pgdn}, got {y_restored}"
        );

        // 4) 'E' expands all 20 items, 'y' copies focused text, 'w' opens external URL, 'r' refreshes children
        send_key(
            &mut shell,
            egui::Key::E,
            egui::Modifiers {
                shift: true,
                ..Default::default()
            },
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

        send_key(&mut shell, egui::Key::Y, egui::Modifiers::NONE);
        assert!(matches!(shell.sandbox_clipboard(), Some(ClipboardPayload::Text(_))));

        send_key(&mut shell, egui::Key::W, egui::Modifiers::NONE);
        assert_eq!(shell.recorded_external_urls().len(), 1);

        send_key(&mut shell, egui::Key::R, egui::Modifiers::NONE);
        assert_eq!(shell.plugin::<EgUfPlugin>("alpha").unwrap().refreshed, vec![a_tid]);
        assert_eq!(shell.plugin::<EgUfPlugin>("beta").unwrap().refreshed, vec![b_tid]);
    }

    #[test]
    fn test_scry_egui_settings_route_and_wgpu_diagnostic_branding() {
        assert!(NO_WGPU_SCREENSHOT_ERROR.contains("`scry-egui`"));
        let sandbox = scry_core::TestSandbox::new("scry_egui_route_seam");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let mut shell = BrowserShell::new(profile, ViewRouter::new());
        shell.submit_url("scry://settings/privacy");
        assert_eq!(shell.active_url_input(), "scry://settings/privacy");
    }

    #[test]
    fn test_standalone_launcher_egui_shell_profile_and_single_plugin_chrome() {
        let sandbox = scry_core::TestSandbox::new("scry_egui_standalone_launcher");
        let profile = ShellProfile::standalone("scry-demo", "scry Demo")
            .with_url_placeholder("Open demo://slug...")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(false);
        let shell = BrowserShell::new_standalone(
            profile,
            ViewPlugin::new(DemoCore::default(), PlaceholderPluginView::<DemoCore>::new()),
        );

        assert!(shell.profile().is_standalone);
        assert_eq!(shell.profile().toolkit_id, "egui");
        assert_eq!(shell.profile().url_placeholder, "Open demo://slug...");
        assert!(
            shell
                .profile()
                .runtime_socket_path
                .ends_with("scry-demo-egui.sock")
        );
        assert_eq!(shell.active_url_input(), "demo://home");

        let summaries = shell
            .shell_core()
            .router()
            .settings_summaries(shell.settings(), true);
        let sections = scry_runtime::ordered_settings_sections(true, &summaries);
        assert!(!sections.iter().any(|id| id == "plugins"));

        type DemoBuilder = fn() -> ViewPlugin<DemoCore, PlaceholderPluginView<DemoCore>>;
        let run_ptr: fn(ShellProfile, DemoBuilder) -> eframe::Result =
            BrowserShell::run_standalone;
        let _ = run_ptr;
    }

    #[test]
    fn test_closing_detached_deferred_panel_emits_viewport_close_and_root_repaint_without_zombie_frame() {
        let sandbox = TestSandbox::new("egui_detached_deferred_close_zombie");
        let profile = ShellProfile::sandboxed("scry", "Scry", false, sandbox.root());
        let mut router = ViewRouter::new();
        router.register_plugin(ViewPlugin::new(
            DemoCore::default(),
            PlaceholderPluginView::<DemoCore>::new(),
        ));
        let mut shell = BrowserShell::new(profile, router);

        let panel_id = DockablePanelId::new("demo", "quick_reply");
        let st = scry_runtime::LogicalPanelState {
            is_open: true,
            is_detached: true,
            ..Default::default()
        };
        shell
            .shell_core_mut()
            .dockable_panels_mut()
            .insert(panel_id.clone(), st);
        let st_snapshot = shell
            .shell_core()
            .dockable_panels()
            .get(&panel_id)
            .cloned()
            .expect("panel state");
        let vp_id = panel_viewport_id(&panel_id);
        let meta = EguiPanelMeta::new("New Thread — /g/");
        let palette = crate::theme::DARK_PALETTE;

        // Simulate a deferred child viewport frame where close is requested (e.g. clicking OS ✕ or
        // chrome ✕ while the main scry window is in the background and not repainting).
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput {
            viewport_id: vp_id,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, 360.0),
            )),
            ..Default::default()
        };
        let mut vp_info = egui::ViewportInfo::default();
        vp_info.events.push(egui::ViewportEvent::Close);
        raw.viewports.insert(vp_id, vp_info);

        let mut out1 = ctx.run_ui(raw, |ui| {
            shell.render_detached_panel_viewport_contents(
                ui,
                egui::ViewportClass::Deferred,
                &panel_id,
                vp_id,
                None,
                &st_snapshot,
                &meta,
                320.0,
                240.0,
                &palette,
            );
        });
        out1.textures_delta.clear();

        assert!(
            !shell.is_panel_open("demo", "quick_reply"),
            "Panel must be marked closed in ShellCore"
        );
        let vp1_cmds = out1
            .viewport_output
            .get(&vp_id)
            .map(|vo| vo.commands.clone())
            .unwrap_or_default();
        assert!(
            vp1_cmds.contains(&egui::ViewportCommand::Visible(false)),
            "Closing a detached Deferred panel must emit ViewportCommand::Visible(false) so X11/Windows/macOS hide the OS window immediately even when ROOT is occluded; got commands: {vp1_cmds:?}"
        );
        assert!(
            vp1_cmds.contains(&egui::ViewportCommand::Close),
            "Closing a detached Deferred panel must emit ViewportCommand::Close on its viewport immediately so it does not linger as an empty window when the main window is in the background; got commands: {vp1_cmds:?}"
        );
        assert!(
            out1.viewport_output.contains_key(&egui::ViewportId::ROOT),
            "Closing a detached Deferred panel must also request a ROOT viewport repaint so eframe drops the deferred viewport"
        );

        // If the stale deferred callback fires one more time before OS teardown, it must still emit
        // ViewportCommand::Close and NOT render an empty zombie chrome bar ("Dock" / "Top").
        let mut raw2 = egui::RawInput {
            viewport_id: vp_id,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, 360.0),
            )),
            ..Default::default()
        };
        raw2.viewports.insert(vp_id, egui::ViewportInfo::default());
        let mut out2 = ctx.run_ui(raw2, |ui| {
            shell.render_detached_panel_viewport_contents(
                ui,
                egui::ViewportClass::Deferred,
                &panel_id,
                vp_id,
                None,
                &st_snapshot,
                &meta,
                320.0,
                240.0,
                &palette,
            );
        });
        out2.textures_delta.clear();
        let vp2_cmds = out2
            .viewport_output
            .get(&vp_id)
            .map(|vo| vo.commands.clone())
            .unwrap_or_default();
        assert!(
            vp2_cmds.contains(&egui::ViewportCommand::Visible(false)),
            "Stale deferred frame after panel close must emit ViewportCommand::Visible(false)"
        );
        assert!(
            vp2_cmds.contains(&egui::ViewportCommand::Close),
            "Stale deferred frame after panel close must emit ViewportCommand::Close"
        );
    }
}
