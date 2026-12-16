//! Toolkit-independent runtime services for scry browser shells.

pub mod agent_bridge;
mod agent_queries;
pub mod archive_settings_ui;
pub mod card_layout_settings_ui;
pub mod chrome_models;
pub mod cli_screenshot;
pub mod cookies;
pub mod document_store;
pub mod host_effects;
pub mod http;
pub mod ipc;
pub mod math;
pub mod media;
pub mod media_hydration;
pub mod player;
pub mod plugin;
pub mod plugin_policies;
pub mod profile;
pub mod rate_limiter;
pub mod rolling_cache;
pub mod route;
pub mod router;
pub mod settings_controller;
pub mod settings_spec;
pub mod shell_core;
pub mod sqlite;
pub mod stream_nav;
pub mod text_matcher;
pub mod timestamp;
pub mod unified_feed_spec;
pub mod verified_io;
pub mod workspace;

pub use math::{FormattedMath, format_latex_to_unicode};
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
pub use chrome_models::{
    BlankTabViewModel, ClosedTabHistoryRowModel, ClosedWindowHistoryRowModel,
    ContainerModeBarViewModel, ContainerModeButtonModel, ContainerSurfaceViewModel,
    DormantPluginViewModel, FolderOverviewChildModel, SidebarBadgeKind, SidebarBadgeModel,
    SidebarClosedHistoryModel, SidebarContextMenuModel, SidebarHeaderButtonModel, SidebarRowModel,
    SidebarViewModel, UnclaimedUrlViewModel, project_badge_model, project_blank_tab_model,
    project_closed_history, project_container_mode_bar, project_dormant_plugin_model,
    project_folder_overview_rows, project_node_badge_model, project_sidebar_header_buttons,
    project_sidebar_rows, project_tab_context_menu, project_unclaimed_url_model,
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
    import_cookies_from_sqlite_file, import_from_local_browsers,
    is_sqlite_cookie_file, parse_import_cookies_cli_args, seed_sandbox_chromium_profile,
    seed_sandbox_chromium_profile_with_timestamps, seed_sandbox_gecko_profile,
    seed_sandbox_gecko_profile_with_timestamps,
};

pub use document_store::{
    ArchivedDocumentSummary, DocumentSearchHit, DocumentStore, DocumentStoreStats, DocumentWrite,
    HashedMediaDir, StoredDocumentRecord,
};
pub use host_effects::{
    HostEffectAdapter, HostEffectExecutor, HostEffectPolicyInput, RuntimeEffectBatch,
    ScreenshotRenderJob, evict_closed_tab_private_media, settings_picker_dialog_spec,
    settings_picker_followup_action,
};
pub use http::{
    OriginHttpAccept, OriginHttpError, OriginHttpRequest, OriginHttpResponse, OriginHttpSession,
    SandboxRedirectDecision, SandboxRedirectGuard, is_loopback_url,
};
pub use stream_nav::{
    CatalogNavContext, CatalogNavOutcome, LinearNavContext, StreamNavOutcome,
    compute_live_catalog_columns, dispatch_catalog_action, dispatch_linear_stream_action,
};
pub use agent_bridge::{
    ARCHIVE_EXPLORER_EMPTY_ALL, ARCHIVE_EXPLORER_EMPTY_BODY_SEARCH,
    ARCHIVE_EXPLORER_EMPTY_FILTERED, ARCHIVE_EXPLORER_EXPORT_JSON_LABEL,
    ARCHIVE_EXPLORER_EXPORT_MD_LABEL, ARCHIVE_EXPLORER_SEARCH_BODIES_LABEL, AgentArchiveEntry,
    AgentArchiveListOptions, AgentDocument, AgentFetchOptions, AgentIpcOpenResponse,
    PluginArchiveScanOptions,
    ArchiveSortOrder,
    AgentIpcTabsResponse, AgentMediaItem, AgentPost, AgentSaveMediaResult, AgentSearchHit,
    AgentSearchOptions, AgentSearchScope, AgentTabInfo, ArchiveExportFormat, IpcRpcRequest,
    IpcRpcResponse, execute_agent_cli_subcommand, format_agent_document_export,
    mcp_tool_definitions, open_urls_in_live_gui, query_live_gui_tabs, run_agent_async_blocking,
    run_mcp_stdio_server, truncate_agent_snippet,
};
pub use ipc::{
    IpcIncoming, IpcListener, IpcRpcReplySender, bind_ipc_listener, bind_ipc_listener_for_profile,
    peek_cli_toolkit, resolve_launch_toolkit, resolve_process_launch_toolkit,
    send_external_open_if_running, send_ipc_rpc_discover, send_ipc_rpc_on_socket,
    strip_no_ipc_args, strip_toolkit_args, try_forward_for_profile,
    try_send_urls_to_running_instance, windows_pipe_name_for_socket_path,
};
pub use media::{
    DecodedRgbaBuffer, GifAnimation, GifFrameRgba, MAX_ATLAS_TILE_WIDTH, MAX_SYNC_RGBA_PIXELS,
    SENSITIVE_BLUR_DIM, blur_rgba_box,
    MediaCacheEpoch, MediaResidencyStats, MediaStore, RgbaTile, STREAMING_GIF_RING_FRAMES,
    SharedPrivateBytes, TiledRgbaImage, cap_rgba_buffer, load_capped_rgba_from_bytes,
    slice_rgba_into_sync_tiles, snapshot_shared_private_bytes, try_load_capped_rgba_from_path,
};
pub use player::{
    ExternalMediaPlayer, YtDlpDownloadedMedia, download_with_yt_dlp_and_cookie_store_blocking,
    download_with_yt_dlp_blocking, ephemeral_runtime_base_dir, open_ephemeral_media_player,
    open_ephemeral_media_player_with, open_native_media_player, open_url_in_native_media_player,
    purge_ephemeral_player_files, stage_ephemeral_media_file,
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
    ScreenshotJobTicket, ScreenshotWorkerPool, ScrollAlignMode, ScrollIntent, ScrollOp,
    nested_stream_outcome_to_scroll_intent, stream_scroll_target_to_intent,
    ScrollSlot, SearchMatchStatus, SearchStatus, StreamScreenshotIntent, StreamScrollerKind,
    TabSearchState, TabToastIntent, UNIFIED_FEED_SCREENSHOT_PLUGIN_ID, UnifiedFeedScreenshotJob,
    default_io_worker_threads, screenshot_worker_concurrency,
};
pub use plugin_policies::{
    AuthRecoveryActionEffect, AuthRecoveryResolvedSummary, apply_auth_recovery_resolved,
    apply_plugin_archive_policy, apply_plugin_card_layout_policy, classify_auth_recovery_action,
};
pub use profile::{
    DEFAULT_TOOLKIT_ID, PluginContext, ShellProfile, copy_png_to_system_clipboard,
    launch_external_url, open_local_folder, persist_file_atomic_nonblocking,
    persist_file_nonblocking, resolve_browser_binary_in_dirs, resolve_browser_binary_on_path,
    send_desktop_notification, take_sandboxed_clipboard_png, user_home_dir,
};
pub use rolling_cache::{
    AppRollingCacheStats, DEFAULT_ROLLING_PRUNE_THROTTLE_SECS, RollingPruneItem,
    RollingPruneThrottle, clear_app_rolling_cache, dir_size_bytes, format_bytes_human,
    inspect_app_rolling_cache, plan_rolling_evictions, resolve_unique_saved_media_path,
    sanitize_saved_media_filename, write_saved_media_to_path, write_saved_media_unique,
};
pub use scry_core::TestSandbox;
pub use rate_limiter::{
    BYPASS_MEDIA_CONCURRENCY_CEILING, DEFAULT_BACKGROUND_QUOTA_FLOOR, EndpointBucketConfig,
    EndpointInflightHandle, EndpointMediaPermit, EndpointRateLimitConfig, EndpointRateLimiter,
    RateLimitWindowState, RequestPriority, parse_rate_limit_headers,
};
pub use route::{
    PluginHeaderAction, PluginRoute, PluginRouteMeta, PluginSettingsSection, SYSTEM_PLUGIN_ID,
    SettingsStatus,
};
pub use router::{
    CliDispatchHost, DynPluginMessage, NO_UI_FRONTEND_ERROR, ReconciledPluginStep,
    RouterHeaderAction, RouterMessage, RuntimeCliOutcome, RuntimeRouter, collect_view_descendants,
    decode_plugin_event, format_runtime_shell_help, resolve_and_dispatch_cli,
};
pub use settings_controller::{
    ALL_PLUGINS_COOKIE_SCOPE, ActiveKeybindRecording, DEFAULT_KEYBIND_RECORD_TIMEOUT,
    ExternalLaunchRecord, KeybindDraftKey, KeybindScopeFilter, KeybindTarget, PendingSettingsReset,
    PluginSettingsSummary, ProfilePathKind, RecordingTarget, SettingsAsyncFuture,
    SettingsBackupStatus, SettingsController, SettingsEvent, SettingsOutcome, SettingsPickerKind,
    SettingsPluginHost, SettingsSearchAction, SettingsSearchGroup, SettingsSearchResults,
    SettingsSearchState, ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE,
    normalize_settings_section_id, ordered_search_sections, ordered_settings_sections,
    settings_section_display_title,
};
pub use settings_spec::{
    FileDialogKind, FileDialogRequest, FileDialogSpec, SETTINGS_ROW_STACK_BREAKPOINT,
    SettingsBadgeSpec, SettingsButtonKind, SettingsButtonSpec, SettingsCardSpec,
    SettingsChoiceOption, SettingsControlSpec, SettingsInlineInput, SettingsInputField,
    SettingsPathRowData, SettingsSectionSpec, SettingsTone, parse_hex_rgba,
    should_stack_choice_or_button_row,
};
pub use shell_core::{
    ActiveModal, ActiveSurface, ArchiveExplorerAction, ArchiveExplorerState, ArchivePluginEntry,
    DEFAULT_SIDEBAR_WIDTH, DesktopNotificationRecord, HostCapabilities, HostEffects,
    KeybindCheatSheetAction, KeybindCheatSheetEntry, KeybindCheatSheetGroup,
    KeybindCheatSheetPluginSource, KeybindCheatSheetSectionKind, KeybindCheatSheetState,
    LightboxOriginalFetcher, LightboxRect, LightboxStatus, LightboxStatusTone, LogicalPanelId,
    LogicalPanelState, LogicalPanelUiAction, PanelBounds, MAX_SIDEBAR_WIDTH, MIN_CONTENT_HEIGHT,
    MIN_CONTENT_WIDTH, MIN_SIDEBAR_WIDTH, MediaBytesFetcher, MediaLightboxAction,
    MediaLightboxItem, MediaLightboxRequest, MediaLightboxState, MediaLightboxZoom, PanelFrame,
    OpenTabsSearchAction, OpenTabsSearchState, PendingArchiveDelete, QuickSwitcherAction,
    QuickSwitcherState, RuntimeWindowChrome,
    SavedMediaExportRequest, SettingsWindowFrame, ShellAction, ShellAsyncFuture, ShellBoot,
    ShellCore, ShellFocusRequest, ShellFrame, ViewLifecycleStep, WindowFrame,
    apply_plugin_outcome_core_mutations, apply_settings_tab_section_update,
    archive_entry_display_title, balance_keybind_groups_into_columns,
    build_keybind_cheat_sheet_groups, fit_contained_rect, format_archive_entry_metadata,
    format_archive_entry_scope, resolve_container_view_mode, resolve_target_window,
};
pub use text_matcher::{
    CompiledTextMatcher, DEFAULT_REGEX_SIZE_LIMIT, feed_item_matches_matcher,
    matching_feed_item_indices,
};
pub use sqlite::{RetentionPolicy, open_sqlite_rw};
pub use timestamp::{
    format_last_refreshed_pill, format_last_refreshed_pill_at, format_post_timestamp,
    format_post_timestamp_at, format_relative_elapsed, is_cache_stale,
};
pub use unified_feed_spec::{
    UnifiedFeedMediaClickAction, UnifiedFeedMediaKind, format_unified_feed_source_badge,
    project_unified_feed_card_spec, project_unified_feed_card_spec_with_mode,
    project_unified_feed_screenshot_job, project_unified_feed_stream_card,
    resolve_feed_media_click_action, resolve_feed_quoted_card_url,
    unified_feed_attachment_media_kind, unified_feed_est_inner_width, unified_feed_header_text,
    unified_feed_state_hash, unified_feed_stub_subject, unified_feed_sub_header_lines,
    unified_feed_tile_sub_key, unified_feed_timestamp_display,
};
pub use verified_io::{
    ExpectedMediaDigest, SniffedMediaFormat, check_magic_bytes_on_disk,
    is_challenge_or_error_payload, md5_base64, md5_bytes, md5_hex, sha256_bytes, sha256_hex,
    sniff_audio_extension, sniff_media_extension, sniff_media_format, verify_attachment_payload,
    verify_audio_payload, verify_digest, verify_media_payload, write_atomic_0600,
};
pub use workspace::{RuntimeWindowId, ShellWorkspace};

/// Declarative standalone binary launcher dispatching `--toolkit iced|egui` to the compiled
/// frontend's `BrowserShell::run_standalone` entrypoint or [`RuntimeRouter::run_headless_standalone`].
#[macro_export]
macro_rules! launch_standalone {
    ($profile:expr, $build_plugin:expr $(,)?) => {{
        #[allow(unexpected_cfgs)]
        {
            let launch_tk = $crate::resolve_process_launch_toolkit(
                cfg!(feature = "iced"),
                cfg!(any(feature = "egui", feature = "egui-glow")),
            );
            let profile: $crate::ShellProfile = $profile;
            let build_plugin = $build_plugin;
            match launch_tk {
                #[cfg(any(feature = "egui", feature = "egui-glow"))]
                Some("egui") => {
                    if let Err(err) = scry_egui::BrowserShell::run_standalone(profile, build_plugin)
                    {
                        eprintln!("Error: {err}");
                        ::std::process::exit(1);
                    }
                }
                #[cfg(feature = "iced")]
                Some("iced") => {
                    if let Err(err) = scry_iced::BrowserShell::run_standalone(profile, build_plugin)
                    {
                        eprintln!("Error: {err}");
                        ::std::process::exit(1);
                    }
                }
                _ => {
                    #[cfg(not(any(feature = "iced", feature = "egui", feature = "egui-glow")))]
                    {
                        $crate::RuntimeRouter::run_headless_standalone(profile, build_plugin);
                    }
                    #[cfg(any(feature = "iced", feature = "egui", feature = "egui-glow"))]
                    {
                        let _ = (profile, build_plugin);
                    }
                }
            }
        }
    }};
}

/// Builds the default `EnvFilter` directive string for scry and standalone shell binaries when
/// `RUST_LOG` is unset, enabling `info`-level logs across all workspace shell and plugin crates.
pub fn default_tracing_filter(profile: &ShellProfile) -> String {
    let app_target = profile.app_id.replace('-', "_");
    let toolkit_target = profile.toolkit_id.replace('-', "_");
    let shared_targets = format!(
        "scry=info,scry_core=info,scry_runtime=info,scry_{toolkit_target}=info,scry_plugin_chan=info,scry_plugin_notes=info,scry_plugin_x=info,scry_plugin_reddit=info,scry_plugin_rss=info"
    );
    if app_target == "scry" {
        format!("warn,{shared_targets}")
    } else {
        format!("warn,{app_target}=info,{shared_targets}")
    }
}

/// Initializes the global `tracing_subscriber` formatter writing to `stderr` using `RUST_LOG` if
/// present or [`default_tracing_filter`] (plus any frontend-specific `extra_directives`) otherwise.
///
/// Writing diagnostics to `stderr` keeps `stdout` strictly machine-readable for `scry mcp`
/// JSON-RPC and `--json` CLI subcommands.
pub fn init_shell_tracing(profile: &ShellProfile, extra_directives: &[&str]) {
    let mut default_filter = default_tracing_filter(profile);
    for directive in extra_directives {
        let trimmed = directive.trim();
        if !trimmed.is_empty() {
            default_filter.push(',');
            default_filter.push_str(trimmed);
        }
    }
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_filter)),
        )
        .try_init();
}

#[cfg(test)]
mod tests;
