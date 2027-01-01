//! Toolkit-independent Tree Style Tab browser model (`TabTree<R>`), per-tab `RouteHistory<R>`,
//! `TabBadge` rollups, private-browsing history isolation, session persistence, `FeedItem`
//! unified feed projections, `VirtualStream` window/hydration planning, `ShellSettings`,
//! CLI/IPC open requests, and keybinding sequence compilation.

pub mod archive_state;
pub mod auth_recovery;
pub mod catalog;
pub mod context_sidebar;
pub mod cookie;
pub mod feed;
pub mod flat_reply_tree;
pub mod hint_mode;
pub mod icons;
pub mod bookmarks;
pub mod keybind;
pub mod link_embed;
pub mod palette;
pub mod profile;
pub mod proxy;
pub mod quote_hover;
pub mod refresh;
pub mod rich_text;
pub mod screenshot;
pub mod scroll_geometry;
pub mod stream_page;
pub mod tab;
pub mod tab_store;
pub mod tab_view_cache;
pub mod toast;
pub mod toolbar;
pub mod universal_card;
pub mod virtual_stream;
pub mod workspace;

pub use archive_state::{
    ArchiveToggleEffect, FullMediaButtonState, RefreshArchiveEffect, ThreadArchiveState,
};
pub use auth_recovery::{AuthRecoveryAction, AuthRecoveryKind, AuthRecoveryState};
pub use catalog::{
    CATALOG_CARD_INNER_WIDTH, CATALOG_CARD_OUTER_WIDTH, CATALOG_CARD_THUMB_BOX,
    CATALOG_LOAD_MORE_ITEM_KEY, CATALOG_MAX_SUBJECT_ROWS, CATALOG_MAX_TEASER_ROWS,
    CATALOG_NO_FILE_TIGHT_SLOT_H, CATALOG_TEASER_MAX_CHARS_TEXT_ONLY,
    CATALOG_TEASER_MAX_CHARS_WITH_THUMB, CATALOG_TEXT_ONLY_MAX_SUBJECT_ROWS,
    CATALOG_TEXT_ONLY_MAX_TEASER_ROWS, CATALOG_TITLE_MAX_CHARS_TEXT_ONLY,
    CATALOG_TITLE_MAX_CHARS_WITH_THUMB, CatalogCardMetrics, CatalogGridDir, CatalogNavigationMode,
    CatalogTileSpec, GRID_CARD_GAP, GRID_VIEWPORT_PADDING, GalleryLayoutMode, ListingViewMode,
    compute_catalog_card_metrics, compute_catalog_thumb_slot_size, compute_catalog_tile_height,
    step_catalog_grid, visible_catalog_grid_range,
};
pub use context_sidebar::{
    CONTEXT_PANEL_ID_MINIMAP, CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH,
    DEFAULT_CONTEXT_SIDEBAR_SPLIT_RATIO, DEFAULT_CONTEXT_SIDEBAR_WIDTH,
    MAX_CONTEXT_SIDEBAR_SPLIT_RATIO, MAX_CONTEXT_SIDEBAR_WIDTH, MIN_CONTEXT_SIDEBAR_SPLIT_RATIO,
    MIN_CONTEXT_SIDEBAR_WIDTH, ContextInfoAccordion, ContextInfoBadge, ContextInfoPanelSpec,
    ContextInfoSection, ContextInfoStat, ContextInfoTone, ContextSidebarAction,
    ContextSidebarBody, ContextSidebarCapabilities, ContextSidebarPanelSpec, ContextSidebarSlot,
    MinimapItem, MinimapSpec,
    clamp_context_sidebar_split_ratio, clamp_context_sidebar_width,
};
pub use flat_reply_tree::{
    FlatReplyToggleOutcome, FlatReplyTree, NestedCardNode, build_nested_card_tree,
    resolve_nested_card_tree_widths,
};
pub use hint_mode::{
    DEFAULT_HINT_LABEL_ALPHABET, HintActivationKind, HintBadgeView, HintCandidate, HintKeyOutcome,
    HintModeState, HintTarget, HintTargetAction, clean_hint_label_alphabet_draft,
    generate_prefix_free_hint_labels, inject_hint_badges_in_spans, normalize_hint_label_alphabet,
};
pub use icons::{AppIconVariant, IconId};
pub use quote_hover::{
    QUOTE_HOVER_PREVIEW_EDGE_MARGIN, QUOTE_HOVER_PREVIEW_MAX_HEIGHT,
    QUOTE_HOVER_PREVIEW_MAX_WIDTH, QUOTE_HOVER_PREVIEW_NETWORK_DEBOUNCE_MS,
    QUOTE_HOVER_PREVIEW_OFFSET_X, QUOTE_HOVER_PREVIEW_OFFSET_Y, QUOTE_HOVER_PREVIEW_THUMB_BOX,
    QuoteHoverPreviewCard, QuoteHoverPreviewStatus, compute_quote_hover_preview_max_size,
    compute_quote_hover_preview_pos,
};
pub use toast::{TabToast, TabToastTone};
pub use toolbar::{ToolbarBadgeTone, ToolbarFilterSpec, ToolbarItem, ToolbarSpec};
pub use cookie::{
    BrowserKind, CookieClass, CookieDomainSpec, CookieImportBatch, CookieImportFormat,
    CookieImportSource, CookieImportSourceOption, CookieStore, ImportedCookieEntry,
    OriginCookieJar, ParsedSetCookie, StoredCookie, extract_url_host, format_cookie_expiry,
    host_matches_domain, normalize_cookie_domain, parse_cookie_import_input,
    resolve_bare_cookie_name, resolve_domain_key,
};

pub use universal_card::{
    CARD_MEDIA_GRID_GAP, CardActionSpec, CardActionTone, CardBadgeSpec, CardMediaGridLayout,
    CardMediaGridSpec, CardMediaSpec,
    CardMediaTileKind, CardMediaTileLayout, CardMediaTileSpec, CardOuterWidth, CardPadding,
    CollapsedCardStubSpec, CollapsibleMetrics, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
    DEFAULT_COLLAPSED_STUB_EXPAND_LABEL, DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL,
    DEFAULT_COLLAPSIBLE_EXPAND_LABEL, DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL,
    EXPANDED_GRID_SIBLING_THUMB_BOX, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, HeaderItemSpec,
    MAX_CARD_MEDIA_GRID_TILES, MIN_NESTED_CARD_WIDTH_PX, MIN_SIDE_BY_SIDE_TEXT_WIDTH,
    MULTI_MEDIA_ITEM_GAP, NESTED_CARD_RAIL_INDENT, NESTED_CARD_RAIL_INDENT_PX,
    NESTED_CARD_RAIL_OVERHEAD_PX, NESTED_CARD_RAIL_WIDTH, NestedCardWidthTree, Size2D,
    TextMeasurer, UniversalCardSpec, WrappedPillsSpec, child_nested_avail_width,
    compute_aspect_fitted_size_2d, compute_card_media_grid_layout, compute_collapsible_metrics,
    compute_cover_uv_bounds, compute_fitted_expanded_image_dims, compute_nested_card_outer_width,
    clamp_display_scale_factor, compute_thumbnail_pixel_dims, compute_universal_card_geometry,
    compute_universal_card_width, is_oversized_static_thumbnail,
    compute_universal_card_width_with_spacing, is_expanded_image_oversized,
    min_side_by_side_text_width, nested_card_rail_overhead, resolve_effective_intrinsic_dims,
    resolve_nested_tree_outer_widths, should_push_down_expanded_media,
};

pub use feed::{
    ContainerViewMode, FeedFilterAction, FeedFilterRule, FeedItem, FeedMediaAttachment,
    FeedMediaLayout, FeedQuotedCard, MediaKey, UNIFIED_FEED_THUMB_MAX_BOX,
    format_feed_filter_rules_text, matching_feed_item_indices, parse_feed_filter_rules_text,
    sort_feed_items_chronologically,
};
pub use screenshot::{
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET,
    DEFAULT_SCREENSHOT_TARGET_FULL_STREAM, DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
    DEFAULT_SCREENSHOT_TARGET_SINGLE_POST, DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
    MAX_SCREENSHOT_RENDER_WIDTH, MIN_SCREENSHOT_RENDER_WIDTH, SCREENSHOT_RENDER_WIDTH_STEP,
    ScreenshotCaptureScope, ScreenshotFilenameConfig, ScreenshotFilenameContext,
    ScreenshotStorageMode, format_utc_strftime, normalize_screenshot_render_width,
    sanitize_filename_slug, sanitize_png_filename,
};
pub use scroll_geometry::{
    AUTOSCROLL_HOLD_DRAG_PX, AUTOSCROLL_HOLD_DURATION_MS, AUTOSCROLL_HOLD_DURATION_SECS,
    DEFAULT_SCROLL_INSET, ScrollAlignmentMode, VerticalSpan,
    compute_expanded_media_vertical_scroll_delta, compute_stream_geometry_key,
    compute_vertical_scroll_delta, is_span_substantially_visible, resolve_clamped_focus_by_spans,
};
pub use stream_page::{
    STANDARD_NESTED_CARD_PADDING, STANDARD_ROOT_CARD_PADDING, STREAM_CATALOG_LOAD_MORE_HINT_ID,
    StandardScreenshotJob, StreamCalloutSpec, StreamCardSpec, StreamCatalogTileItem,
    StreamChipSpec, StreamEmbedSpec, mark_flat_nested_parent_quote_references,
    StreamEmptyActionSpec, StreamFooterPillSpec, StreamInlineBannerSpec, StreamLoadMoreSpec,
    StreamMediaGridSpec, StreamMediaLayout, StreamMediaPillSpec, StreamMediaTileSpec,
    StreamPageBody, StreamPageSpec, StreamPollSpec, StreamQuotedCardSpec,
    StreamQuotedMediaTileSpec, StreamSubHeaderSpec, StreamTone,
    collect_selected_or_focused_with_inline_children, stream_card_hint_id,
    stream_catalog_tile_hint_id, stream_embed_hint_id, stream_link_embed_hint_id,
    stream_quoted_card_hint_id,
    stream_quoted_span_hint_id, stream_span_hint_id,
};
pub use virtual_stream::{
    CardWidthMode, DEFAULT_CARD_MAX_WIDTH, DEFAULT_GRID_OVERSCAN_PX,
    DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES, DEFAULT_MAX_INLINE_REPLY_DEPTH, FlatNestedTree,
    FlatTreeNeighbors, InlineBatchOutcome,
    InlineNestedAdapter, InlineNestedPathAdapter, InlineReplyTree, InlineToggleOutcome,
    MAX_STREAM_JUMP_ENTRIES, MediaExpansionMode, NestedPath, NestedStreamCommand,
    NestedStreamOutcome, ScrollUpdateOutcome, ScrollViewportMetrics, StreamCommand,
    StreamCommandResult, StreamItemKey, StreamJumpEntry, StreamJumpList, StreamPostLayoutCheck,
    StreamScrollTarget, StreamSelection, UniformGridLayout, VIRTUAL_STREAM_CARD_SPACING,
    VIRTUAL_STREAM_CHUNK_SIZE, VIRTUAL_STREAM_SENTINEL_START, VIRTUAL_STREAM_THRESHOLD,
    ViewportIndexBand, VirtualStream, VirtualStreamPlan, clamp_stream_item_key,
    compute_uniform_grid_columns,
    VirtualStreamPlanParams, compute_virtual_stream_plan, compute_virtual_stream_plan_with_params,
    compute_virtual_stream_plan_with_spacing,
    is_within_geometry_lookahead, stream_page_scroll_delta, visible_stream_hint_range,
};
pub use bookmarks::{
    BookmarkEntry, BookmarkStore, MAX_VISIT_HISTORY_ENTRIES, OpenTabSearchHit, QuickSwitcherItem,
    QuickSwitcherKind, VisitHistoryEntry, VisitHistoryStore, build_search_snippet,
    score_fuzzy_match,
};
pub use keybind::{
    CompiledKeybinds, CompiledPluginKeybinds, CompiledScopedKeybinds, CompiledSequenceMap,
    CountPrefix, DomainKey, DomainKeyCode, DomainNamedKey, KEYBIND_CONTROL_HEIGHT,
    KEYBIND_ROW_HEIGHT, KEYBIND_TRACK_GAP, KEYBIND_TRACK2_WIDTH, KEYBIND_TRACK3_GAP,
    KEYBIND_TRACK3_RECORD_WIDTH, KEYBIND_TRACK3_RESET_WIDTH, KEYBIND_TRACK3_WIDTH, KeyModifiers,
    ACTION_TOGGLE_ALL_SPOILERS, ACTION_TOGGLE_POST_SPOILERS, KeyPressInput, KeySequenceScope,
    KeySequenceState, KeybindAction, KeybindChord,
    KeybindCollision, KeybindScope, KeybindSequence, MAX_KEYBIND_COUNT_PREFIX, PluginKeybindSpec,
    SETTINGS_CARD_HEADER_HEIGHT, STREAM_ACTION_ACTIVATE, STREAM_ACTION_ALIGN_BOTTOM,
    STREAM_ACTION_ALIGN_TOP, STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
    STREAM_ACTION_ATTACH_COMPOSER, STREAM_ACTION_BOTTOM, STREAM_ACTION_CLEAR_SELECTION,
    STREAM_ACTION_CLOSE_NESTED, STREAM_ACTION_COPY_MEDIA, STREAM_ACTION_COPY_TEXT,
    STREAM_ACTION_COPY_URL, STREAM_ACTION_DELETE_POST, STREAM_ACTION_FOCUS_FILTER,
    STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD, STREAM_ACTION_JUMP_TO_NESTED_POST,
    STREAM_ACTION_NEST_CHILD, STREAM_ACTION_NEST_EXPAND_SUBTREE, STREAM_ACTION_NEST_PARENT,
    STREAM_ACTION_NEST_ROOT, STREAM_ACTION_NEXT,
    STREAM_ACTION_NEXT_ATTACHMENT, STREAM_ACTION_NEXT_NESTED, STREAM_ACTION_OPEN_BACKGROUND,
    STREAM_ACTION_OPEN_COMPOSER, STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
    STREAM_ACTION_OPEN_FILE_EXPLORER, STREAM_ACTION_OPEN_IN_BROWSER, STREAM_ACTION_OPEN_LIGHTBOX,
    STREAM_ACTION_OPEN_PRIVATE, STREAM_ACTION_OPEN_PRIVATE_BACKGROUND, STREAM_ACTION_PAGE_DOWN,
    STREAM_ACTION_PAGE_UP, STREAM_ACTION_PASTE_COMPOSER, STREAM_ACTION_PREV,
    STREAM_ACTION_PREV_ATTACHMENT, STREAM_ACTION_PREV_NESTED, STREAM_ACTION_REFRESH,
    STREAM_ACTION_REPLY_POST, STREAM_ACTION_SAVE_FOCUSED_MEDIA,
    STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS, STREAM_ACTION_SCREENSHOT_SAVE_AS,
    STREAM_ACTION_SCREENSHOT_SELECTED, STREAM_ACTION_SCREENSHOT_STREAM, STREAM_ACTION_SCROLL_DOWN,
    STREAM_ACTION_SCROLL_UP, STREAM_ACTION_SUBMIT_COMPOSER, STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
    STREAM_ACTION_TOGGLE_ARCHIVE_THREAD, STREAM_ACTION_TOGGLE_AUTO_REFRESH,
    STREAM_ACTION_TOGGLE_CATALOG, STREAM_ACTION_TOGGLE_CATALOG_NAVIGATION_MODE,
    STREAM_ACTION_TOGGLE_INLINE_EXPAND,
    STREAM_ACTION_TOGGLE_MEDIA_ONLY,
    STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND, STREAM_ACTION_TOGGLE_POST_NESTING,
    STREAM_ACTION_TOGGLE_SELECTED_ONLY, STREAM_ACTION_TOGGLE_SELECTION,
    STREAM_ACTION_TOGGLE_ROOT_NESTING, STREAM_ACTION_TOP, STREAM_ACTION_ZOOM_MEDIA,
    SequenceMatchOutcome, SharedStreamAction, ShellCommand, assign_keybind_exclusive,
    assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive, compile_action_map,
    deduplicate_keybind_sequences, default_shell_keybinds, default_stream_keybind_specs,
    format_keybind_for_os, format_keybind_for_platform,
    extract_candidate_chords, is_editing_chord_blocked_in_input, parse_action_with_compiled,
    parse_keybind_sequence_csv, parse_plugin_sequence_csv, parse_shell_chord_csv,
    shell_command_category, spoiler_reveal_keybind_specs,
};
pub use link_embed::{
    BodyBlock, LINK_EMBED_MIN_CARD_WIDTH_PX, LINK_EMBED_STUB_HEIGHT_PX,
    LINK_EMBED_VERTICAL_GAP_PX, LINK_EMBED_X_CARD_MAX_HEIGHT_PX, LINK_EMBED_X_CARD_MIN_HEIGHT_PX,
    LINK_EMBED_YOUTUBE_CARD_HEIGHT_PX, LINK_EMBED_YOUTUBE_THUMB_HEIGHT_PX,
    LINK_EMBED_YOUTUBE_THUMB_WIDTH_PX, LinkEmbedData, LinkEmbedKey, LinkEmbedProvider,
    LinkEmbedSpec, LinkEmbedState, ParsedLinkEmbedUrl, clamp_x_embed_body_lines,
    estimate_link_embed_height, extract_embed_keys_from_text, extract_embed_keys_in_order,
    parse_link_embed_url, split_text_into_body_blocks, truncate_link_embed_snippet,
};
pub use palette::{
    CustomColors, PluginThemeOverride, ThemePreset, nested_card_surface_rgba, parse_hex_rgba,
    quote_link_color_rgba, resolve_theme_colors,
};
pub use proxy::{
    NetworkProxySettings, ProxyMode, ProxyPolicy, SUPPORTED_PROXY_SCHEMES, redact_proxy_error,
    redact_proxy_url, strip_proxy_args, strip_proxy_credentials,
};
pub use refresh::{RefreshWave, TOOLBAR_REFRESH_BUTTON_MIN_WIDTH};
pub use rich_text::{
    EntityTokenizeOptions, MarkdownLinkTarget, RawEntitySpan, RawEntityToken, RichTextSpan,
    RichTextStyle, decode_html_entities, normalize_match_ranges, parse_markdown_spans,
    scan_url_ranges, split_spans_with_match_ranges, tokenize_entities, tokenize_entity_spans,
    trim_url_candidate, truncate_rich_spans_chars,
};
pub use profile::{
    ArchiveSettings, CardLayoutSettings, DEFAULT_EXTERNAL_PLAYER_COMMAND,
    DEFAULT_MEDIA_WARM_BUDGET_MIB,
    DEFAULT_POST_FONT_SIZE_PT, DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB,
    DEFAULT_SETTINGS_WINDOW_HEIGHT, DEFAULT_SETTINGS_WINDOW_WIDTH, DEFAULT_SHELL_USER_AGENT,
    DEFAULT_TAB_FONT_SIZE_PT, DEFAULT_THUMBNAIL_CACHE_BUDGET_MIB, DEFAULT_UI_FONT_SIZE_PT,
    DEFAULT_UI_SCALE, DEFAULT_YT_DLP_COMMAND, DesktopNotificationMode, DockablePanelPrefs,
    EphemeralMediaRole, ExternalOpenRequest, FocusScrollAlignment, ImageScalingMode, LinkEmbedMode, MAX_MEDIA_WARM_BUDGET_MIB, MAX_POST_FONT_SIZE_PT,
    MAX_TAB_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT, MAX_UI_SCALE, MEDIA_WARM_BUDGET_STEP_MIB,
    MIN_MEDIA_WARM_BUDGET_MIB, MIN_POST_FONT_SIZE_PT, MIN_SETTINGS_WINDOW_HEIGHT,
    MIN_SETTINGS_WINDOW_WIDTH, MIN_TAB_FONT_SIZE_PT, MIN_UI_FONT_SIZE_PT, MIN_UI_SCALE,
    MediaPinScope, MediaResidencyConfig, MediaResidencyPolicy, ParsedShellCli,
    PluginArchiveOverride, PluginCardLayoutOverride, PluginCliSubcommand, RetentionPolicy,
    SETTINGS_BUNDLE_VERSION,
    ScrollPrefs, SettingsBundle, ShellSettings, ShortProtocolMapping, SidebarTabStyle, TestSandbox,
    TimestampDisplayMode, UI_SCALE_STEP, cleanup_test_temp_root, default_short_protocols,
    expand_short_protocol, format_shell_help, format_short_protocols_text, is_test_env,
    normalize_media_warm_budget_mib, normalize_post_font_size, normalize_short_protocol_prefix,
    normalize_short_protocols, normalize_tab_font_size, normalize_ui_font_size, normalize_ui_scale,
    is_agent_bridge_cli_subcommand, parse_shell_cli_args, parse_short_protocols_text,
    post_font_scale, scaled_font_pt, strip_profile_dir_args, ui_font_scale,
    test_process_temp_dir, test_temp_root,
};
pub use tab::{
    ClosedTabEntry, ClosedWindowEntry, FlatTabItem, MAX_CLOSED_TABS, MAX_CLOSED_WINDOWS,
    MAX_ROUTE_HISTORY, NavAction, NavOutcome, RouteHistory, RouteHistoryEntry, RouteMeta,
    ShellTabKind, TabBadge, TabId, TabNode, TabSubtree, TabTree, WindowTreeSnapshot,
    sanitize_tab_title,
};
pub use tab_store::PluginTabStore;
pub use tab_view_cache::TabViewCache;
pub use workspace::{
    ClosedHistorySlice, DEFAULT_MAX_TAB_JUMP_LIST_LEN, HistoryDirection, HistoryPruneOp,
    SubtreeDropPos, TabJumpList, TabModifyOp, TabStep, TreeArrange, WindowGeometry,
    WindowWorkspace, WorkspaceEffects, WorkspaceSession, WorkspaceWindow,
};

#[cfg(test)]
mod tests;
