//! Idiomatic `egui` / `eframe` `0.37` `BrowserShell`, `ViewRouter`, and `PluginView` frontend for scry.

pub mod archive_explorer;
pub mod archive_toolbar;
pub mod auth_recovery;
pub mod catalog;
pub mod context_sidebar;
pub mod default_views;
pub mod dockable_panel;
pub(crate) mod expanded_media;
pub mod fonts;
pub mod hint_mode;
pub mod icons;
pub mod input;
pub mod keybind_help;
pub mod link_embed;
pub mod media;
pub mod media_grid;
pub mod media_lightbox;
pub mod plugin;
pub mod open_tabs_search;
pub mod quick_switcher;
pub mod quote_hover_preview;
pub mod rich_text;
pub mod router;
pub mod screenshot;
pub mod scroll_ops;
pub mod search_bar;
pub mod settings_view;
pub mod shell;
pub mod sidebar;
pub mod standard_view;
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
    record_toolbar_item_width, toolbar_filter_input_id, ui_primary_button, ui_responsive_toolbar,
    ui_responsive_toolbar_titled, ui_responsive_toolbar_titled_with_refresh, ui_toolbar_button,
    ui_toolbar_button_sized, ui_toolbar_disabled_button, ui_toolbar_filter_input, ui_toolbar_pill,
    ui_toolbar_refresh_button, ui_toolbar_spec, ui_toolbar_toggle_button,
    ui_toolbar_toggle_button_sized,
};
pub use catalog::egui_catalog_tile_id;
pub use context_sidebar::show_context_sidebar;
pub use media_grid::{
    CardMediaGrid, CardMediaGridResponse, CardMediaGridTile, CardMediaTileResponse,
};
pub use media_lightbox::{show_media_lightbox, show_media_lightbox_with_scaling};
pub use plugin::{
    EguiPanelMeta, EguiViewContext, OffscreenScreenshotRenderer, PlaceholderPluginView, PluginView,
    ViewPlugin, unimplemented_route_placeholder,
};
pub use keybind_help::{render_keybind_cheat_sheet_png, show_keybind_help};
pub use link_embed::{EguiLinkEmbedOptions, show_link_embed};
pub use quick_switcher::show_quick_switcher;
pub use quote_hover_preview::{
    EguiQuoteHoverHit, maybe_paint_quote_hover_target_border, paint_quote_hover_target_border,
    should_dismiss_quote_hover_this_frame, show_quote_hover_preview, sync_quote_hover_target_key,
};
pub use rich_text::{
    CachedRichText, RenderedRichTextInspection, RichTextCache, RichTextCacheKey,
    RichTextInteraction, build_rich_text_layout_job, find_span_screen_rect, hit_test_galley_span,
    palette_rich_text_signature, rich_code_text_color, rich_pinktext_color, rich_quote_link_color,
    show_selectable_rich_text, show_selectable_rich_text_with_hover,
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
pub use sidebar::{
    TabBlinkState, sidebar_rename_input_id, sidebar_tab_row_rect, sidebar_url_input_id,
};
pub use standard_view::{
    StandardEguiCallbacks, StandardEguiCardOutput, StandardEguiCardOverrides, StandardEguiView,
    render_egui_standard_standalone_card, render_standard_cards_to_screenshot,
    render_standard_screenshot_job, standard_screenshot_renderer,
};
pub use theme::{
    AppPalette, BODY_LINE_HEIGHT_FACTOR, CustomColorsExt, DARK_PALETTE, EguiPalette,
    EguiTextMeasurer, LIGHT_PALETTE, apply_palette_to_style, apply_scroll_prefs_to_style,
    apply_scroll_settings_to_style, apply_typography_to_style, apply_typography_with_size_to_style,
    body_line_height, color32_to_hex, contrast_text_on_color, contrast_text_on_highlight,
    hex_to_color32, palette_to_visuals, resolve_palette, text_selection_color,
    UiChromeFontSizes, ui_chrome_font_sizes,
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
    egui_nested_card_close_button, mark_middle_press_consumed, mark_middle_reserved_for_autoscroll,
    nested_card_rail_color,
    nested_card_rail_overhead, nested_card_surface, note_inner_response_consumption,
    reset_card_interaction_flags,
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
mod tests;
