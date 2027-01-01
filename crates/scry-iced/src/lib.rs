pub mod archive_explorer;
pub mod archive_toolbar;
pub mod auth_recovery;
pub mod catalog;
pub mod collapsible;
pub mod context_sidebar;
pub mod default_views;
pub mod dockable_panel;
pub(crate) mod expanded_media;
pub mod hint_mode;
pub mod icons;
pub mod input_capture;
pub mod ipc;
pub mod keybind_help;
pub mod link_embed;
pub mod media;
pub mod media_grid;
pub mod media_lightbox;
pub mod page_layout;
pub mod plugin;
pub mod profile;
pub mod open_tabs_search;
pub mod quick_switcher;
pub mod quote_hover_preview;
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
pub mod standard_view;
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
pub use standard_view::{
    StandardIcedCallbacks, StandardIcedCardOverrides, StandardIcedMediaCtx, StandardIcedView,
    render_standard_cards_to_screenshot, render_standard_cards_to_screenshot_with_media,
    render_standard_screenshot_job, render_standard_standalone_card, standard_body_id,
    standard_card_id, standard_media_id, standard_nested_body_id, standard_nested_card_id,
    standard_screenshot_renderer, standard_scroller_id,
};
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
pub use context_sidebar::{ContextSidebarCallbacks, view_context_sidebar};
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
    focus_and_select_all_operation, key_press_input_from_iced, perform_text_editor_action,
};
pub use ipc::{
    IpcListener, bind_ipc_listener, bind_ipc_listener_for_profile, ipc_listener_subscription,
    send_external_open_if_running, try_forward_for_profile, try_send_urls_to_running_instance,
};
pub use link_embed::{LinkEmbedRenderOptions, view_link_embed};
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
pub use media_lightbox::{view_media_lightbox, view_media_lightbox_with_modifiers};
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
pub use quote_hover_preview::{
    QuoteHoverChannel, QuoteHoverPreviewOverlay, build_quote_hover_preview_card,
    quote_hover_target, quote_hover_target_any, quote_hover_trigger,
};
pub use rich_text::{
    build_iced_rich_text_spans, link_yielding_click_area, render_rich_text_spans,
    render_rich_text_spans_with_hover, rich_code_text_color, rich_pinktext_color,
    rich_quote_link_color, wrap_snapped_rich_text,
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
    autoscroll_scrollable_keyed, slim_vertical_scrollbar,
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
    BodyLineHighlighter, BodyTextParser, BodyTokenSpan, ContentGeneration, HydratedBodyEntry,
    HydratedBodyPool, ReadOnlyEditorGuard, SelectableBodyEvent, SelectableBodyStyle,
    UrlLineHighlighter, build_selectable_body, build_selectable_body_with_hover,
    build_unhydrated_body_fallback, build_unhydrated_body_fallback_highlighted, compute_body_highlighter_fingerprint,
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
    AppPalette, CustomColorsExt, DARK_PALETTE, LIGHT_PALETTE, UiChromeContext, checkbox_style,
    color_to_hex,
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
    measure_exact_text_height, measure_exact_text_size, nested_card_close_button,
    nested_card_rail_color,
    nested_card_rail_overhead, nested_card_surface, resolve_nested_tree_outer_widths,
    universal_card_action_button,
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
mod tests;
