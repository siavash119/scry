//! Toolkit-independent plugin runtime SDK for `scry` `ViewPlugin`s.
//!
//! Houses every runtime module consumed by site plugins (`PluginCore`, `OriginHttpSession`,
//! `SharedCookieStore`, `DocumentStore`, `MediaStore`, `EndpointRateLimiter`, `SettingsSectionSpec`,
//! `StreamNavigationController`, `AgentBridge` DTOs, and math/timestamp/verified-I/O utilities)
//! without coupling site plugins to `ShellCore`, `RuntimeRouter`, or `SettingsController`.

pub mod agent_dto;
pub mod archive_settings_ui;
pub mod card_layout_settings_ui;
pub mod cli_screenshot;
pub mod cookies;
pub mod document_store;
pub mod http;
pub mod link_embed;
pub mod math;
pub mod media;
pub mod media_hydration;
pub mod media_requests;
pub mod player;
pub mod plugin;
pub mod plugin_policies;
pub mod profile;
pub mod rate_limiter;
pub mod rolling_cache;
pub mod route;
pub mod settings_spec;
pub mod shell_settings_msg;
pub mod sqlite;
pub mod store_coordinator;
pub mod stream_nav;
pub mod text_matcher;
pub mod timestamp;
pub mod verified_io;
pub mod workspace;

pub use agent_dto::{
    ARCHIVE_EXPLORER_EMPTY_ALL, ARCHIVE_EXPLORER_EMPTY_BODY_SEARCH,
    ARCHIVE_EXPLORER_EMPTY_FILTERED, ARCHIVE_EXPLORER_EXPORT_JSON_LABEL,
    ARCHIVE_EXPLORER_EXPORT_MD_LABEL, ARCHIVE_EXPLORER_SEARCH_BODIES_LABEL, AgentArchiveEntry,
    AgentArchiveListOptions, AgentDocument, AgentFetchOptions, AgentIpcOpenResponse,
    AgentIpcTabsResponse, AgentMediaItem, AgentPost, AgentSaveMediaResult, AgentSearchHit,
    AgentSearchOptions, AgentSearchScope, AgentTabInfo, ArchiveExportFormat, ArchiveSortOrder,
    PluginArchiveScanOptions, format_agent_document_export, run_agent_async_blocking,
    truncate_agent_snippet,
};
pub use archive_settings_ui::{
    ArchiveSettingsAction, ArchiveSettingsCardConfig, ArchiveSettingsDrafts, MAX_ROLLING_AGE_DAYS,
    MAX_ROLLING_SIZE_MIB, apply_global_archive_settings_action,
    apply_plugin_archive_override_action, build_archive_settings_card, clamp_rolling_age_days,
    clamp_rolling_size_mib, format_archive_settings_summary, step_rolling_age_days,
    step_rolling_size_mib,
};
pub use card_layout_settings_ui::{
    CardLayoutSettingsAction, CardLayoutSettingsCardConfig, apply_global_card_layout_action,
    apply_plugin_card_layout_override_action, build_card_layout_controls,
    build_card_layout_settings_card, format_max_card_width_display,
};
pub use cli_screenshot::{
    CliScreenshotArgs, CliScreenshotCapabilities, CliScreenshotParseOutcome,
    CliScreenshotRenderOutput, CliScreenshotToolkit, DEFAULT_CLI_SCREENSHOT_WIDTH,
    MAX_CLI_SCREENSHOT_WIDTH, MIN_CLI_SCREENSHOT_WIDTH, NO_UI_RENDERER_SCREENSHOT_ERROR,
    clamp_cli_screenshot_width, cli_invocation_prefix, cli_screenshot_args_specify_width,
    finalize_cli_screenshot, parse_cli_screenshot_args, parse_cli_screenshot_args_or_help,
    resolve_cli_screenshot_toolkit, run_cli_screenshot_outcome, run_cli_screenshot_with_renderers,
};
pub use cookies::{
    BrowserCookieImportReport, BrowserKind, CookieCliImportSummary, CookieCliTarget,
    DetectedBrowserProfile, IMPORT_COOKIES_SYNOPSIS, PluginCookieTarget, SharedCookieStore,
    UnifiedImportCookiesArgs, browser_root_candidates_for_os, build_cookie_import_source_options,
    current_unix_timestamp, derive_chromium_user_agent_for_os, derive_gecko_user_agent_for_os,
    discover_browser_profiles_in_dirs, discover_local_browser_profiles,
    discover_local_browser_roots, execute_import_cookies_cli_on_targets,
    format_chromium_user_agent_for_os, format_gecko_user_agent_for_os,
    import_cookies_from_browser_dirs, import_cookies_from_browser_dirs_with_secret_provider,
    import_cookies_from_source, import_cookies_from_source_with_secret_provider,
    import_cookies_from_sqlite_file, import_from_local_browsers, is_sqlite_cookie_file,
    parse_import_cookies_cli_args, seed_sandbox_chromium_profile,
    seed_sandbox_chromium_profile_with_timestamps, seed_sandbox_gecko_profile,
    seed_sandbox_gecko_profile_with_timestamps,
};
pub use document_store::{
    ArchivedDocumentSummary, DocumentSearchHit, DocumentStore, DocumentStoreStats, DocumentWrite,
    HashedMediaDir, StoredDocumentRecord,
};
pub use http::{
    DEFAULT_PROXY_CONNECTIVITY_PROBE_URL, OriginHttpAccept, OriginHttpError, OriginHttpRequest,
    OriginHttpResponse, OriginHttpSession, SandboxRedirectDecision, SandboxRedirectGuard,
    build_origin_http_client, build_origin_http_client_with_proxy, build_public_cookieless_client,
    build_public_cookieless_client_with_proxy, is_loopback_url, test_proxy_connectivity,
    test_proxy_connectivity_url,
};
pub use link_embed::{
    DEFAULT_EMBED_CACHE_MAX_ENTRIES, DEFAULT_EMBED_CACHE_TTL, DEFAULT_EMBED_HTTP_TIMEOUT,
    DEFAULT_X_OEMBED_BASE, DEFAULT_YOUTUBE_OEMBED_BASE, DEFAULT_YOUTUBE_THUMB_BASE,
    EMBED_X_BUCKET, EMBED_YOUTUBE_BUCKET, LinkEmbedAction, LinkEmbedEndpoints,
    LinkEmbedResolvedEvent, LinkEmbedService, LinkEmbedServiceConfig, MAX_EMBED_THUMB_BYTES,
    MAX_OEMBED_JSON_BYTES, PluginLinkEmbedHost, decode_link_embed_hint_action,
    decode_link_embed_hint_payload, encode_link_embed_hint_payload,
    hydrate_private_embed_thumbnail_for_tab, resolve_embed_browser_url,
};
pub use math::{FormattedMath, format_latex_to_unicode};
pub use media::{
    DecodedRgbaBuffer, GifAnimation, GifFrameRgba, MAX_ATLAS_TILE_WIDTH, MAX_SYNC_RGBA_PIXELS,
    MediaCacheEpoch, MediaResidencyStats, MediaStore, RgbaTile, SENSITIVE_BLUR_DIM,
    STREAMING_GIF_RING_FRAMES, SharedPrivateBytes, TiledRgbaImage, blur_rgba_box, cap_rgba_buffer,
    load_capped_rgba_from_bytes, slice_rgba_into_sync_tiles, snapshot_shared_private_bytes,
    try_load_capped_rgba_from_path,
};
pub use media_requests::{
    LightboxOriginalFetcher, MediaBytesFetcher, MediaLightboxItem, MediaLightboxRequest,
    SavedMediaExportRequest,
};
pub use player::{
    ExternalMediaPlayer, YtDlpDownloadedMedia, download_with_yt_dlp_and_cookie_store_blocking,
    download_with_yt_dlp_and_cookie_store_blocking_with_proxy, download_with_yt_dlp_blocking,
    download_with_yt_dlp_blocking_with_proxy, ephemeral_runtime_base_dir,
    open_ephemeral_media_player, open_ephemeral_media_player_with, open_native_media_player,
    open_native_media_player_with_proxy, open_url_in_native_media_player,
    open_url_in_native_media_player_with_proxy, purge_ephemeral_player_files,
    stage_ephemeral_media_file,
};
pub use plugin::{
    AuthRecoveryRequest, AuthRecoveryResolution, ClipboardPayload, ClipboardReadData,
    ClipboardReadKind, ClipboardReadRequest, CrossUrlMode, CrossUrlRequest, FocusCycleIntent,
    FocusTarget, InFlightTaskGuard, InFlightTracker, LivePluginTab, OpenPanelInfo, OpenTabMatch,
    PluginAgentOps, PluginBoxFuture, PluginCore, PluginEvent, PluginHeaderContext,
    PluginInputEvent, PluginInputRole, PluginOutcome, PluginPanelAction, PluginScreenshotRequest,
    PluginSnapshot, PluginStateRef, PluginSubscriptions, PluginTask, PluginTimerSpec,
    PluginTopology, PluginUpdateContext, PluginWakeupSpec, PreparedStreamScreenshot,
    RegisteredPluginTypes, RenderedScreenshot, RouteInPlaceUpdate, ScreenshotCancelToken,
    ScreenshotJobTicket, ScreenshotWorkerPool, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot,
    SearchMatchStatus, SearchStatus, StreamScreenshotIntent, StreamScrollerKind, TabSearchState,
    TabToastIntent, UNIFIED_FEED_SCREENSHOT_PLUGIN_ID, UnifiedFeedScreenshotJob,
    default_io_worker_threads, nested_stream_outcome_to_scroll_intent, normalize_local_file_path,
    parse_clipboard_file_uris, screenshot_worker_concurrency, stream_scroll_target_to_intent,
};
pub use plugin_policies::{
    AuthRecoveryActionEffect, AuthRecoveryResolvedSummary, apply_auth_recovery_resolved,
    apply_plugin_archive_policy, apply_plugin_card_layout_policy, classify_auth_recovery_action,
};
pub use profile::{
    DEFAULT_TOOLKIT_ID, PluginContext, ShellProfile, copy_png_to_system_clipboard,
    ensure_default_notification_icon_for_variant, launch_external_url, load_app_icon_rgba,
    load_tray_icon_32_rgba, load_tray_icon_rgba, open_local_folder,
    persist_file_atomic_nonblocking, persist_file_nonblocking, resolve_browser_binary_in_dirs,
    resolve_browser_binary_on_path, send_desktop_notification, take_sandboxed_clipboard_png,
    try_send_desktop_notification, user_home_dir, validate_external_http_url,
};
pub use rate_limiter::{
    BYPASS_MEDIA_CONCURRENCY_CEILING, DEFAULT_BACKGROUND_QUOTA_FLOOR, EndpointBucketConfig,
    EndpointInflightHandle, EndpointMediaPermit, EndpointRateLimitConfig, EndpointRateLimiter,
    RateLimitWindowState, RequestPriority, parse_rate_limit_headers,
};
pub use rolling_cache::{
    AppRollingCacheStats, DEFAULT_ROLLING_PRUNE_THROTTLE_SECS, RollingPruneItem,
    RollingPruneThrottle, clear_app_rolling_cache, dir_size_bytes, format_bytes_human,
    inspect_app_rolling_cache, plan_rolling_evictions, resolve_unique_saved_media_path,
    sanitize_saved_media_filename, write_saved_media_to_path, write_saved_media_unique,
};
pub use route::{
    PluginHeaderAction, PluginRoute, PluginRouteMeta, PluginSettingsSection, SYSTEM_PLUGIN_ID,
    SettingsStatus,
};
pub use scry_core::TestSandbox;
pub use settings_spec::{
    FileDialogKind, FileDialogRequest, FileDialogSpec, SETTINGS_ROW_STACK_BREAKPOINT,
    SettingsBadgeSpec, SettingsButtonKind, SettingsButtonSpec, SettingsCardSpec,
    SettingsChoiceOption, SettingsControlSpec, SettingsInlineInput, SettingsInputField,
    SettingsPathRowData, SettingsSectionSpec, SettingsTone, parse_hex_rgba,
    should_stack_choice_or_button_row,
};
pub use shell_settings_msg::{
    KeybindDraftKey, KeybindScopeFilter, KeybindTarget, RecordingTarget, ShellSettingsMessage,
};
pub use sqlite::{RetentionPolicy, open_sqlite_rw};
pub use store_coordinator::{
    ArchiveMutationState, ArchiveMutationToken, ArchiveReconcileOutcome, StoreCoordinator,
};
pub use stream_nav::{
    CatalogNavContext, CatalogNavOutcome, LinearNavContext, StreamNavOutcome,
    compute_live_catalog_columns, dispatch_catalog_action, dispatch_linear_stream_action,
};
pub use text_matcher::{
    CompiledTextMatcher, DEFAULT_REGEX_SIZE_LIMIT, feed_item_matches_matcher,
    matching_feed_item_indices,
};
pub use timestamp::{
    format_last_refreshed_pill, format_last_refreshed_pill_at, format_post_timestamp,
    format_post_timestamp_at, format_relative_elapsed, is_cache_stale,
};
pub use verified_io::{
    ExpectedMediaDigest, SniffedMediaFormat, check_magic_bytes_on_disk,
    is_challenge_or_error_payload, md5_base64, md5_bytes, md5_hex, sha256_bytes, sha256_hex,
    sniff_audio_extension, sniff_media_extension, sniff_media_format, verify_attachment_payload,
    verify_audio_payload, verify_digest, verify_media_payload, write_atomic_0600,
};
pub use workspace::{RuntimeWindowId, ShellWorkspace};
