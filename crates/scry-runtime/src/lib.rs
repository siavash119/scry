//! Toolkit-independent runtime services for scry browser shells.

pub mod agent_bridge;
mod agent_queries;
pub mod archive_settings_ui;
pub mod card_layout_settings_ui;
pub mod chrome_models;
pub mod cli_screenshot;
pub mod cookies;
pub mod host_effects;
pub mod http;
pub mod ipc;
pub mod media;
pub mod media_hydration;
pub mod player;
pub mod plugin;
pub mod profile;
pub mod rate_limiter;
pub mod rolling_cache;
pub mod route;
pub mod router;
pub mod settings_controller;
pub mod settings_spec;
pub mod shell_core;
pub mod sqlite;
pub mod text_matcher;
pub mod timestamp;
pub mod unified_feed_spec;
pub mod verified_io;
pub mod workspace;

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

pub use host_effects::{
    HostEffectAdapter, HostEffectExecutor, HostEffectPolicyInput, RuntimeEffectBatch,
    ScreenshotRenderJob, evict_closed_tab_private_media, settings_picker_dialog_spec,
    settings_picker_followup_action,
};
pub use http::{SandboxRedirectDecision, SandboxRedirectGuard, is_loopback_url};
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
    TabSearchState, UNIFIED_FEED_SCREENSHOT_PLUGIN_ID, UnifiedFeedScreenshotJob,
    default_io_worker_threads, screenshot_worker_concurrency,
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
mod tests {
    use super::*;
    use scry_core::{ShellTabKind, TabTree, TestSandbox, WindowGeometry};
    use serde::{Deserialize, Serialize};
    use std::path::Path;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct SampleRoute {
        board: String,
        thread_id: u64,
    }

    #[test]
    fn test_scry_runtime_zero_gui_dependencies_and_profile_route_workspace_player() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("read manifest");
        for banned in ["iced", "scry-iced", "wgpu", "tiny-skia", "egui", "rfd"] {
            assert!(
                !manifest.contains(banned),
                "scry-runtime Cargo.toml must not depend on GUI crate '{banned}'"
            );
        }

        fn strip_launch_standalone_macro(source: &str) -> String {
            let Some(start) = source.find("macro_rules! launch_standalone") else {
                return source.to_string();
            };
            let mut depth = 0usize;
            let mut saw_open = false;
            let mut end = source.len();
            for (offset, ch) in source[start..].char_indices() {
                if ch == '{' {
                    depth += 1;
                    saw_open = true;
                } else if ch == '}' && depth > 0 {
                    depth -= 1;
                    if saw_open && depth == 0 {
                        end = start + offset + ch.len_utf8();
                        break;
                    }
                }
            }
            format!("{}{}", &source[..start], &source[end..])
        }

        fn check_src_dir(dir: &Path) {
            for entry in std::fs::read_dir(dir).expect("read src dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    check_src_dir(&path);
                } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                    let src = std::fs::read_to_string(&path).expect("read rs");
                    let raw_prod = src.split("#[cfg(test)]").next().unwrap_or(&src);
                    let prod = if path.ends_with("crates/scry-runtime/src/lib.rs") {
                        strip_launch_standalone_macro(raw_prod)
                    } else {
                        raw_prod.to_string()
                    };
                    for banned in [
                        "iced::",
                        "use iced",
                        "scry_iced",
                        "wgpu",
                        "tiny_skia",
                        "egui::",
                        "use egui",
                        "scry_egui",
                        "rfd::",
                    ] {
                        assert!(
                            !prod.contains(banned),
                            "scry-runtime source {:?} must not reference '{banned}'",
                            path
                        );
                    }
                }
            }
        }
        check_src_dir(&manifest_dir.join("src"));

        // ShellProfile + toolkit_id socket scoping + PluginContext
        let sandbox = TestSandbox::new("scry_runtime_profile");
        let iced_prof = ShellProfile::multi_plugin("scry", "scry")
            .with_toolkit_id("iced")
            .with_profile_dir(sandbox.path());
        let egui_prof = ShellProfile::multi_plugin("scry", "scry")
            .with_toolkit_id("egui")
            .with_profile_dir(sandbox.path());
        assert_eq!(iced_prof.config_dir, egui_prof.config_dir);
        assert_eq!(iced_prof.data_dir, egui_prof.data_dir);
        assert_eq!(
            iced_prof.runtime_socket_path,
            sandbox.path().join("run").join("scry").join("scry-iced.sock")
        );
        assert_eq!(
            egui_prof.runtime_socket_path,
            sandbox.path().join("run").join("scry").join("scry-egui.sock")
        );

        let ctx = iced_prof.plugin_context("chan");
        assert_eq!(
            ctx.config_file,
            sandbox.path().join("config").join("plugins").join("chan.json")
        );
        assert_eq!(
            ctx.default_data_subdir("storage"),
            sandbox
                .path()
                .join("data")
                .join("plugins")
                .join("chan")
                .join("storage")
        );

        // PluginRoute + OnceLock cache + RuntimeWindowId + ShellWorkspace
        let typed_route = SampleRoute {
            board: "g".to_string(),
            thread_id: 110203754,
        };
        let env = PluginRoute::from_typed(
            "chan",
            PluginRouteMeta {
                canonical_uri: Some("https://boards.4chan.org/g/thread/110203754".to_string()),
                default_title: "/g/110203754".to_string(),
                icon: "🍀".to_string(),
                display_type: "Thread".to_string(),
            },
            &typed_route,
        )
        .expect("encode PluginRoute");
        let first_ptr = env.typed::<SampleRoute>().expect("decode typed") as *const SampleRoute;
        let second_ptr = env.typed::<SampleRoute>().expect("decode cached") as *const SampleRoute;
        assert_eq!(first_ptr, second_ptr, "PluginRoute::typed must return cached pointer");

        let mut tree = TabTree::new();
        tree.add_tab(None, "/g/110203754".to_string(), ShellTabKind::View(env));
        let wid1 = RuntimeWindowId::unique();
        let wid2 = RuntimeWindowId::unique();
        assert_ne!(wid1, wid2);
        let (ws, _) = ShellWorkspace::from_single_tree(wid1, tree, WindowGeometry::default());
        let json = ws.to_session_json().expect("serialize session");
        let (restored, _) =
            ShellWorkspace::from_session_json(&json, RuntimeWindowId::unique).expect("restore session");
        assert_eq!(restored.len(), 1);

        // ExternalMediaPlayer sandbox safety
        let player = ExternalMediaPlayer::with_command("mpv --no-terminal");
        assert!(player.play("https://example.org/clip.webm", true).is_ok());
        assert!(player.play("   ", true).is_err());
        assert!(open_native_media_player("/tmp/video.mp4", true).is_ok());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_toolkit_namespaced_ipc_isolation_stale_cleanup_and_no_ipc_bypass() {
        use scry_core::ExternalOpenRequest;

        let sandbox = TestSandbox::new("scry_runtime_ipc");
        let iced_prof = ShellProfile::multi_plugin("scry", "scry")
            .with_toolkit_id("iced")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);
        let egui_prof = ShellProfile::multi_plugin("scry", "scry")
            .with_toolkit_id("egui")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(true);

        // Stale socket file without listener returns false and cleans up stale file
        if let Some(parent) = iced_prof.runtime_socket_path.parent() {
            std::fs::create_dir_all(parent).expect("create sock parent");
        }
        {
            let stale_listener =
                std::os::unix::net::UnixListener::bind(&iced_prof.runtime_socket_path)
                    .expect("bind stale socket");
            drop(stale_listener);
        }
        assert!(iced_prof.runtime_socket_path.exists());
        assert!(!try_send_urls_to_running_instance(
            &iced_prof.runtime_socket_path,
            &ExternalOpenRequest::default()
        ));

        // Bind both toolkits concurrently in the same profile directory
        let iced_listener = bind_ipc_listener(&iced_prof.runtime_socket_path)
            .await
            .expect("bind iced listener");
        let egui_listener = bind_ipc_listener(&egui_prof.runtime_socket_path)
            .await
            .expect("bind egui listener");

        // --no-ipc CLI resolution in scry-runtime bypasses forwarding even when listener is active, and skips listener binding
        let empty_router = RuntimeRouter::new();
        let RuntimeCliOutcome::GuiLaunch {
            profile: disabled_prof,
            request: no_ipc_req,
        } = resolve_and_dispatch_cli(
            &empty_router,
            iced_prof.clone(),
            &["--no-ipc".to_string(), "note:side_by_side".to_string()],
        )
        .expect("resolve --no-ipc cli")
        else {
            panic!("expected GuiLaunch for --no-ipc");
        };
        assert_eq!(no_ipc_req.urls, vec!["note:side_by_side".to_string()]);
        assert!(!disabled_prof.ipc_enabled);
        assert!(!try_forward_for_profile(&disabled_prof, &no_ipc_req));
        assert!(
            bind_ipc_listener_for_profile(&disabled_prof)
                .await
                .expect("disabled listener check")
                .is_none()
        );

        // Forwarding to iced vs egui routes strictly to the matching toolkit's listener
        let iced_prof_clone = iced_prof.clone();
        let send_iced = tokio::task::spawn_blocking(move || {
            let req = ExternalOpenRequest {
                urls: vec!["note:for_iced".to_string()],
                ..ExternalOpenRequest::default()
            };
            try_forward_for_profile(&iced_prof_clone, &req)
        });
        let got_iced = iced_listener.next_request().await.expect("iced request");
        assert!(send_iced.await.expect("join iced sender"));
        assert_eq!(got_iced.urls, vec!["note:for_iced".to_string()]);

        let egui_prof_clone = egui_prof.clone();
        let send_egui = tokio::task::spawn_blocking(move || {
            let req = ExternalOpenRequest {
                urls: vec!["note:for_egui".to_string()],
                background: true,
                ..ExternalOpenRequest::default()
            };
            try_forward_for_profile(&egui_prof_clone, &req)
        });
        let got_egui = egui_listener.next_request().await.expect("egui request");
        assert!(send_egui.await.expect("join egui sender"));
        assert_eq!(got_egui.urls, vec!["note:for_egui".to_string()]);
        assert!(got_egui.background);
    }

    #[test]
    fn test_settings_controller_relocation_plugin_persistence_bundle_roundtrip_and_factory_reset() {
        use scry_core::{PluginKeybindSpec, ShellCommand, ThemePreset};
        use std::collections::HashMap;

        #[derive(Default)]
        struct MockHost {
            notes_font_size: u32,
            recompiled_count: usize,
        }

        impl SettingsPluginHost for MockHost {
            fn registered_ids(&self) -> Vec<&str> {
                vec!["notes"]
            }

            fn settings_summaries(
                &self,
                settings: & scry_core::ShellSettings,
                _is_standalone: bool,
            ) -> Vec<PluginSettingsSummary> {
                vec![PluginSettingsSummary {
                    plugin_id: "notes".to_string(),
                    plugin_name: "Notes".to_string(),
                    short_name: "Notes".to_string(),
                    description: "Reference notes".to_string(),
                    enabled: settings.is_plugin_enabled("notes"),
                    sections: vec![("general".to_string(), "General".to_string())],
                    keybind_specs: self.plugin_keybind_specs("notes"),
                }]
            }

            fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec> {
                if plugin_id == "notes" {
                    vec![PluginKeybindSpec {
                        action_id: "new_note".to_string(),
                        label: "New Note".to_string(),
                        default_sequences: vec!["n".to_string()],
                        allow_while_input_focused: false,
                        category: None,
                        scope: scry_core::KeybindScope::Tab,
                    }]
                } else {
                    Vec::new()
                }
            }

            fn recompile_plugin_keybinds(&mut self, _settings: &scry_core::ShellSettings) {
                self.recompiled_count += 1;
            }

            fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
                let mut m = HashMap::new();
                m.insert(
                    "notes".to_string(),
                    serde_json::json!({ "font_size": self.notes_font_size }),
                );
                m
            }

            fn import_all_plugin_settings_with_writer(
                &mut self,
                plugins: &HashMap<String, serde_json::Value>,
                profile: &ShellProfile,
                settings: &scry_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) -> Result<usize, String> {
                let mut applied = 0usize;
                if let Some(val) = plugins.get("notes") {
                    self.notes_font_size = val
                        .get("font_size")
                        .and_then(|v| v.as_u64())
                        .ok_or_else(|| "invalid notes font_size".to_string())?
                        as u32;
                    let ctx = profile.plugin_context_for("notes", settings);
                    let json = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
                    write_fn(&ctx.config_file, &json);
                    applied += 1;
                }
                Ok(applied)
            }

            fn save_plugin_settings_with_writer(
                &self,
                plugin_id: &str,
                profile: &ShellProfile,
                settings: &scry_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) {
                if plugin_id == "notes" {
                    let ctx = profile.plugin_context_for("notes", settings);
                    let val = serde_json::json!({ "font_size": self.notes_font_size });
                    if let Ok(json) = serde_json::to_string_pretty(&val) {
                        write_fn(&ctx.config_file, &json);
                    }
                }
            }

            fn reset_plugin_settings_with_writer(
                &mut self,
                plugin_id: &str,
                profile: &ShellProfile,
                settings: &scry_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) -> bool {
                if plugin_id == "notes" {
                    self.notes_font_size = 14;
                    self.save_plugin_settings_with_writer("notes", profile, settings, write_fn);
                    true
                } else {
                    false
                }
            }

            fn reset_all_plugin_settings_with_writer(
                &mut self,
                profile: &ShellProfile,
                settings: &scry_core::ShellSettings,
                write_fn: &mut dyn FnMut(&Path, &str),
            ) {
                let _ = self.reset_plugin_settings_with_writer("notes", profile, settings, write_fn);
            }
        }

        let sandbox = TestSandbox::new("scry_runtime_settings_ctrl");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let mut host = MockHost {
            notes_font_size: 18,
            recompiled_count: 0,
        };

        // Theme + custom color + keybind conflict stripping
        let _ = ctrl.set_global_theme("tomorrow");
        assert_eq!(ctrl.global_colors(), &ThemePreset::Tomorrow.colors());
        ctrl.set_shell_keybind("toggle_sidebar", "Ctrl+l");
        assert_eq!(
            ctrl.compiled_keybinds()
                .get(&scry_core::KeybindChord::parse("Ctrl+l").expect("chord")),
            Some(ShellCommand::ToggleSidebar)
        );
        ctrl.set_plugin_keybind("notes", "new_note", "c", &mut host);
        assert_eq!(host.recompiled_count, 1);

        // Relocate config directory and verify two-stage bootstrap recovery + plugin JSON save
        let relocated_cfg = sandbox.path().join("relocated_cfg");
        let _ = ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, Some(relocated_cfg.clone()));
        assert_eq!(ctrl.profile().config_dir, relocated_cfg);
        ctrl.save_plugin_settings("notes", &host);
        assert_eq!(
            ctrl.read_plugin_settings_json("notes"),
            Some(serde_json::json!({ "font_size": 18 }))
        );

        let reloaded = ctrl.reload_from_io();
        assert_eq!(reloaded.theme, "tomorrow");
        assert_eq!(reloaded.profile().config_dir, relocated_cfg);

        // Export SettingsBundle (portable: custom_config_dir stripped) -> reset -> import back
        let bundle_path = sandbox.path().join("portable_bundle.json");
        let _ = ctrl.export_to_path(&bundle_path, &host);
        assert!(bundle_path.is_file());

        ctrl.request_reset(PendingSettingsReset::AllSettings);
        let _ = ctrl.confirm_pending_reset(&mut host);
        assert_eq!(ctrl.theme, "dark");
        assert_eq!(host.notes_font_size, 14);
        assert_eq!(ctrl.profile().config_dir, sandbox.path().join("config"));

        // Re-apply custom_config_dir on target machine and ensure import preserves machine-local dir
        let _ = ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, Some(relocated_cfg.clone()));
        let _ = ctrl.import_from_path(&bundle_path, &mut host);
        assert_eq!(ctrl.theme, "tomorrow");
        assert_eq!(host.notes_font_size, 18);
        assert_eq!(ctrl.profile().config_dir, relocated_cfg);
    }

    #[tokio::test]
    async fn test_media_store_header_probe_capped_preview_gif_tiled_worker_coalescing_and_private_epoch_purge()
     {
        use scry_core::MediaKey;
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, ImageFormat, Rgba, RgbaImage};
        use std::io::Cursor;
        use std::time::Duration;

        fn encode_png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
            let img = RgbaImage::from_pixel(w, h, Rgba(color));
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
                .expect("encode png");
            buf
        }

        fn encode_gif() -> Vec<u8> {
            let mut buf = Vec::new();
            {
                let mut enc = GifEncoder::new(&mut buf);
                enc.set_repeat(Repeat::Infinite).expect("repeat");
                let f1 = Frame::from_parts(
                    RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(70, 1),
                );
                let f2 = Frame::from_parts(
                    RgbaImage::from_pixel(4, 4, Rgba([0, 255, 0, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(130, 1),
                );
                enc.encode_frames([f1, f2]).expect("encode frames");
            }
            buf
        }

        let sandbox = TestSandbox::new("scry_runtime_media_store");
        let pub_sub = sandbox.join("__private__");
        std::fs::create_dir_all(&pub_sub).expect("create __private__ folder");
        let pub_path = pub_sub.join("hd_wall.png");
        std::fs::write(&pub_path, encode_png(2400, 1600, [20, 90, 180, 255]))
            .expect("write pub png");
        let pub_key = MediaKey::from(pub_path.as_path());

        let mut store = MediaStore::new();
        store.set_progressive_async(true);

        // 1. Header-only dimension probing does not decode full RGBA pixels
        assert_eq!(store.resolve_full_dimensions(&pub_key), Some((2400, 1600)));
        assert!(!store.has_cached_full_media(&pub_key));

        // 2. Preview buffer is capped strictly <= MAX_SYNC_RGBA_PIXELS (512_000)
        let preview = store
            .resolve_preview_buffer(&pub_key)
            .expect("capped preview");
        assert!(preview.width * preview.height <= MAX_SYNC_RGBA_PIXELS);
        assert_eq!(
            preview.rgba.len(),
            (preview.width as usize) * (preview.height as usize) * 4
        );

        // 3. GIF animation RGBA frame decoding & timing
        let priv_gif_key = MediaKey::ephemeral("secret.gif");
        store.store_private_bytes(&priv_gif_key, encode_gif());
        let gif = store.ensure_gif(&priv_gif_key).expect("decode gif");
        assert_eq!(gif.frame_count(), 2);
        assert_eq!(gif.total_duration, Duration::from_millis(200));
        assert_eq!(
            gif.frame_at(Duration::from_millis(10)).expect("f0").rgba[0..4],
            [255, 0, 0, 255]
        );
        assert_eq!(
            gif.frame_at(Duration::from_millis(90)).expect("f1").rgba[0..4],
            [0, 255, 0, 255]
        );

        // 4. Background worker CatmullRom sub-512k <=2048px tile slicing, Notify wakeup & 35ms resize coalescing
        let notify = store.completion_notify();
        let notified = notify.notified();
        assert!(store.peek_or_enqueue_tiled_rgba(&pub_key, 2400, 1600).is_none());
        tokio::time::timeout(Duration::from_secs(5), notified)
            .await
            .expect("worker completion notify");
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        let tiled = store
            .peek_or_enqueue_tiled_rgba(&pub_key, 2400, 1600)
            .expect("cached 2400x1600 tiles");
        assert!(tiled.tiles.len() > 1);
        for tile in &tiled.tiles {
            assert!(tile.width <= MAX_ATLAS_TILE_WIDTH);
            assert!(tile.width * tile.height <= MAX_SYNC_RGBA_PIXELS);
        }
        assert_eq!(store.cached_tiled_render_count_for(&pub_key), 1);

        for w in [700u32, 720, 740, 760, 780, 800, 820, 840, 860, 900] {
            let h = (w * 2) / 3;
            assert!(store.peek_or_enqueue_tiled_rgba(&pub_key, w, h).is_none());
        }
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        assert!(store.has_cached_tiled_render(&pub_key, 900, 600));
        assert!(
            !store.has_cached_tiled_render(&pub_key, 2400, 1600),
            "Superseded 2400x1600 tile render must be pruned immediately once 900x600 completes"
        );
        assert_eq!(store.cached_tiled_render_count_for(&pub_key), 1);

        // 5. PrivateTab epoch invalidation rejects in-flight worker decode and purges all private caches,
        // while a point-in-time `snapshot_shared_private_bytes` remains detached & immutable for off-thread screenshots!
        let secret_img_key = MediaKey::ephemeral("in_flight_secret.png");
        store.store_private_bytes(&secret_img_key, encode_png(2200, 1500, [200, 30, 120, 255]));
        let detached_snapshot = snapshot_shared_private_bytes(store.private_bytes());
        let pre_epoch = store.current_epoch_for(&secret_img_key).expect("secret epoch");
        assert!(store.peek_or_enqueue_tiled_rgba(&secret_img_key, 1600, 1100).is_none());
        std::thread::sleep(Duration::from_millis(15));

        store.clear_private();
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));

        assert!(!store.is_epoch_valid(&secret_img_key, pre_epoch));
        assert!(!store.has_private_bytes(&secret_img_key));
        assert!(
            detached_snapshot
                .read()
                .expect("read snapshot")
                .contains_key("in_flight_secret.png"),
            "Point-in-time SharedPrivateBytes snapshot must stay isolated from concurrent clear_private()"
        );

        let bound = screenshot_worker_concurrency();
        assert!((1..=2).contains(&bound));
        let pool = ScreenshotWorkerPool::new(2);
        assert_eq!(pool.worker_count(), 2);
        assert_eq!(
            pool.worker_thread_names(),
            vec![
                "scry-screenshot-worker-0".to_string(),
                "scry-screenshot-worker-1".to_string(),
            ]
        );
        let active_now = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let peak_seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let persist_peak = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for idx in 0..6u32 {
            let active_render = std::sync::Arc::clone(&active_now);
            let active_persist = std::sync::Arc::clone(&active_now);
            let peak_render = std::sync::Arc::clone(&peak_seen);
            let peak_persist = std::sync::Arc::clone(&persist_peak);
            let submitted = pool.submit(
                Box::new(move |res| {
                    // Verify `on_complete` (buffer persistence) runs BEFORE releasing the worker slot!
                    let cur = active_persist.load(std::sync::atomic::Ordering::SeqCst);
                    peak_persist.fetch_max(cur, std::sync::atomic::Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(8));
                    active_persist.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    let tname = std::thread::current()
                        .name()
                        .unwrap_or_default()
                        .to_string();
                    (idx, res.is_ok(), tname)
                }),
                move |cancel| {
                    if cancel.is_aborted() {
                        return None;
                    }
                    let cur = active_render.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    peak_render.fetch_max(cur, std::sync::atomic::Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(8));
                    Some(Ok(RenderedScreenshot {
                        width: 2,
                        height: 2,
                        rgba: std::sync::Arc::new(vec![0u8; 16]),
                        png_bytes: vec![1, 2, 3],
                    }))
                },
                || {},
            );
            assert!(submitted.is_ok());
        }
        assert!(pool.wait_idle(Duration::from_secs(5)));
        let drained = pool.drain_ready::<(u32, bool, String)>();
        let mut completed = Vec::with_capacity(drained.len());
        for item in drained {
            assert!(item.1);
            assert!(
                item.2.starts_with("scry-screenshot-worker-"),
                "job must run on persistent screenshot worker, got {}",
                item.2
            );
            completed.push(item.0);
        }
        assert_eq!(completed, vec![0, 1, 2, 3, 4, 5]);
        assert!(
            peak_seen.load(std::sync::atomic::Ordering::SeqCst) <= 2,
            "ScreenshotWorkerPool peak render+persist concurrency must never exceed 2"
        );
        assert!(
            persist_peak.load(std::sync::atomic::Ordering::SeqCst) <= 2,
            "on_complete persistence must execute inside the bounded worker slot"
        );
        // Failed-enqueue safety: once shut down, submit synchronously invokes `on_complete(Err(...))`
        pool.shutdown();
        let shut_fallback = pool.submit(
            Box::new(|res| res.err().unwrap_or_default()),
            |_| None,
            || {},
        );
        assert!(
            matches!(shut_fallback, Err(ref e) if e.contains("unavailable")),
            "Shut-down ScreenshotWorkerPool must synchronously fire on_complete(Err(...))"
        );
        assert!(!store.has_cached_full_media(&secret_img_key));
        assert_eq!(store.resolve_full_dimensions(&secret_img_key), None);
        assert!(store.resolve_preview_buffer(&secret_img_key).is_none());
        assert!(store.get_gif(&priv_gif_key).is_none());
        // Public disk image inside "__private__" folder remains cached & valid!
        assert!(store.has_cached_tiled_render(&pub_key, 900, 600));
    }

    #[tokio::test]
    async fn test_screenshot_worker_pool_sequence_ordered_drain_wait_idle_and_abort() {
        use std::sync::{Arc, Barrier, Condvar, Mutex};
        use std::time::Duration;

        let pool = ScreenshotWorkerPool::new(2);
        assert_eq!(pool.in_flight_count(), 0);
        assert_eq!(pool.pending_count(), 0);
        assert!(!pool.is_aborted());

        // 1. Out-of-order worker completion: seq 1 blocks until seq 2 finishes, yet `drain_ready`
        // holds seq 2 behind seq 1 and yields `[1, 2]` in strict monotonic dispatch order!
        let seq1_entered = Arc::new(Barrier::new(2));
        let release_seq1 = Arc::new((Mutex::new(false), Condvar::new()));
        let seq2_done = Arc::new((Mutex::new(false), Condvar::new()));

        let s1_enter_worker = Arc::clone(&seq1_entered);
        let s1_rel_worker = Arc::clone(&release_seq1);
        let ticket1 = pool
            .submit(
                Box::new(|res: Result<RenderedScreenshot, String>| (1_u64, res.is_ok())),
                move |cancel| {
                    s1_enter_worker.wait();
                    let (lock, cvar) = &*s1_rel_worker;
                    let mut go = lock.lock().expect("lock");
                    while !*go && !cancel.is_aborted() {
                        go = cvar.wait(go).expect("wait");
                    }
                    (!cancel.is_aborted()).then_some(Ok(RenderedScreenshot {
                        width: 10,
                        height: 10,
                        rgba: Arc::new(vec![0; 400]),
                        png_bytes: vec![1],
                    }))
                },
                || {},
            )
            .expect("submit seq 1");
        assert_eq!(ticket1.seq(), 1);

        let s2_done_worker = Arc::clone(&seq2_done);
        let ticket2 = pool
            .submit(
                Box::new(|res: Result<RenderedScreenshot, String>| (2_u64, res.is_ok())),
                move |cancel| {
                    (!cancel.is_aborted()).then_some(Ok(RenderedScreenshot {
                        width: 20,
                        height: 20,
                        rgba: Arc::new(vec![0; 1600]),
                        png_bytes: vec![2],
                    }))
                },
                move || {
                    let (lock, cvar) = &*s2_done_worker;
                    *lock.lock().expect("lock") = true;
                    cvar.notify_all();
                },
            )
            .expect("submit seq 2");
        assert_eq!(ticket2.seq(), 2);

        seq1_entered.wait();
        {
            let (lock, cvar) = &*seq2_done;
            let mut done = lock.lock().expect("lock");
            while !*done {
                done = cvar.wait(done).expect("wait seq 2");
            }
        }

        // Seq 2 has completed on worker 1, while seq 1 is still in-flight on worker 0:
        assert_eq!(pool.in_flight_count(), 1);
        assert_eq!(pool.pending_count(), 2);
        assert!(!pool.wait_idle(Duration::from_millis(15)));
        assert_eq!(
            pool.drain_ready::<(u64, bool)>(),
            Vec::<(u64, bool)>::new(),
            "Seq 2 must NOT drain ahead of still-in-flight seq 1"
        );

        // Release seq 1 and await async ticket wakeup: must yield `[(1, true), (2, true)]` in order!
        {
            let (lock, cvar) = &*release_seq1;
            *lock.lock().expect("lock") = true;
            cvar.notify_all();
        }
        let mut batch = ticket1.wait_ready_batch::<(u64, bool)>().await;
        batch.extend(ticket2.wait_ready_batch::<(u64, bool)>().await);
        assert_eq!(batch, vec![(1, true), (2, true)]);
        assert_eq!(pool.in_flight_count(), 0);
        assert_eq!(pool.pending_count(), 0);
        assert!(pool.wait_idle(Duration::from_secs(1)));

        // 2. `abort_and_wait` cancels in-flight/queued jobs, discards unconsumed completions,
        // unblocks async tickets cleanly, and rejects subsequent submissions synchronously.
        let abort_entered = Arc::new(Barrier::new(2));
        let ae_worker = Arc::clone(&abort_entered);
        let abort_ticket = pool
            .submit(
                Box::new(|_| 99_u64),
                move |cancel| {
                    ae_worker.wait();
                    while !cancel.is_aborted() {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    None
                },
                || {},
            )
            .expect("submit abortable job");
        abort_entered.wait();
        pool.abort_and_wait();
        assert!(pool.is_aborted());
        assert_eq!(pool.in_flight_count(), 0);
        assert_eq!(pool.pending_count(), 0);
        assert_eq!(abort_ticket.wait_ready_batch::<u64>().await, Vec::<u64>::new());

        let rejected = pool.submit(
            Box::new(|res| res.err().unwrap_or_default()),
            |_| None,
            || {},
        );
        assert!(
            matches!(rejected, Err(ref msg) if msg.contains("unavailable")),
            "Aborted pool must synchronously return Err(fallback_reply)"
        );
    }

    #[tokio::test]
    async fn test_runtime_router_plugin_core_lifecycle_tasks_intents_subscriptions_and_bundle() {
        use scry_core::{
            FeedItem, KeyModifiers, NavAction, PluginCliSubcommand, PluginKeybindSpec,
            PluginTabStore, ShellSettings, Size2D, TabBadge, TabId, TabModifyOp, WindowGeometry,
        };
        use std::sync::Arc;
        use std::time::Duration;

        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        struct AlphaRoute {
            slug: String,
        }

        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        struct AlphaSettings {
            author: String,
        }

        impl Default for AlphaSettings {
            fn default() -> Self {
                Self {
                    author: "DefaultAuthor".to_string(),
                }
            }
        }

        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        struct AlphaTabState {
            draft: String,
        }

        #[derive(Debug, Clone)]
        enum AlphaMsg {
            AsyncLoaded(TabId, String),
            JumpTop(TabId),
            AlignPost(TabId, u64),
            CycleFocus { reverse: bool },
            FocusFilter(TabId),
            CopyText(String),
            ReadClip,
            ClipRead(Option<String>),
            BrowseDir,
            DirPicked(Option<std::path::PathBuf>),
            CaptureShot(TabId),
            ShotDone(Result<(u32, u32), String>),
            TimerTick,
            WakeTick,
        }

        struct AlphaCore {
            settings: AlphaSettings,
            notify: Arc<tokio::sync::Notify>,
            loaded_payloads: std::collections::HashMap<TabId, String>,
            last_clip_read: Option<String>,
            picked_dirs: Vec<Option<std::path::PathBuf>>,
            last_shot_result: Option<Result<(u32, u32), String>>,
            private_purged: usize,
            ticks: usize,
            wakes: usize,
        }

        impl Default for AlphaCore {
            fn default() -> Self {
                Self {
                    settings: AlphaSettings {
                        author: "DefaultAuthor".to_string(),
                    },
                    notify: Arc::new(tokio::sync::Notify::new()),
                    loaded_payloads: std::collections::HashMap::new(),
                    last_clip_read: None,
                    picked_dirs: Vec::new(),
                    last_shot_result: None,
                    private_purged: 0,
                    ticks: 0,
                    wakes: 0,
                }
            }
        }

        static ALPHA_CLI: &[PluginCliSubcommand] = &[PluginCliSubcommand {
            name: "ping",
            args_synopsis: "[msg]",
            summary: "Ping alpha plugin",
        }];

        impl PluginCore for AlphaCore {
            type Route = AlphaRoute;
            type Settings = AlphaSettings;
            type Message = AlphaMsg;
            type TabState = AlphaTabState;

            fn id(&self) -> &'static str {
                "alpha"
            }

            fn name(&self) -> &'static str {
                "Alpha Core"
            }

            fn settings(&self) -> Self::Settings {
                self.settings.clone()
            }

            fn apply_settings(
                &mut self,
                settings: Self::Settings,
                _tabs: &mut PluginTabStore<Self::TabState>,
            ) {
                self.settings = settings;
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("alpha://{}", route.slug)),
                    default_title: format!("Alpha: {}", route.slug),
                    icon: "🅰".to_string(),
                    display_type: "Alpha".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let slug = input
                    .strip_prefix("alpha://")
                    .or_else(|| input.strip_prefix("shared://"))?;
                let s = slug.to_string();
                let task = PluginTask::perform(
                    async move { format!("fetched:{s}") },
                    |payload| AlphaMsg::AsyncLoaded(1, payload),
                );
                Some((
                    NavAction::FocusOrOpen {
                        route: AlphaRoute {
                            slug: slug.to_string(),
                        },
                        title: format!("Alpha: {slug}"),
                        focus: true,
                    },
                    task,
                ))
            }

            fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
                vec![PluginKeybindSpec {
                    action_id: "top".to_string(),
                    label: "Top".to_string(),
                    default_sequences: vec!["g g".to_string()],
                    allow_while_input_focused: false,
                    category: None,
                    scope: scry_core::KeybindScope::Tab,
                }]
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match msg {
                    AlphaMsg::AsyncLoaded(tid, body) => {
                        self.loaded_payloads.insert(tid, body);
                        PluginOutcome::none().with_badge(
                            tid,
                            TabBadge {
                                primary_count: 2,
                                highlight_count: 1,
                                highlight_label: Some("(You)".to_string()),
                                alert_label: None,
                            },
                        )
                    }
                    AlphaMsg::JumpTop(tid) => PluginOutcome::none().with_scroll_intent(ScrollIntent {
                        tab_id: tid,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::SnapTop,
                    }),
                    AlphaMsg::AlignPost(tid, key) => {
                        PluginOutcome::none().with_scroll_intent(ScrollIntent {
                            tab_id: tid,
                            scroller: StreamScrollerKind::Thread,
                            op: ScrollOp::AlignItem {
                                item_key: key,
                                sub_path: Some(vec![key, 99]),
                                slot: ScrollSlot::Body,
                                mode: ScrollAlignMode::FocusStep { is_down: true },
                            },
                        })
                    }
                    AlphaMsg::CycleFocus { reverse } => {
                        PluginOutcome::none().with_focus_cycle(FocusCycleIntent { reverse })
                    }
                    AlphaMsg::FocusFilter(tid) => {
                        PluginOutcome::none().with_focus_target(FocusTarget::FilterPostsInput(tid))
                    }
                    AlphaMsg::CopyText(txt) => {
                        PluginOutcome::none().with_clipboard(ClipboardPayload::Text(txt))
                    }
                    AlphaMsg::ReadClip => PluginOutcome::none().with_clipboard_read(
                        ClipboardReadRequest::new(ClipboardReadKind::Text, |data| {
                            AlphaMsg::ClipRead(data.text)
                        }),
                    ),
                    AlphaMsg::ClipRead(txt) => {
                        self.last_clip_read = txt;
                        PluginOutcome::none()
                    }
                    AlphaMsg::BrowseDir => PluginOutcome::none().with_file_dialog(
                        FileDialogRequest::pick_directory("Select Dir", None, AlphaMsg::DirPicked),
                    ),
                    AlphaMsg::DirPicked(p) => {
                        self.picked_dirs.push(p);
                        PluginOutcome::none()
                    }
                    AlphaMsg::CaptureShot(tid) => PluginOutcome::none().with_screenshot_request(
                        PluginScreenshotRequest::new(Some(tid), "plan_payload".to_string(), |res| {
                            AlphaMsg::ShotDone(res.map(|s| (s.width, s.height)))
                        }),
                    ),
                    AlphaMsg::ShotDone(res) => {
                        self.last_shot_result = Some(res);
                        PluginOutcome::none()
                    }
                    AlphaMsg::TimerTick => {
                        self.ticks += 1;
                        PluginOutcome::none()
                    }
                    AlphaMsg::WakeTick => {
                        self.wakes += 1;
                        PluginOutcome::none()
                    }
                }
            }

            fn on_event(
                &mut self,
                _ctx: PluginUpdateContext,
                mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match event {
                    PluginEvent::TabActivated {
                        tab_id, is_private, ..
                    } => {
                        let _ = state.tab_or_default(tab_id, is_private);
                    }
                    PluginEvent::AllPrivateClosed => {
                        self.private_purged += 1;
                    }
                    _ => {}
                }
                PluginOutcome::none()
            }

            fn feed_items(
                &self,
                tab_id: TabId,
                route: &Self::Route,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                vec![FeedItem {
                    id: format!("alpha:{}", route.slug),
                    plugin_id: "alpha".to_string(),
                    plugin_badge: "🅰".to_string(),
                    source_tab_id: tab_id,
                    source_label: format!("alpha://{}", route.slug),
                    author: Some(self.settings.author.clone()),
                    title: Some(route.slug.clone()),
                    body_summary: "Alpha summary".to_string(),
                    timestamp_unix: 1000,
                    timestamp_display: "1000".to_string(),
                    thumbnail_path: None,
                    is_unread: true,
                    is_highlighted: false,
                    target_url: format!("alpha://{}", route.slug),
                    ..Default::default()
                }]
            }

            fn subscriptions(
                &self,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> PluginSubscriptions<Self::Message> {
                PluginSubscriptions::new()
                    .with_timer(PluginTimerSpec::new(
                        "auto_refresh",
                        Duration::from_secs(5),
                        || AlphaMsg::TimerTick,
                    ))
                    .with_wakeup(PluginWakeupSpec::new(
                        "worker_done",
                        Arc::clone(&self.notify),
                        || AlphaMsg::WakeTick,
                    ))
            }

            fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
                ALPHA_CLI
            }

            fn execute_cli(
                &self,
                _ctx: &PluginContext,
                subcommand: &str,
                args: &[String],
            ) -> Result<(), i32> {
                if subcommand == "ping" && args.first().map(String::as_str) == Some("ok") {
                    Ok(())
                } else {
                    Err(2)
                }
            }
        }

        #[derive(Default)]
        struct BetaCore;
        impl PluginCore for BetaCore {
            type Route = String;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                "beta"
            }
            fn name(&self) -> &'static str {
                "Beta Core"
            }
            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("beta://{route}")),
                    default_title: format!("Beta: {route}"),
                    icon: "🅱".to_string(),
                    display_type: "Beta".to_string(),
                }
            }
            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let s = input
                    .strip_prefix("beta://")
                    .or_else(|| input.strip_prefix("shared://"))?;
                Some((
                    NavAction::FocusOrOpen {
                        route: s.to_string(),
                        title: format!("Beta: {s}"),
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
        }

        let sandbox = TestSandbox::new("runtime_router_core_slice");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let mut router = RuntimeRouter::new()
            .with_plugin(AlphaCore::default())
            .with_plugin(BetaCore);
        let init_tasks = router.init_all(ctrl.profile(), ctrl.shell_settings());
        assert!(init_tasks.collect_all().await.is_empty());

        // 1. Priority & enable/disable URL claiming (`shared://hello`)
        let (nav_a, task_a) = router
            .parse_url("shared://hello", None, false, ctrl.shell_settings(), false)
            .expect("alpha claims shared:// first");
        assert_eq!(nav_a.route().plugin_id, "alpha");
        let async_msgs = task_a.collect_all().await;
        assert_eq!(async_msgs.len(), 1);

        let reordered_settings = ShellSettings {
            plugin_order: vec!["beta".to_string(), "alpha".to_string()],
            ..ShellSettings::default()
        };
        let (nav_b, _) = router
            .parse_url("shared://hello", None, false, &reordered_settings, false)
            .expect("beta claims shared:// when ordered first");
        assert_eq!(nav_b.route().plugin_id, "beta");

        let _ = ctrl.set_plugin_enabled("alpha", false);
        let (nav_disabled, _) = router
            .parse_url("shared://hello", None, false, ctrl.shell_settings(), false)
            .expect("beta claims when alpha disabled");
        assert_eq!(nav_disabled.route().plugin_id, "beta");
        let _ = ctrl.set_plugin_enabled("alpha", true);

        // 2. Workspace reconcile: open tab, write draft, route-mismatch reset, close/stash, restore, private purge
        let wid = RuntimeWindowId::unique();
        let tree = router.default_tree(false);
        let (mut ws, startup_fx) =
            ShellWorkspace::from_single_tree(wid, tree, WindowGeometry::default());
        let mut media = MediaStore::new();
        let _ = router.reconcile(
            &ws,
            &startup_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );

        let nav_fx = ws.navigate_in_window(
            wid,
            ws.window(wid).and_then(|w| w.active_tab_id()),
            nav_a,
            |a, b| router.routes_match(a, b),
            false,
        );
        let _ = router.reconcile(
            &ws,
            &nav_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );
        let tab_id = ws
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("active alpha tab");

        // Dispatch async task completion & verify badge update intent
        let ctx = PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private: false,
            current_window: Some(wid),
            window_size: Size2D::new(1280.0, 800.0),
            modifiers: KeyModifiers::EMPTY,
        };
        let async_out = router.update_plugin(
            &ws,
            ctx,
            &mut media,
            async_msgs.into_iter().next().expect("msg"),
        );
        assert_eq!(async_out.badge_updates.len(), 1);
        assert_eq!(async_out.badge_updates[0].1.primary_count, 2);

        // Mutate TabState, close tab (stash), reopen tab (restore), then replace with non-matching route (reset)
        router
            .plugin_tabs_mut::<AlphaCore>("alpha")
            .expect("alpha tabs")
            .entry_or_default(tab_id, false)
            .draft = "unsaved note".to_string();

        // Add second tab so closing tab_id doesn't leave window empty
        let beta_route = router
            .encode_route::<BetaCore>("beta", &"second".to_string())
            .expect("encode beta");
        let _ = ws.modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: None,
                title: "Beta".to_string(),
                kind: ShellTabKind::View(beta_route),
                force_private: false,
                select: false,
            },
        );
        let close_fx = ws.close_tab(tab_id);
        let _ = router.reconcile(
            &ws,
            &close_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );
        assert!(
            router
                .plugin_tabs::<AlphaCore>("alpha")
                .expect("tabs")
                .get(tab_id)
                .is_none()
        );

        let reopen_fx = ws.reopen_closed_tab(wid, None);
        let _ = router.reconcile(
            &ws,
            &reopen_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );
        assert_eq!(
            router
                .plugin_tabs::<AlphaCore>("alpha")
                .and_then(|t| t.get(tab_id))
                .map(|s| s.draft.as_str()),
            Some("unsaved note")
        );

        // Replace route in-place with non-matching route -> resets TabState!
        let other_route = router
            .encode_route::<AlphaCore>(
                "alpha",
                &AlphaRoute {
                    slug: "different".to_string(),
                },
            )
            .expect("encode different");
        let replace_fx = ws.modify_tab(
            wid,
            TabModifyOp::UpdateRouteInPlace {
                tab_id,
                title: Some("Different".to_string()),
                kind: ShellTabKind::View(other_route),
                record_history: true,
            },
        );
        let _ = router.reconcile(
            &ws,
            &replace_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );
        assert_eq!(
            router
                .plugin_tabs::<AlphaCore>("alpha")
                .and_then(|t| t.get(tab_id))
                .map(|s| s.draft.as_str()),
            Some("")
        );

        // Private tab + purge_all_private_state
        let priv_route = router
            .encode_route::<AlphaCore>(
                "alpha",
                &AlphaRoute {
                    slug: "secret".to_string(),
                },
            )
            .expect("encode secret");
        let priv_add_fx = ws.modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: None,
                title: "Secret".to_string(),
                kind: ShellTabKind::View(priv_route),
                force_private: true,
                select: true,
            },
        );
        let priv_tid = priv_add_fx.affected_tab.expect("priv tid");
        let _ = router.reconcile(
            &ws,
            &priv_add_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );
        router
            .plugin_tabs_mut::<AlphaCore>("alpha")
            .expect("tabs")
            .entry_or_default(priv_tid, true)
            .draft = "ephemeral secret".to_string();
        let close_priv_fx = ws.close_tab(priv_tid);
        let _ = router.reconcile(
            &ws,
            &close_priv_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );
        let purge_fx = ws.purge_all_private_state();
        let _ = router.reconcile(
            &ws,
            &purge_fx,
            KeyModifiers::EMPTY,
            &mut media,
            ctrl.shell_settings(),
            false,
        );
        assert_eq!(
            router.plugin::<AlphaCore>("alpha").expect("alpha").private_purged,
            1
        );

        // 3. Intents: ScrollIntent, FocusCycleIntent, FocusTarget, Clipboard write/read, sandboxed FileDialog, Screenshot fallback
        let s1 = router.send_plugin_message::<AlphaCore>(&ws, ctx, &mut media, "alpha", AlphaMsg::JumpTop(tab_id));
        assert_eq!(
            s1.scroll_intents,
            vec![ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::SnapTop,
            }]
        );
        let s2 = router.send_plugin_message::<AlphaCore>(&ws, ctx, &mut media, "alpha", AlphaMsg::AlignPost(tab_id, 42));
        assert!(matches!(
            s2.scroll_intents.as_slice(),
            [ScrollIntent {
                scroller: StreamScrollerKind::Thread,
                op: ScrollOp::AlignItem { item_key: 42, slot: ScrollSlot::Body, .. },
                ..
            }]
        ));
        let fc = router.send_plugin_message::<AlphaCore>(
            &ws,
            ctx,
            &mut media,
            "alpha",
            AlphaMsg::CycleFocus { reverse: true },
        );
        assert_eq!(fc.focus_cycle, Some(FocusCycleIntent { reverse: true }));
        let ft = router.send_plugin_message::<AlphaCore>(
            &ws,
            ctx,
            &mut media,
            "alpha",
            AlphaMsg::FocusFilter(tab_id),
        );
        assert_eq!(ft.focus_target, Some(FocusTarget::FilterPostsInput(tab_id)));

        let cw = router.send_plugin_message::<AlphaCore>(
            &ws,
            ctx,
            &mut media,
            "alpha",
            AlphaMsg::CopyText("hello clip".to_string()),
        );
        router.apply_headless_effects(&ws, ctx, &mut media, ctrl.profile(), cw);
        assert_eq!(
            router.last_clipboard_payload(),
            Some(&ClipboardPayload::Text("hello clip".to_string()))
        );
        let cr = router.send_plugin_message::<AlphaCore>(&ws, ctx, &mut media, "alpha", AlphaMsg::ReadClip);
        router.apply_headless_effects(&ws, ctx, &mut media, ctrl.profile(), cr);
        assert_eq!(
            router
                .plugin::<AlphaCore>("alpha")
                .and_then(|a| a.last_clip_read.as_deref()),
            Some("hello clip")
        );

        // Sandboxed FileDialog resolves immediately to None without opening OS window
        let fd = router.send_plugin_message::<AlphaCore>(&ws, ctx, &mut media, "alpha", AlphaMsg::BrowseDir);
        router.apply_headless_effects(&ws, ctx, &mut media, ctrl.profile(), fd);
        assert_eq!(
            router.plugin::<AlphaCore>("alpha").expect("alpha").picked_dirs,
            vec![None]
        );

        // Headless Screenshot request resolves to clean capability error when no view renderer is attached
        let sr = router.send_plugin_message::<AlphaCore>(
            &ws,
            ctx,
            &mut media,
            "alpha",
            AlphaMsg::CaptureShot(tab_id),
        );
        router.apply_headless_effects(&ws, ctx, &mut media, ctrl.profile(), sr);
        assert!(
            router
                .plugin::<AlphaCore>("alpha")
                .and_then(|a| a.last_shot_result.as_ref())
                .is_some_and(|r| r.is_err())
        );

        // 4. Subscriptions (Timer + Notify wakeup specs)
        let subs = router.plugin_subscriptions(&ws, Some(tab_id), &media, ctrl.shell_settings(), false);
        assert_eq!(subs.timers.len(), 1);
        assert_eq!(subs.timers[0].id, "auto_refresh");
        assert_eq!(subs.wakeups.len(), 1);
        let tick_msg = (subs.timers[0].on_tick)();
        let _ = router.update_plugin(&ws, ctx, &mut media, tick_msg);
        let wake_msg = (subs.wakeups[0].on_wake)();
        let _ = router.update_plugin(&ws, ctx, &mut media, wake_msg);
        assert_eq!(router.plugin::<AlphaCore>("alpha").expect("alpha").ticks, 1);
        assert_eq!(router.plugin::<AlphaCore>("alpha").expect("alpha").wakes, 1);

        // 5. FeedItem aggregation & SettingsBundle roundtrip via SettingsPluginHost + CLI
        let container_fx = ws.modify_tab(
            wid,
            TabModifyOp::AddContainer {
                parent_id: None,
                title: "Folder".to_string(),
                select: false,
            },
        );
        let cid = container_fx.affected_tab.expect("cid");
        let _ = ws.modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: Some(cid),
                title: "Feed Child".to_string(),
                kind: ShellTabKind::View(
                    router
                        .encode_route::<AlphaCore>(
                            "alpha",
                            &AlphaRoute {
                                slug: "feed-note".to_string(),
                            },
                        )
                        .expect("route"),
                ),
                force_private: false,
                select: false,
            },
        );
        let (feed, unproj) = router.collect_feed_items(
            &ws,
            ws.window(wid).expect("win").tab_tree(),
            cid,
            &media,
            ctrl.shell_settings(),
            false,
        );
        assert_eq!(feed.len(), 1);
        assert_eq!(unproj, 0);
        assert_eq!(feed[0].id, "alpha:feed-note");

        router.plugin_mut::<AlphaCore>("alpha").expect("alpha").settings.author =
            "CustomAuthor".to_string();
        let bundle_path = sandbox.join("runtime_bundle.json");
        let _ = ctrl.export_to_path(&bundle_path, &router);
        ctrl.request_reset(PendingSettingsReset::AllSettings);
        let _ = ctrl.confirm_pending_reset(&mut router);
        assert_eq!(
            router.plugin::<AlphaCore>("alpha").expect("alpha").settings.author,
            "DefaultAuthor"
        );
        let _ = ctrl.import_from_path(&bundle_path, &mut router);
        assert_eq!(
            router.plugin::<AlphaCore>("alpha").expect("alpha").settings.author,
            "CustomAuthor"
        );

        assert_eq!(
            router.execute_plugin_cli(
                ctrl.profile(),
                ctrl.shell_settings(),
                "alpha",
                "ping",
                &["ok".to_string()]
            ),
            Ok(())
        );
        assert_eq!(
            router.execute_plugin_cli(
                ctrl.profile(),
                ctrl.shell_settings(),
                "alpha",
                "ping",
                &["bad".to_string()]
            ),
            Err(2)
        );
    }

    #[test]
    fn test_declarative_settings_section_spec_all_controls_and_router_dispatch() {
        use scry_core::{NavAction, ShellSettings, TabTree, WindowGeometry};
        use std::path::PathBuf;

        #[derive(Debug, Clone)]
        enum CfgMsg {
            SetAuto(bool),
            SetWidthText(String),
            DecWidth,
            IncWidth,
            ZeroWidth,
            ResetWidth,
            SetApiUrl(String),
            SaveEndpoints,
            SetToken(String),
            SetPin(String),
            Login,
            SelectCat(String),
            ClearCat,
            SetArchiveInput(String),
            SaveArchive,
            PickedArchive(Option<PathBuf>),
            OpenArchive,
            ResetArchive,
            EditRules(String),
            ClearCookies,
            ResetCard,
        }

        #[derive(Default)]
        struct FullCfgCore {
            auto_on: bool,
            width_px: u32,
            width_input: String,
            api_url: String,
            saved_endpoints: usize,
            token: String,
            pin: String,
            logins: usize,
            active_cat: String,
            archive_draft: String,
            archive_saved: usize,
            archive_picked: Vec<Option<PathBuf>>,
            archive_opened: usize,
            rules_text: String,
            cookies_cleared: usize,
            card_resets: usize,
        }

        impl PluginCore for FullCfgCore {
            type Route = String;
            type Settings = ();
            type Message = CfgMsg;
            type TabState = ();

            fn id(&self) -> &'static str {
                "cfg"
            }

            fn name(&self) -> &'static str {
                "Full Config Plugin"
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("cfg://{r}")),
                    default_title: r.clone(),
                    icon: "⚙".to_string(),
                    display_type: "Cfg".to_string(),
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
                    id: "all".to_string(),
                    label: "All Controls".to_string(),
                }]
            }

            fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
                if section_id != "all" {
                    return SettingsSectionSpec::empty();
                }
                let card = SettingsCardSpec::new(
                    "Comprehensive Card",
                    vec![
                        SettingsControlSpec::toggle(
                            "Auto Archive",
                            Some("Save threads".to_string()),
                            self.auto_on,
                            CfgMsg::SetAuto,
                        ),
                        SettingsControlSpec::Stepper {
                            label: "Card Width".to_string(),
                            description: Some("Max width".to_string()),
                            value_display: format!("{}px", self.width_px),
                            inline_input: Some(SettingsInlineInput::new(
                                self.width_input.clone(),
                                "760",
                                68.0,
                                CfgMsg::SetWidthText,
                            )),
                            decrement_label: "−40px".to_string(),
                            on_decrement: Some(CfgMsg::DecWidth),
                            increment_label: "+40px".to_string(),
                            on_increment: Some(CfgMsg::IncWidth),
                            extra_chips: vec![SettingsButtonSpec::chip(
                                "0 (No Cap)",
                                CfgMsg::ZeroWidth,
                            )],
                            reset: Some(SettingsButtonSpec::chip("Reset", CfgMsg::ResetWidth)),
                        },
                        SettingsControlSpec::TextInput {
                            label: "API Base".to_string(),
                            description: None,
                            value: self.api_url.clone(),
                            placeholder: "https://a.4cdn.org".to_string(),
                            is_password: false,
                            input_width: Some(260.0),
                            on_input: std::sync::Arc::new(CfgMsg::SetApiUrl),
                            on_submit: Some(CfgMsg::SaveEndpoints),
                            trailing_button: Some(SettingsButtonSpec::primary(
                                "Save",
                                CfgMsg::SaveEndpoints,
                            )),
                            reset: None,
                        },
                        SettingsControlSpec::InputRow {
                            fields: vec![
                                SettingsInputField::new(
                                    self.token.clone(),
                                    "Pass Token",
                                    CfgMsg::SetToken,
                                )
                                .with_label("Token")
                                .with_portion(2),
                                SettingsInputField::new(self.pin.clone(), "PIN", CfgMsg::SetPin)
                                    .with_label("PIN")
                                    .password(true)
                                    .with_submit(CfgMsg::Login),
                            ],
                            trailing_buttons: vec![SettingsButtonSpec::primary(
                                "Login",
                                CfgMsg::Login,
                            )],
                        },
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Filter Category".to_string()),
                            description: None,
                            options: vec![
                                SettingsChoiceOption::new(
                                    "name",
                                    "Name",
                                    self.active_cat == "name",
                                    CfgMsg::SelectCat("name".to_string()),
                                )
                                .with_badge("3"),
                                SettingsChoiceOption::new(
                                    "comment",
                                    "Comment",
                                    self.active_cat == "comment",
                                    CfgMsg::SelectCat("comment".to_string()),
                                ),
                            ],
                            trailing_badges: vec![SettingsBadgeSpec::muted("3 active")],
                            reset: Some(SettingsButtonSpec::chip("Clear", CfgMsg::ClearCat)),
                        },
                        SettingsControlSpec::PathRow(
                            SettingsPathRowData::new(
                                "Archive Dir",
                                "/path/to/archive",
                                self.archive_draft.clone(),
                                "/default/archive",
                                CfgMsg::SetArchiveInput,
                            )
                            .with_browse_dialog(FileDialogRequest::pick_directory(
                                "Pick Archive",
                                None,
                                CfgMsg::PickedArchive,
                            ))
                            .with_save(CfgMsg::SaveArchive)
                            .with_open_folder(CfgMsg::OpenArchive)
                            .with_reset(Some(CfgMsg::ResetArchive)),
                        ),
                        SettingsControlSpec::TextArea {
                            id: "filter_name".to_string(),
                            label: Some("Rules".to_string()),
                            description: Some("One regex per line".to_string()),
                            summary_badge: Some("2 rules".to_string()),
                            value: self.rules_text.clone(),
                            placeholder: "/spam/i".to_string(),
                            min_height: 200.0,
                            on_change: std::sync::Arc::new(CfgMsg::EditRules),
                            header_reset: Some(SettingsButtonSpec::chip("Clear", CfgMsg::ClearCat)),
                            footer_caption: Some("# comments allowed".to_string()),
                        },
                        SettingsControlSpec::StatusBadges {
                            badges: vec![SettingsBadgeSpec::new(
                                "Pass Active",
                                SettingsTone::Success,
                            )],
                        },
                        SettingsControlSpec::InfoCallout {
                            id: None,
                            text: "Preview: 2026-g-100.png".to_string(),
                            tone: SettingsTone::Info,
                            trailing_button: Some(SettingsButtonSpec::secondary(
                                "Save",
                                CfgMsg::SaveEndpoints,
                            )),
                        },
                        SettingsControlSpec::ButtonRow {
                            label: None,
                            description: None,
                            buttons: vec![SettingsButtonSpec::danger(
                                "Clear Cookies",
                                CfgMsg::ClearCookies,
                            )],
                        },
                    ],
                )
                .with_subtitle("Covers all declarative settings controls")
                .with_reset("Reset Card", CfgMsg::ResetCard);

                SettingsSectionSpec::new(vec![card])
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match msg {
                    CfgMsg::SetAuto(v) => self.auto_on = v,
                    CfgMsg::SetWidthText(s) => self.width_input = s,
                    CfgMsg::DecWidth => self.width_px = self.width_px.saturating_sub(40),
                    CfgMsg::IncWidth => self.width_px = self.width_px.saturating_add(40),
                    CfgMsg::ZeroWidth => self.width_px = 0,
                    CfgMsg::ResetWidth => self.width_px = 760,
                    CfgMsg::SetApiUrl(u) => self.api_url = u,
                    CfgMsg::SaveEndpoints => self.saved_endpoints += 1,
                    CfgMsg::SetToken(t) => self.token = t,
                    CfgMsg::SetPin(p) => self.pin = p,
                    CfgMsg::Login => self.logins += 1,
                    CfgMsg::SelectCat(c) => self.active_cat = c,
                    CfgMsg::ClearCat => self.rules_text.clear(),
                    CfgMsg::SetArchiveInput(v) => self.archive_draft = v,
                    CfgMsg::SaveArchive => self.archive_saved += 1,
                    CfgMsg::PickedArchive(p) => self.archive_picked.push(p),
                    CfgMsg::OpenArchive => self.archive_opened += 1,
                    CfgMsg::ResetArchive => self.archive_draft = "/default/archive".to_string(),
                    CfgMsg::EditRules(r) => self.rules_text = r,
                    CfgMsg::ClearCookies => self.cookies_cleared += 1,
                    CfgMsg::ResetCard => self.card_resets += 1,
                }
                PluginOutcome::none()
            }
        }

        let mut router = RuntimeRouter::new().with_plugin(FullCfgCore {
            width_px: 760,
            active_cat: "name".to_string(),
            ..Default::default()
        });
        let shell_settings = ShellSettings::default();
        let (ws, _) = ShellWorkspace::from_single_tree(
            RuntimeWindowId::unique(),
            TabTree::new(),
            WindowGeometry::default(),
        );
        let mut media = MediaStore::new();
        let ctx = PluginUpdateContext::default();

        // Both "cfg" (first section) and "cfg:all" resolve the declarative SettingsSectionSpec
        let spec = router
            .plugin_settings_section_spec("cfg", &shell_settings, false)
            .expect("resolve first section spec");
        assert_eq!(spec.cards.len(), 1);
        let card = spec.card(0).expect("card 0");
        assert_eq!(card.controls.len(), 10);

        // Dispatch Toggle, Stepper, InputRow, SegmentedChoices (with badge), PathRow (with FileDialog), TextArea, Danger Button, and Card Reset
        if let SettingsControlSpec::Toggle { on_toggle, .. } = &card.controls[0] {
            let _ = router.update_plugin(&ws, ctx, &mut media, on_toggle(true));
        }
        if let SettingsControlSpec::Stepper {
            inline_input,
            on_increment,
            extra_chips,
            reset,
            ..
        } = &card.controls[1]
        {
            let _ = router.update_plugin(
                &ws,
                ctx,
                &mut media,
                (inline_input.as_ref().expect("inline").on_input)("840".to_string()),
            );
            let _ = router.update_plugin(&ws, ctx, &mut media, on_increment.clone().expect("inc"));
            let _ = router.update_plugin(
                &ws,
                ctx,
                &mut media,
                extra_chips[0].on_press.clone().expect("zero"),
            );
            let _ = router.update_plugin(
                &ws,
                ctx,
                &mut media,
                reset.as_ref().expect("rst").on_press.clone().expect("rst msg"),
            );
        }
        if let SettingsControlSpec::InputRow {
            fields,
            trailing_buttons,
        } = &card.controls[3]
        {
            assert!(fields[1].is_password);
            let _ = router.update_plugin(&ws, ctx, &mut media, (fields[0].on_input)("TOK123".to_string()));
            let _ = router.update_plugin(&ws, ctx, &mut media, (fields[1].on_input)("9999".to_string()));
            let _ = router.update_plugin(
                &ws,
                ctx,
                &mut media,
                trailing_buttons[0].on_press.clone().expect("login"),
            );
        }
        if let SettingsControlSpec::SegmentedChoices { options, .. } = &card.controls[4] {
            assert_eq!(options[0].display_label(), "Name (3)");
            let _ = router.update_plugin(&ws, ctx, &mut media, options[1].on_select.clone());
        }
        if let SettingsControlSpec::PathRow(path_data) = &card.controls[5] {
            let _ = router.update_plugin(
                &ws,
                ctx,
                &mut media,
                (path_data.on_input)("/custom/archive".to_string()),
            );
            let picked_msg = (path_data
                .browse_dialog
                .as_ref()
                .expect("browse dialog")
                .on_picked)(Some(PathBuf::from("/picked/dir")));
            let _ = router.update_plugin(&ws, ctx, &mut media, picked_msg);
        }
        let area_change = spec
            .find_text_area("filter_name")
            .and_then(|c| match c {
                SettingsControlSpec::TextArea { on_change, .. } => Some(std::sync::Arc::clone(on_change)),
                _ => None,
            })
            .expect("find filter_name TextArea");
        let _ = router.update_plugin(&ws, ctx, &mut media, area_change("/spam/i\n/ads/i".to_string()));

        if let SettingsControlSpec::ButtonRow { buttons, .. } = &card.controls[9] {
            let _ = router.update_plugin(
                &ws,
                ctx,
                &mut media,
                buttons[0].on_press.clone().expect("danger"),
            );
        }
        let (_, card_rst_msg) = card.reset_action.clone().expect("card reset");
        let _ = router.update_plugin(&ws, ctx, &mut media, card_rst_msg);

        let plug = router.plugin::<FullCfgCore>("cfg").expect("cfg");
        assert!(plug.auto_on);
        assert_eq!(plug.width_input, "840");
        assert_eq!(plug.width_px, 760);
        assert_eq!(plug.token, "TOK123");
        assert_eq!(plug.pin, "9999");
        assert_eq!(plug.logins, 1);
        assert_eq!(plug.active_cat, "comment");
        assert_eq!(plug.archive_draft, "/custom/archive");
        assert_eq!(plug.archive_picked, vec![Some(PathBuf::from("/picked/dir"))]);
        assert_eq!(plug.rules_text, "/spam/i\n/ads/i");
        assert_eq!(plug.cookies_cleared, 1);
        assert_eq!(plug.card_resets, 1);
    }

    #[test]
    fn test_runtime_router_headless_cli_dispatch_help_subcommands_and_no_ui_frontend_diagnostic() {
        use scry_core::{NavAction, PluginCliSubcommand};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static PING_SUBS: &[PluginCliSubcommand] = &[PluginCliSubcommand {
            name: "ping",
            args_synopsis: "[target]",
            summary: "Run headless ping subcommand",
        }];

        struct CliCore {
            runs: Arc<AtomicUsize>,
        }

        impl PluginCore for CliCore {
            type Route = String;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                "cli_plug"
            }

            fn name(&self) -> &'static str {
                "CLI Plugin"
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("cli://{r}")),
                    default_title: r.clone(),
                    icon: "🔧".to_string(),
                    display_type: "CLI".to_string(),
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

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                PluginOutcome::none()
            }

            fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
                PING_SUBS
            }

            fn execute_cli(
                &self,
                _ctx: &PluginContext,
                subcommand: &str,
                args: &[String],
            ) -> Result<(), i32> {
                if subcommand == "ping" && args == ["ok"] {
                    self.runs.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                } else {
                    Err(2)
                }
            }
        }

        let sandbox = TestSandbox::new("headless_cli_dispatch");
        let runs = Arc::new(AtomicUsize::new(0));
        let router = RuntimeRouter::new().with_plugin(CliCore {
            runs: Arc::clone(&runs),
        });
        let standalone_profile =
            ShellProfile::sandboxed("scry-chan-headless", "scry-chan", true, sandbox.path());

        let help = router
            .dispatch_headless_cli_args(standalone_profile.clone(), &["--help".to_string()])
            .expect("help succeeds")
            .expect("help text");
        assert!(help.contains("--no-ipc"));
        assert!(help.contains("scry-chan-headless ping [target]"));

        let sub_ok = router.dispatch_headless_cli_args(
            standalone_profile.clone(),
            &["ping".to_string(), "ok".to_string()],
        );
        assert_eq!(sub_ok, Ok(None));
        assert_eq!(runs.load(Ordering::SeqCst), 1);

        let gui_err = router
            .dispatch_headless_cli_args(standalone_profile, &["--no-ipc".to_string()])
            .expect_err("GUI launch without frontend feature must error cleanly");
        assert_eq!(gui_err.0, 1);
        assert!(gui_err.1.contains(NO_UI_FRONTEND_ERROR));
    }

    #[test]
    fn test_cli_toolkit_flag_stripping_launch_resolution_socket_scoping_and_plugin_context() {
        let sandbox = TestSandbox::new("cli_toolkit_resolution");
        let base_prof = ShellProfile::multi_plugin("scry", "scry").with_profile_dir(sandbox.path());
        let empty_router = RuntimeRouter::new();

        // 1. peek_cli_toolkit is strictly CLI-flag driven (no SCRY_TOOLKIT env var)
        assert_eq!(
            peek_cli_toolkit(&["note:welcome".to_string()]).expect("no flag"),
            None
        );
        assert_eq!(
            peek_cli_toolkit(&[
                "--toolkit".to_string(),
                "iced".to_string(),
                "note:welcome".to_string()
            ])
            .expect("cli flag"),
            Some("iced".to_string())
        );
        assert_eq!(
            peek_cli_toolkit(&["--toolkit=Egui".to_string()]).expect("equals syntax"),
            Some("egui".to_string())
        );
        assert!(
            peek_cli_toolkit(&["--toolkit".to_string(), "gtk".to_string()]).is_err(),
            "unknown toolkit must return Err"
        );
        assert!(
            peek_cli_toolkit(&["--toolkit".to_string()]).is_err(),
            "missing value for --toolkit must return Err"
        );
        // `--` stops option stripping
        assert_eq!(
            strip_toolkit_args(["--", "--toolkit", "egui"]).expect("after --"),
            (None, vec!["--".to_string(), "--toolkit".to_string(), "egui".to_string()])
        );

        // Shared launcher helper `resolve_launch_toolkit`
        assert_eq!(
            resolve_launch_toolkit(&[], true, true).expect("dual default"),
            Some("iced")
        );
        assert_eq!(
            resolve_launch_toolkit(&[], false, true).expect("egui-only default"),
            Some("egui")
        );
        assert_eq!(
            resolve_launch_toolkit(&[], false, false).expect("headless default"),
            None
        );
        assert_eq!(
            resolve_launch_toolkit(&["--toolkit=egui".to_string()], true, true)
                .expect("explicit egui"),
            Some("egui")
        );
        assert!(
            resolve_launch_toolkit(&["--toolkit=egui".to_string()], true, false).is_err(),
            "uncompiled egui feature must return clear error"
        );
        assert!(
            resolve_launch_toolkit(&["--toolkit=iced".to_string()], false, true).is_err(),
            "uncompiled iced feature must return clear error"
        );

        // Guard: zero `SCRY_TOOLKIT` env var reads in runtime or launcher crates
        let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("ws root");
        for rel in [
            "src/main.rs",
            "crates/scry-runtime/src/ipc.rs",
        ] {
            let src = std::fs::read_to_string(ws_root.join(rel)).expect("read file");
            assert!(
                !src.contains("SCRY_TOOLKIT"),
                "{rel} must not read unrequested SCRY_TOOLKIT env var"
            );
        }
        for opt_rel in [
            "crates/scry-chan/src/main.rs",
            "crates/scry-x/src/main.rs",
        ] {
            let opt_path = ws_root.join(opt_rel);
            if opt_path.exists() {
                let src = std::fs::read_to_string(opt_path).expect("read standalone launcher");
                assert!(
                    !src.contains("SCRY_TOOLKIT"),
                    "{opt_rel} must not read unrequested SCRY_TOOLKIT env var"
                );
            }
        }

        // 2. resolve_and_dispatch_cli scopes socket to <app>-egui.sock & propagates toolkit_id to PluginContext
        let RuntimeCliOutcome::GuiLaunch { profile, request } = resolve_and_dispatch_cli(
            &empty_router,
            base_prof.clone(),
            &["--toolkit".to_string(), "egui".to_string(), "note:welcome".to_string()],
        )
        .expect("resolve --toolkit egui") else {
            panic!("expected GuiLaunch");
        };
        assert_eq!(profile.toolkit_id, "egui");
        assert_eq!(
            profile.runtime_socket_path,
            sandbox.path().join("run").join("scry").join("scry-egui.sock")
        );
        assert_eq!(request.urls, vec!["note:welcome".to_string()]);
        let pctx = profile.plugin_context("chan");
        assert_eq!(pctx.toolkit_id, "egui");

        // Help output documents `--toolkit <iced|egui>`
        let RuntimeCliOutcome::Help(help) = resolve_and_dispatch_cli(
            &empty_router,
            base_prof,
            &["--help".to_string()],
        )
        .expect("help") else {
            panic!("expected Help");
        };
        assert!(help.contains("--toolkit <iced|egui>"));
    }

    #[tokio::test]
    async fn test_shell_core_seam_boot_frame_settle_unified_outcomes_and_window_scoped_commands() {
        use scry_core::{
            ContainerViewMode, ExternalOpenRequest, FeedItem, KeyPressInput, NavAction,
            PluginKeybindSpec, PluginTabStore, ShellCommand, TabId,
        };

        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        struct SeamNoteRoute {
            slug: String,
        }

        #[derive(Debug, Clone)]
        enum SeamNoteMsg {
            AsyncHydrated(TabId, String),
            EmitSettingsBanner(String),
            OpenComposePanel(TabId),
        }

        #[derive(Default)]
        struct SeamNotePlugin {
            hydrated: std::collections::HashMap<TabId, String>,
        }

        impl PluginCore for SeamNotePlugin {
            type Route = SeamNoteRoute;
            type Settings = ();
            type Message = SeamNoteMsg;
            type TabState = String;

            fn id(&self) -> &'static str {
                "notes"
            }

            fn name(&self) -> &'static str {
                "Seam Notes"
            }

            fn settings(&self) -> Self::Settings {}

            fn apply_settings(
                &mut self,
                _settings: Self::Settings,
                _tabs: &mut PluginTabStore<Self::TabState>,
            ) {
            }

            fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
                vec![PluginKeybindSpec {
                    action_id: "compose".to_string(),
                    label: "Compose".to_string(),
                    category: None,
                    default_sequences: vec!["q".to_string()],
                    allow_while_input_focused: false,
                    scope: scry_core::KeybindScope::Tab,
                }]
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("note:{}", route.slug)),
                    default_title: format!("Note {}", route.slug),
                    icon: "📝".to_string(),
                    display_type: "Note".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let slug = input.strip_prefix("note:")?.trim().to_string();
                if slug.is_empty() {
                    return None;
                }
                Some((
                    NavAction::FocusOrOpen {
                        route: SeamNoteRoute { slug: slug.clone() },
                        title: format!("Note {slug}"),
                        focus: true,
                    },
                    PluginTask::none(),
                ))
            }

            fn on_event(
                &mut self,
                ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                event: PluginEvent<Self::Route>,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match event {
                    PluginEvent::TabActivated { tab_id, route, .. }
                    | PluginEvent::TabOpenedBackground { tab_id, route, .. } => {
                        let slug = route.slug;
                        PluginOutcome::from_task(PluginTask::future(async move {
                            tokio::task::yield_now().await;
                            SeamNoteMsg::AsyncHydrated(tab_id, format!("Async body for {slug}"))
                        }))
                    }
                    PluginEvent::KeybindAction(act) if act == "compose" => {
                        if let Some(tid) = ctx.active_tab {
                            PluginOutcome::from_task(PluginTask::done(
                                SeamNoteMsg::OpenComposePanel(tid),
                            ))
                        } else {
                            PluginOutcome::none()
                        }
                    }
                    _ => PluginOutcome::none(),
                }
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match msg {
                    SeamNoteMsg::AsyncHydrated(tid, text) => {
                        self.hydrated.insert(tid, text.clone());
                        *state.tabs.entry_or_default(tid, false) = text;
                        PluginOutcome::none()
                    }
                    SeamNoteMsg::EmitSettingsBanner(text) => {
                        PluginOutcome::none().with_settings_status(SettingsStatus::Success(text))
                    }
                    SeamNoteMsg::OpenComposePanel(tid) => PluginOutcome::none().with_panel_action(
                        PluginPanelAction::OpenForTab {
                            panel_key: "compose".to_string(),
                            tab_id: tid,
                        },
                    ),
                }
            }

            fn is_panel_active(
                &self,
                panel_key: &str,
                _target_tab: Option<TabId>,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> bool {
                panel_key == "compose"
            }

            fn feed_items(
                &self,
                tab_id: TabId,
                route: &Self::Route,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                let body = self
                    .hydrated
                    .get(&tab_id)
                    .cloned()
                    .unwrap_or_else(|| route.slug.clone());
                vec![FeedItem {
                    id: route.slug.clone(),
                    plugin_id: "notes".to_string(),
                    plugin_badge: "notes".to_string(),
                    source_tab_id: tab_id,
                    source_label: format!("Note {}", route.slug),
                    author: None,
                    title: Some(format!("Note {}", route.slug)),
                    body_summary: body,
                    timestamp_unix: 1_700_000_000,
                    timestamp_display: "now".to_string(),
                    thumbnail_path: None,
                    is_unread: false,
                    is_highlighted: false,
                    target_url: format!("note:{}", route.slug),
                    ..Default::default()
                }]
            }
        }

        let router = RuntimeRouter::new().with_plugin(SeamNotePlugin::default());
        let (_sandbox, mut core) = ShellCore::sandboxed("shell_core_seam_desktop", router);
        let _ = core.settle().await;

        // Initial frame projects primary window with Blank surface
        let primary_wid = {
            let f = core.frame();
            assert_eq!(f.windows.len(), 1);
            assert!(matches!(f.windows[0].active_surface, ActiveSurface::Blank));
            assert!(f.settings_window.is_none());
            f.windows[0].id
        };

        // Submit URL -> activates PluginTab -> settle() drains async PluginTask future!
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(primary_wid),
            url: Some("note:alpha".to_string()),
        });
        let _ = core.settle().await;

        let alpha_tab = {
            let f = core.frame();
            let ActiveSurface::PluginTab { tab_id, route, .. } = f.windows[0].active_surface
            else {
                panic!("expected PluginTab surface");
            };
            assert_eq!(route.uri, "note:alpha");
            tab_id
        };
        assert_eq!(
            core.router()
                .plugin_tabs::<SeamNotePlugin>("notes")
                .and_then(|t| t.get(alpha_tab))
                .map(String::as_str),
            Some("Async body for alpha")
        );

        // Unified behavior #1: `PluginOutcome::settings_status` updates `SettingsController::status()`
        let _ = core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "notes",
            SeamNoteMsg::EmitSettingsBanner("Saved from plugin!".to_string()),
        )));
        assert_eq!(
            core.settings().status().map(SettingsStatus::message),
            Some("Saved from plugin!")
        );

        // Unified behavior #2: `SettingsTab` section switches guard `route.is_settings()`,
        // sync `sidebar_url_input`, and record `RouteHistory` (`record_history: true`) for Back/Forward!
        // First: while active tab is `note:alpha` (NOT a settings tab), `SelectSection(from_window=false)`
        // MUST NOT clobber `note:alpha` into a settings route!
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("privacy".to_string()),
            false,
        )));
        assert_eq!(
            core.frame().windows[0].chrome.sidebar_url_input,
            "note:alpha"
        );

        // Open inline `scry://settings` tab (`appearance` default) -> switch to `privacy` -> `keybindings`
        let _ = core.dispatch(ShellAction::OpenSettingsTab {
            window_id: Some(primary_wid),
            section: Some("appearance".to_string()),
        });
        assert_eq!(
            core.frame().windows[0].chrome.sidebar_url_input,
            "scry://settings/appearance"
        );
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("privacy".to_string()),
            false,
        )));
        assert_eq!(
            core.frame().windows[0].chrome.sidebar_url_input,
            "scry://settings/privacy"
        );
        let _ = core.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SelectSection("keybindings".to_string()),
            false,
        )));
        assert_eq!(
            core.frame().windows[0].chrome.sidebar_url_input,
            "scry://settings/keybindings"
        );
        assert!(matches!(
            core.frame().windows[0].active_surface,
            ActiveSurface::SettingsTab {
                section: "keybindings",
                ..
            }
        ));

        // NavigateBack (`Alt+[`) x2 -> `privacy` -> `appearance`, then NavigateForward (`Alt+]`) -> `privacy`!
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(primary_wid),
            command: ShellCommand::NavigateBack,
        });
        assert_eq!(
            core.frame().windows[0].chrome.sidebar_url_input,
            "scry://settings/privacy"
        );
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(primary_wid),
            command: ShellCommand::NavigateBack,
        });
        assert_eq!(
            core.frame().windows[0].chrome.sidebar_url_input,
            "scry://settings/appearance"
        );
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(primary_wid),
            command: ShellCommand::NavigateForward,
        });
        assert_eq!(
            core.frame().windows[0].chrome.sidebar_url_input,
            "scry://settings/privacy"
        );

        // Unified behavior #3: Window-scoped `ShellCommand`s target `current_window` even when
        // another window is currently focused in `ShellWorkspace`!
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(primary_wid),
            command: ShellCommand::NewWindow,
        });
        let secondary_wid = core
            .workspace()
            .window_ids()
            .iter()
            .copied()
            .find(|&w| w != primary_wid)
            .expect("secondary window opened");
        // Focus primary_wid, then issue window-scoped commands targeting secondary_wid!
        let _ = core.dispatch(ShellAction::FocusWindow(primary_wid));
        assert_eq!(core.workspace().focused_id(), Some(primary_wid));

        let sec_tabs_before = core
            .workspace()
            .window(secondary_wid)
            .expect("sec win")
            .tab_tree()
            .nodes
            .len();
        let pri_tabs_before = core
            .workspace()
            .window(primary_wid)
            .expect("pri win")
            .tab_tree()
            .nodes
            .len();

        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(secondary_wid),
            command: ShellCommand::NewPrivateTab,
        });
        assert_eq!(
            core.workspace()
                .window(primary_wid)
                .expect("pri win")
                .tab_tree()
                .nodes
                .len(),
            pri_tabs_before,
            "primary window tabs must not be mutated when targeting secondary_wid"
        );
        assert_eq!(
            core.workspace()
                .window(secondary_wid)
                .expect("sec win")
                .tab_tree()
                .nodes
                .len(),
            sec_tabs_before + 1
        );

        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(secondary_wid),
            command: ShellCommand::ToggleSidebar,
        });
        assert!(
            !core
                .workspace()
                .window(secondary_wid)
                .expect("sec win")
                .geometry
                .sidebar_visible
        );
        assert!(
            core.workspace()
                .window(primary_wid)
                .expect("pri win")
                .geometry
                .sidebar_visible
        );

        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(secondary_wid),
            command: ShellCommand::OpenSearch,
        });
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(secondary_wid),
            command: ShellCommand::RenameActiveTab,
        });
        {
            let f = core.frame();
            let pri_win = f.windows.iter().find(|w| w.id == primary_wid).expect("pri");
            let sec_win = f
                .windows
                .iter()
                .find(|w| w.id == secondary_wid)
                .expect("sec");
            assert!(!pri_win.chrome.is_search_open);
            assert!(sec_win.chrome.is_search_open);
            assert!(pri_win.chrome.renaming_tab.is_none());
            assert!(sec_win.chrome.renaming_tab.is_some());
        }

        // Container UnifiedFeed projection + keybind dispatch in `ShellCore`
        let _ = core.dispatch(ShellAction::SelectTab {
            window_id: Some(primary_wid),
            tab_id: alpha_tab,
        });
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(primary_wid),
            input: KeyPressInput::char("q", scry_core::DomainKeyCode::KeyQ),
            is_input_focused: false,
        });
        let _ = core.settle().await;
        {
            let f = core.frame();
            let pri_win = f.windows.iter().find(|w| w.id == primary_wid).expect("pri");
            assert_eq!(pri_win.docked_panels.len(), 1);
            assert_eq!(pri_win.docked_panels[0].id.panel_key, "compose");
        }

        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(primary_wid),
            command: ShellCommand::NewContainer,
        });
        let cid = core
            .workspace()
            .window(primary_wid)
            .and_then(|w| w.active_tab_id())
            .expect("container id");
        let _ = core.dispatch(ShellAction::MoveSubtree {
            tab_id: alpha_tab,
            target_window: primary_wid,
            pos: scry_core::SubtreeDropPos::Into(cid),
        });
        let _ = core.dispatch(ShellAction::SelectTab {
            window_id: Some(primary_wid),
            tab_id: cid,
        });
        {
            let f = core.frame();
            let pri_win = f.windows.iter().find(|w| w.id == primary_wid).expect("pri");
            let ActiveSurface::Container {
                resolved_mode,
                ref feed_items,
                ..
            } = pri_win.active_surface
            else {
                panic!("expected Container surface");
            };
            assert_eq!(resolved_mode, ContainerViewMode::UnifiedFeed);
            assert_eq!(feed_items.len(), 1);
        }

        // Single-window / non-detached `HostCapabilities` graceful degradation!
        let router_sw = RuntimeRouter::new().with_plugin(SeamNotePlugin::default());
        let (_sandbox_sw, mut sw_core) = ShellCore::sandboxed_with_capabilities(
            "shell_core_seam_single_window",
            router_sw,
            HostCapabilities::single_window(),
        );
        let _ = sw_core.settle().await;
        let sw_wid = sw_core.frame().windows[0].id;

        // 1) `OpenSettings` degrades to inline `scry://settings` `SettingsTab` instead of `SettingsWindow`!
        let fx_open_settings = sw_core.dispatch(ShellAction::OpenSettings {
            section: Some("privacy".to_string()),
        });
        assert!(fx_open_settings.open_settings_window.is_none());
        assert!(sw_core.frame().settings_window.is_none());
        assert!(matches!(
            sw_core.frame().windows[0].active_surface,
            ActiveSurface::SettingsTab {
                section: "privacy",
                ..
            }
        ));

        // 2) `NewWindow`, `NewPrivateWindow`, `MoveTabToNewWindow`, and `ExternalOpen { new_window: true }`
        // stay inside the single window without spawning secondary OS windows!
        let fx_nw = sw_core.dispatch(ShellAction::Command {
            window_id: Some(sw_wid),
            command: ShellCommand::NewWindow,
        });
        assert!(fx_nw.opened_windows.is_empty());
        assert_eq!(sw_core.workspace().len(), 1);

        let fx_npw = sw_core.dispatch(ShellAction::Command {
            window_id: Some(sw_wid),
            command: ShellCommand::NewPrivateWindow,
        });
        assert!(fx_npw.opened_windows.is_empty());
        assert_eq!(sw_core.workspace().len(), 1);

        let fx_ext = sw_core.dispatch(ShellAction::ExternalOpen(ExternalOpenRequest {
            urls: vec!["note:single_win".to_string()],
            new_window: true,
            ..ExternalOpenRequest::default()
        }));
        assert!(fx_ext.opened_windows.is_empty());
        assert_eq!(sw_core.workspace().len(), 1);
        let _ = sw_core.settle().await;

        let active_note_tid = sw_core
            .workspace()
            .window(sw_wid)
            .and_then(|w| w.active_tab_id())
            .expect("active note tab");
        let fx_tear = sw_core.dispatch(ShellAction::MoveTabToNewWindow(active_note_tid));
        assert!(fx_tear.opened_windows.is_empty());
        assert_eq!(sw_core.workspace().len(), 1);

        // 3) `DockablePanel` detach requests stay docked inline when `detached_auxiliary_windows == false`!
        let _ = sw_core.dispatch(ShellAction::PanelAction {
            plugin_id: "notes".to_string(),
            action: PluginPanelAction::OpenForTab {
                panel_key: "compose".to_string(),
                tab_id: active_note_tid,
            },
        });
        let panel_id = LogicalPanelId::tab("notes", "compose", active_note_tid);
        let fx_detach = sw_core.dispatch(ShellAction::PanelUi {
            panel_id: panel_id.clone(),
            action: LogicalPanelUiAction::ToggleDetach,
        });
        assert!(fx_detach.opened_auxiliary_panels.is_empty());
        {
            let f = sw_core.frame();
            assert!(f.detached_panels.is_empty());
            assert_eq!(f.windows[0].docked_panels.len(), 1);
            assert!(!f.windows[0].docked_panels[0].state.is_detached);
        }
    }

    #[tokio::test]
    async fn test_shell_core_live_effect_delivery_screenshot_pool_drop_and_all_five_capabilities() {
        use scry_core::NavAction;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        struct CapRoute {
            slug: String,
        }
        impl scry_core::RouteMeta for CapRoute {
            fn canonical_uri(&self) -> Option<String> {
                Some(format!("cap:{}", self.slug))
            }
            fn default_title(&self) -> String {
                self.slug.clone()
            }
        }

        #[derive(Debug, Clone)]
        enum CapMsg {
            AsyncDone(String),
            TriggerFileDialog,
            FileDialogResolved(Option<std::path::PathBuf>),
            TriggerScreenshot,
            ScreenshotResolved(Result<RenderedScreenshot, String>),
            CopyText(String),
            CopyRgbaImage,
            CopyFiles(Vec<std::path::PathBuf>),
            ReadImageClipboard,
            ImageClipboardResolved(Option<usize>),
            ReadTextClipboard,
            TextClipboardResolved(Option<String>),
        }

        #[derive(Default)]
        struct CapPlugin {
            async_results: Vec<String>,
            dialog_results: Vec<Option<std::path::PathBuf>>,
            screenshot_results: Vec<Result<u32, String>>,
            image_clip_bytes: Vec<Option<usize>>,
            text_clip_results: Vec<Option<String>>,
        }

        impl PluginCore for CapPlugin {
            type Route = CapRoute;
            type Message = CapMsg;
            type Settings = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                "cap"
            }
            fn name(&self) -> &'static str {
                "Cap"
            }
            fn settings(&self) {}
            fn apply_settings(&mut self, _: (), _tabs: &mut scry_core::PluginTabStore<()>) {}
            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("cap:{}", route.slug)),
                    default_title: route.slug.clone(),
                    icon: String::new(),
                    display_type: String::new(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let slug = input.strip_prefix("cap:")?.to_string();
                let slug_for_fut = slug.clone();
                let task = PluginTask::future(async move { CapMsg::AsyncDone(slug_for_fut) });
                Some((
                    NavAction::FocusOrOpen {
                        route: CapRoute { slug: slug.clone() },
                        title: slug,
                        focus: true,
                    },
                    task,
                ))
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                match msg {
                    CapMsg::AsyncDone(s) => {
                        self.async_results.push(s);
                        PluginOutcome::none()
                    }
                    CapMsg::TriggerFileDialog => {
                        PluginOutcome::none().with_file_dialog(FileDialogRequest::new(
                            FileDialogSpec::directory("Pick Dir", None),
                            CapMsg::FileDialogResolved,
                        ))
                    }
                    CapMsg::FileDialogResolved(res) => {
                        self.dialog_results.push(res);
                        PluginOutcome::none()
                    }
                    CapMsg::TriggerScreenshot => PluginOutcome::none().with_screenshot_request(
                        PluginScreenshotRequest::new(None, 42u32, CapMsg::ScreenshotResolved),
                    ),
                    CapMsg::ScreenshotResolved(res) => {
                        self.screenshot_results.push(res.map(|img| img.width));
                        PluginOutcome::none()
                    }
                    CapMsg::CopyText(s) => {
                        PluginOutcome::none().with_clipboard(ClipboardPayload::Text(s))
                    }
                    CapMsg::CopyRgbaImage => {
                        PluginOutcome::none().with_clipboard(ClipboardPayload::RgbaImage {
                            width: 2,
                            height: 2,
                            rgba: Arc::new(vec![255u8; 16]),
                        })
                    }
                    CapMsg::CopyFiles(paths) => {
                        PluginOutcome::none().with_clipboard(ClipboardPayload::Files(paths))
                    }
                    CapMsg::ReadImageClipboard => {
                        PluginOutcome::none().with_clipboard_read(ClipboardReadRequest::new(
                            ClipboardReadKind::Image,
                            |data| {
                                CapMsg::ImageClipboardResolved(
                                    data.image_png.as_ref().map(Vec::len),
                                )
                            },
                        ))
                    }
                    CapMsg::ImageClipboardResolved(len) => {
                        self.image_clip_bytes.push(len);
                        PluginOutcome::none()
                    }
                    CapMsg::ReadTextClipboard => {
                        PluginOutcome::none().with_clipboard_read(ClipboardReadRequest::new(
                            ClipboardReadKind::Text,
                            |data| CapMsg::TextClipboardResolved(data.text),
                        ))
                    }
                    CapMsg::TextClipboardResolved(txt) => {
                        self.text_clip_results.push(txt);
                        PluginOutcome::none()
                    }
                }
            }
        }

        // 1. Live `ShellCore::boot` (`settle_capture == false`) returns full `HostEffects`
        // directly to GUI hosts without stealing futures/dialogs/screenshots into `queued_effects`!
        let sandbox = TestSandbox::new("shell_core_live_effects_and_caps");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let router = RuntimeRouter::new().with_plugin(CapPlugin::default());
        let (mut live_core, boot_fx) =
            ShellCore::boot(ShellBoot::new(profile, router).with_capabilities(HostCapabilities::desktop()));
        assert!(!live_core.settle_capture());
        assert!(!live_core.screenshot_pool().is_shutdown());
        let _ = boot_fx;

        let wid = live_core.frame().windows[0].id;
        let url_fx = live_core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: Some("cap:live".to_string()),
        });
        let (_, futs) = url_fx.plugin_tasks.into_parts();
        assert_eq!(
            futs.len(),
            1,
            "live ShellCore::dispatch must return PluginTask futures directly to GUI host"
        );
        for fut in futs {
            let rmsg = fut.await;
            let _ = live_core.dispatch(ShellAction::PluginMessage(rmsg));
        }
        assert_eq!(
            live_core
                .router()
                .plugin::<CapPlugin>("cap")
                .map(|p| p.async_results.as_slice()),
            Some(&["live".to_string()][..])
        );

        let dlg_fx = live_core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::TriggerFileDialog,
        )));
        assert_eq!(
            dlg_fx.file_dialogs.len(),
            1,
            "desktop native_file_dialogs:true must return FileDialogRequest in HostEffects"
        );

        let shot_fx = live_core.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::TriggerScreenshot,
        )));
        assert_eq!(
            shot_fx.screenshot_requests.len(),
            1,
            "desktop offscreen_capture:true must return PluginScreenshotRequest in HostEffects"
        );

        // Per-instance `ScreenshotWorkerPool` executes jobs and shuts down deterministically when `ShellCore` drops!
        let ran_job = Arc::new(AtomicBool::new(false));
        let woke_count = Arc::new(AtomicUsize::new(0));
        {
            let ran_c = Arc::clone(&ran_job);
            let woke_c = Arc::clone(&woke_count);
            let submitted = live_core.screenshot_pool().submit(
                Box::new(|res| res.map(|r| r.width)),
                move |cancel| {
                    if cancel.is_aborted() {
                        return None;
                    }
                    ran_c.store(true, Ordering::SeqCst);
                    Some(Ok(RenderedScreenshot {
                        width: 64,
                        height: 64,
                        rgba: Arc::new(vec![0u8; 64 * 64 * 4]),
                        png_bytes: Vec::new(),
                    }))
                },
                move || {
                    woke_c.fetch_add(1, Ordering::SeqCst);
                },
            );
            assert!(submitted.is_ok());
        }
        assert!(
            live_core
                .screenshot_pool()
                .wait_idle(std::time::Duration::from_secs(5)),
            "screenshot worker completed"
        );
        assert!(ran_job.load(Ordering::SeqCst));
        assert_eq!(woke_count.load(Ordering::SeqCst), 1);
        assert_eq!(
            live_core
                .screenshot_pool()
                .drain_ready::<Result<u32, String>>(),
            vec![Ok(64)]
        );
        drop(live_core); // Joins worker threads deterministically on Drop!

        // 2. Verify `native_file_dialogs: false`, `image_clipboard: false`, and `offscreen_capture: false`!
        let restricted_caps = HostCapabilities {
            multi_window: true,
            detached_auxiliary_windows: true,
            native_file_dialogs: false,
            image_clipboard: false,
            offscreen_capture: false,
            ..HostCapabilities::desktop()
        };
        let (_sandbox2, mut restricted) = ShellCore::sandboxed_with_capabilities(
            "shell_core_restricted_caps",
            RuntimeRouter::new().with_plugin(CapPlugin::default()),
            restricted_caps,
        );
        let _ = restricted.settle().await;

        // 2a) `native_file_dialogs == false`: plugin `FileDialogRequest` & settings directory picker
        // resolve immediately with `None` instead of emitting OS file dialog requests!
        restricted.set_settle_capture(false);
        let fx_no_dlg = restricted.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::TriggerFileDialog,
        )));
        assert!(
            fx_no_dlg.file_dialogs.is_empty(),
            "native_file_dialogs:false must not emit OS file_dialogs"
        );
        assert_eq!(
            restricted
                .router()
                .plugin::<CapPlugin>("cap")
                .map(|p| p.dialog_results.as_slice()),
            Some(&[None][..]),
            "native_file_dialogs:false must immediately resolve FileDialogRequest with None"
        );

        let before_cfg = restricted
            .settings()
            .profile_path_draft(ProfilePathKind::ConfigDir)
            .to_string();
        let fx_no_picker = restricted.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::BrowseProfileConfigDir,
            false,
        )));
        assert!(
            fx_no_picker.settings_pickers.is_empty(),
            "native_file_dialogs:false must not emit OS settings_pickers"
        );
        assert_eq!(
            restricted
                .settings()
                .profile_path_draft(ProfilePathKind::ConfigDir),
            before_cfg
        );

        // 2b) `image_clipboard == false`: `ClipboardPayload::Text` still emits to OS, while
        // `RgbaImage` and `Files` stay inside `ShellCore`'s internal fallback clipboard and
        // `ClipboardReadKind::Image` resolves from that internal fallback clipboard!
        let fx_txt_clip = restricted.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::CopyText("hello os".to_string()),
        )));
        assert_eq!(
            fx_txt_clip.clipboard_writes,
            vec![ClipboardPayload::Text("hello os".to_string())],
            "image_clipboard:false must still emit ClipboardPayload::Text to OS"
        );

        let fx_img_clip = restricted.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::CopyRgbaImage,
        )));
        assert!(
            fx_img_clip.clipboard_writes.is_empty(),
            "image_clipboard:false must not emit RgbaImage to OS clipboard_writes"
        );
        assert!(matches!(
            restricted.sandbox_clipboard(),
            Some(ClipboardPayload::RgbaImage { width: 2, height: 2, .. })
        ));

        let fx_read_img = restricted.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::ReadImageClipboard,
        )));
        assert!(
            fx_read_img.clipboard_reads.is_empty(),
            "image_clipboard:false must resolve ClipboardReadKind::Image internally without OS read"
        );
        assert!(
            restricted
                .router()
                .plugin::<CapPlugin>("cap")
                .and_then(|p| p.image_clip_bytes.first().copied().flatten())
                .is_some_and(|n| n > 0),
            "internal fallback clipboard must encode PNG bytes for ClipboardReadKind::Image"
        );

        let fx_files_clip = restricted.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::CopyFiles(vec![std::path::PathBuf::from("/tmp/sample.png")]),
        )));
        assert!(
            fx_files_clip.clipboard_writes.is_empty(),
            "image_clipboard:false must not emit Files to OS clipboard_writes"
        );
        assert!(matches!(
            restricted.sandbox_clipboard(),
            Some(ClipboardPayload::Files(_))
        ));

        let fx_read_txt = restricted.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::ReadTextClipboard,
        )));
        assert_eq!(
            fx_read_txt.clipboard_reads.len(),
            1,
            "image_clipboard:false must still emit ClipboardReadKind::Text to OS when live"
        );

        // 2c) `offscreen_capture == false`: immediately resolves `PluginScreenshotRequest` with Err!
        let fx_no_shot = restricted.dispatch(ShellAction::PluginMessage(RouterMessage::new(
            "cap",
            CapMsg::TriggerScreenshot,
        )));
        assert!(
            fx_no_shot.screenshot_requests.is_empty(),
            "offscreen_capture:false must not emit screenshot_requests"
        );
        assert_eq!(
            restricted
                .router()
                .plugin::<CapPlugin>("cap")
                .map(|p| p.screenshot_results.as_slice()),
            Some(&[Err(
                "Offscreen screenshot capture disabled by host capabilities".to_string()
            )][..])
        );

        // 2d) `SettingsController::fallback_browser_draft` getter reflects draft updates directly!
        assert_eq!(restricted.settings().fallback_browser_draft(), "");
        let _ = restricted.dispatch(ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetFallbackBrowser("firefox %u".to_string()),
            false,
        )));
        assert_eq!(restricted.settings().fallback_browser_draft(), "firefox %u");
    }

    #[tokio::test(start_paused = true)]
    async fn test_endpoint_rate_limiter_priority_lanes_quota_floor_coalescing_backoff_and_live_bypass() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;

        let cfg = EndpointRateLimitConfig {
            default_bucket: EndpointBucketConfig::new(Duration::from_millis(100))
                .with_burst(1)
                .with_background_floor(5),
            default_media_max_concurrent: 1,
            ..EndpointRateLimitConfig::default()
        };
        let limiter = EndpointRateLimiter::new(cfg);

        // 1. First interactive request acquires initial burst immediately; queued Interactive drains strictly ahead of Background
        limiter
            .acquire("TweetDetail", RequestPriority::Interactive)
            .await;

        let order = Arc::new( std::sync::Mutex::new(Vec::<&'static str>::new()));
        let mut handles = Vec::new();
        for (label, prio) in [
            ("bg-1", RequestPriority::Background),
            ("bg-2", RequestPriority::Background),
            ("fg-1", RequestPriority::Interactive),
            ("fg-2", RequestPriority::Interactive),
        ] {
            let lim = limiter.clone();
            let ord = Arc::clone(&order);
            handles.push(tokio::spawn(async move {
                lim.acquire("TweetDetail", prio).await;
                ord.lock().expect("order lock").push(label);
            }));
            tokio::task::yield_now().await;
        }

        tokio::time::advance(Duration::from_millis(450)).await;
        for h in handles {
            h.await.expect("join waiter");
        }
        assert_eq!(
            *order.lock().expect("order lock"),
            vec!["fg-1", "fg-2", "bg-1", "bg-2"],
            "Interactive waiters must drain strictly ahead of Background waiters"
        );

        // 2. Server-header quota window (`remaining <= 5` pauses Background while allowing Interactive; `remaining == 0` pauses all until reset)
        tokio::time::advance(Duration::from_secs(1)).await;
        let parsed = parse_rate_limit_headers([
            ("X-Rate-Limit-Limit", "150"),
            ("x-rate-limit-remaining", "5"),
            ("x-rate-limit-reset", "1700000900"),
        ])
        .expect("parse headers");
        assert_eq!(parsed.limit, Some(150));
        assert_eq!(parsed.remaining, Some(5));
        assert_eq!(parsed.reset_epoch_secs, Some(1700000900));

        limiter.record_rate_limit_window_with_reset_after(
            "HomeTimeline",
            Some(150),
            Some(5),
            Some(1700000900),
            Some(Duration::from_secs(30)),
        );
        assert!(
            limiter.should_pause_background("HomeTimeline"),
            "remaining == 5 (<= floor 5) must report should_pause_background == true"
        );

        let bg_done = Arc::new(AtomicUsize::new(0));
        let lim_bg = limiter.clone();
        let bg_done_cl = Arc::clone(&bg_done);
        let bg_task = tokio::spawn(async move {
            lim_bg
                .acquire("HomeTimeline", RequestPriority::Background)
                .await;
            bg_done_cl.fetch_add(1, Ordering::SeqCst);
        });
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(5)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            bg_done.load(Ordering::SeqCst),
            0,
            "Background request must stay paused while remaining <= 5 before reset window expires"
        );

        // Meanwhile, an Interactive request on HomeTimeline succeeds immediately without waiting 30s!
        limiter
            .acquire("HomeTimeline", RequestPriority::Interactive)
            .await;
        assert_eq!(
            limiter.window_state("HomeTimeline").and_then(|w| w.remaining),
            Some(4),
            "Granting Interactive slot inside active window decrements tracked remaining from 5 -> 4"
        );

        // Advance past the 30s reset window -> paused Background waiter resumes automatically!
        tokio::time::advance(Duration::from_secs(26)).await;
        bg_task.await.expect("bg task resumes after reset");
        assert_eq!(bg_done.load(Ordering::SeqCst), 1);
        assert!(!limiter.should_pause_background("HomeTimeline"));

        // 3. Duplicate in-flight key coalescing + Background -> Interactive priority promotion
        tokio::time::advance(Duration::from_secs(1)).await;
        // Consume burst on SearchTimeline so subsequent requests queue behind 100ms interval
        limiter
            .acquire("SearchTimeline", RequestPriority::Interactive)
            .await;

        let leader_calls = Arc::new(AtomicUsize::new(0));
        let seq_log = Arc::new(std::sync::Mutex::new(Vec::<&'static str>::new()));

        // Enqueue an unrelated Background request first ("other-bg")
        let lim_other = limiter.clone();
        let seq_other = Arc::clone(&seq_log);
        let other_bg = tokio::spawn(async move {
            lim_other
                .acquire("SearchTimeline", RequestPriority::Background)
                .await;
            seq_other.lock().expect("seq").push("other-bg");
        });
        tokio::task::yield_now().await;

        // Start coalesced Background leader for key "q=rust" (initially behind "other-bg")
        let lim_c1 = limiter.clone();
        let lim_c1_leader = limiter.clone();
        let calls_c1 = Arc::clone(&leader_calls);
        let seq_c1 = Arc::clone(&seq_log);
        let c1 = tokio::spawn(async move {
            lim_c1
                .coalesce::<String, String, _, _>(
                    "SearchTimeline",
                    "q=rust",
                    RequestPriority::Background,
                    move |inflight| async move {
                        lim_c1_leader
                            .acquire_for_inflight(&inflight, RequestPriority::Background)
                            .await;
                        calls_c1.fetch_add(1, Ordering::SeqCst);
                        seq_c1.lock().expect("seq").push("coalesced-rust");
                        Ok("results:rust".to_string())
                    },
                )
                .await
        });
        tokio::task::yield_now().await;

        // Join the SAME key "q=rust" with Interactive priority -> promotes leader ahead of "other-bg"!
        let lim_c2 = limiter.clone();
        let c2 = tokio::spawn(async move {
            lim_c2
                .coalesce::<String, String, _, _>(
                    "SearchTimeline",
                    "q=rust",
                    RequestPriority::Interactive,
                    |_| async move { Ok("should-not-run".to_string()) },
                )
                .await
        });
        tokio::task::yield_now().await;

        tokio::time::advance(Duration::from_millis(250)).await;
        let r1 = c1.await.expect("c1 join").expect("c1 ok");
        let r2 = c2.await.expect("c2 join").expect("c2 ok");
        other_bg.await.expect("other_bg join");

        assert_eq!(r1, "results:rust");
        assert_eq!(r2, "results:rust");
        assert_eq!(
            leader_calls.load(Ordering::SeqCst),
            1,
            "Duplicate concurrent key must execute leader exactly once"
        );
        assert_eq!(
            *seq_log.lock().expect("seq"),
            vec!["coalesced-rust", "other-bg"],
            "Joining with Interactive priority must promote coalesced leader ahead of queued Background requests"
        );

        // 4. 429/503 Retry-After backoff & MediaPermit priority ordering
        let backoff_dur = limiter.record_backoff("UserTweets", Some("3"));
        assert_eq!(backoff_dur, Duration::from_secs(3));
        let lim_bo = limiter.clone();
        let bo_done = Arc::new(AtomicUsize::new(0));
        let bo_done_cl = Arc::clone(&bo_done);
        let bo_task = tokio::spawn(async move {
            lim_bo
                .acquire("UserTweets", RequestPriority::Interactive)
                .await;
            bo_done_cl.fetch_add(1, Ordering::SeqCst);
        });
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(2)).await;
        tokio::task::yield_now().await;
        assert_eq!(bo_done.load(Ordering::SeqCst), 0);
        tokio::time::advance(Duration::from_millis(1100)).await;
        bo_task.await.expect("backoff elapsed");
        assert_eq!(bo_done.load(Ordering::SeqCst), 1);
        limiter.record_success("UserTweets");

        let media_p0 = limiter
            .acquire_media_permit("pbs.twimg.com", RequestPriority::Interactive)
            .await;
        let media_order = Arc::new(std::sync::Mutex::new(Vec::<&'static str>::new()));
        let lim_m_bg = limiter.clone();
        let mo_bg = Arc::clone(&media_order);
        let m_bg = tokio::spawn(async move {
            let _p = lim_m_bg
                .acquire_media_permit("pbs.twimg.com", RequestPriority::Background)
                .await;
            mo_bg.lock().expect("mo").push("media-bg");
        });
        tokio::task::yield_now().await;
        let lim_m_fg = limiter.clone();
        let mo_fg = Arc::clone(&media_order);
        let m_fg = tokio::spawn(async move {
            let _p = lim_m_fg
                .acquire_media_permit("pbs.twimg.com", RequestPriority::Interactive)
                .await;
            mo_fg.lock().expect("mo").push("media-fg");
        });
        tokio::task::yield_now().await;
        drop(media_p0);
        m_fg.await.expect("m_fg");
        m_bg.await.expect("m_bg");
        assert_eq!(
            *media_order.lock().expect("mo"),
            vec!["media-fg", "media-bg"]
        );

        // 5. Live `enforce_rate_limits` bypass toggle wakes blocked quota/interval waiters immediately
        limiter.record_rate_limit_window_with_reset_after(
            "Bookmarks",
            Some(50),
            Some(0),
            Some(1700009999),
            Some(Duration::from_secs(600)),
        );
        let bypass_done = Arc::new(AtomicUsize::new(0));
        let lim_by = limiter.clone();
        let by_cl = Arc::clone(&bypass_done);
        let by_task = tokio::spawn(async move {
            lim_by
                .acquire("Bookmarks", RequestPriority::Interactive)
                .await;
            by_cl.fetch_add(1, Ordering::SeqCst);
        });
        tokio::task::yield_now().await;
        assert_eq!(bypass_done.load(Ordering::SeqCst), 0);
        limiter.set_enforce_rate_limits(false);
        by_task.await.expect("woken immediately by live bypass");
        assert_eq!(bypass_done.load(Ordering::SeqCst), 1);
        assert!(!limiter.enforce_rate_limits());
    }

    #[tokio::test(start_paused = true)]
    async fn test_endpoint_rate_limiter_per_resource_poll_guard_prefix_buckets_and_live_promotion() {
        use std::collections::HashMap;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;

        let mut bucket_overrides = HashMap::new();
        bucket_overrides.insert(
            "chan:site".to_string(),
            EndpointBucketConfig::new(Duration::from_millis(1050))
                .with_burst(1)
                .with_background_floor(0),
        );
        bucket_overrides.insert(
            "chan:archive".to_string(),
            EndpointBucketConfig::new(Duration::from_millis(1500))
                .with_burst(2)
                .with_background_floor(0),
        );
        bucket_overrides.insert(
            "chan:archive:archive.4plebs.org".to_string(),
            EndpointBucketConfig::new(Duration::from_millis(2250))
                .with_burst(2)
                .with_background_floor(0),
        );

        let mut media_concurrency_overrides = HashMap::new();
        media_concurrency_overrides.insert("chan:site".to_string(), 6);
        media_concurrency_overrides.insert("chan:archive".to_string(), 3);

        let mut resource_min_interval_overrides = HashMap::new();
        resource_min_interval_overrides.insert("chan:site".to_string(), Duration::from_secs(10));

        let cfg = EndpointRateLimitConfig {
            enforce_rate_limits: true,
            bucket_overrides,
            media_concurrency_overrides,
            resource_min_interval_overrides,
            ..EndpointRateLimitConfig::default()
        };

        // 1. Hierarchical `:` prefix resolution with exact per-domain override precedence
        assert_eq!(
            cfg.bucket_for("chan:site:4chan").min_interval,
            Duration::from_millis(1050)
        );
        assert_eq!(cfg.bucket_for("chan:site:8chan.moe").burst, 1);
        assert_eq!(
            cfg.bucket_for("chan:archive:desuarchive.org").min_interval,
            Duration::from_millis(1500)
        );
        assert_eq!(cfg.bucket_for("chan:archive:desuarchive.org").burst, 2);
        assert_eq!(
            cfg.bucket_for("chan:archive:archive.4plebs.org").min_interval,
            Duration::from_millis(2250)
        );
        assert_eq!(cfg.media_limit_for("chan:site:4chan"), 6);
        assert_eq!(cfg.media_limit_for("chan:archive:archive.4plebs.org"), 3);
        assert_eq!(
            cfg.resource_min_interval_for("chan:site:4chan"),
            Some(Duration::from_secs(10))
        );
        assert_eq!(
            cfg.resource_min_interval_for("chan:archive:desuarchive.org"),
            None
        );

        let limiter = EndpointRateLimiter::new(cfg);

        // 2. Record initial poll of thread:g:100 on 4chan (consuming initial burst slot)
        limiter
            .acquire("chan:site:4chan", RequestPriority::Interactive)
            .await;
        limiter.record_resource_poll("chan:site:4chan", "thread:g:100");

        // Spawn repeated Background poll of SAME resource ("thread:g:100") alongside DIFFERENT resource ("thread:g:200")
        // and same resource key on a DIFFERENT site ("chan:site:8chan.moe")
        let same_done = Arc::new(AtomicUsize::new(0));
        let other_done = Arc::new(AtomicUsize::new(0));
        let other_site_done = Arc::new(AtomicUsize::new(0));

        let lim_same = limiter.clone();
        let same_done_cl = Arc::clone(&same_done);
        let same_task = tokio::spawn(async move {
            lim_same
                .await_resource_poll_guard(
                    "chan:site:4chan",
                    "thread:g:100",
                    RequestPriority::Background,
                    None,
                )
                .await;
            lim_same
                .acquire("chan:site:4chan", RequestPriority::Background)
                .await;
            same_done_cl.fetch_add(1, Ordering::SeqCst);
        });

        let lim_other = limiter.clone();
        let other_done_cl = Arc::clone(&other_done);
        let other_task = tokio::spawn(async move {
            lim_other
                .await_resource_poll_guard(
                    "chan:site:4chan",
                    "thread:g:200",
                    RequestPriority::Background,
                    None,
                )
                .await;
            lim_other
                .acquire("chan:site:4chan", RequestPriority::Background)
                .await;
            other_done_cl.fetch_add(1, Ordering::SeqCst);
        });

        let lim_site2 = limiter.clone();
        let site2_done_cl = Arc::clone(&other_site_done);
        let site2_task = tokio::spawn(async move {
            lim_site2
                .await_resource_poll_guard(
                    "chan:site:8chan.moe",
                    "thread:g:100",
                    RequestPriority::Background,
                    None,
                )
                .await;
            lim_site2
                .acquire("chan:site:8chan.moe", RequestPriority::Background)
                .await;
            site2_done_cl.fetch_add(1, Ordering::SeqCst);
        });

        tokio::task::yield_now().await;
        // Different site bucket completes immediately (fresh burst, never polled on 8chan.moe)
        site2_task.await.expect("8chan.moe independent bucket");
        assert_eq!(other_site_done.load(Ordering::SeqCst), 1);
        assert_eq!(other_done.load(Ordering::SeqCst), 0);
        assert_eq!(same_done.load(Ordering::SeqCst), 0);

        // At +1.1s, different thread on 4chan completes after 1050ms bucket spacing, while same thread still waits for 10s
        tokio::time::advance(Duration::from_millis(1100)).await;
        other_task.await.expect("different thread only waits 1050ms");
        assert_eq!(other_done.load(Ordering::SeqCst), 1);
        assert_eq!(same_done.load(Ordering::SeqCst), 0);

        // Direct Interactive poll of thread:g:100 bypasses the 10s resource floor!
        limiter
            .await_resource_poll_guard(
                "chan:site:4chan",
                "thread:g:100",
                RequestPriority::Interactive,
                None,
            )
            .await;

        // At +10.1s total, same-thread Background poll completes
        tokio::time::advance(Duration::from_secs(9)).await;
        same_task.await.expect("same thread completes after 10s");
        assert_eq!(same_done.load(Ordering::SeqCst), 1);

        // 3. Interactive caller attaching to a coalesced Background leader sleeping in await_resource_poll_guard promotes & wakes it immediately
        tokio::time::advance(Duration::from_secs(2)).await;
        limiter.record_resource_poll("chan:site:4chan", "thread:g:300");

        let lim_c1 = limiter.clone();
        let lim_c1_inner = limiter.clone();
        let leader_runs = Arc::new(AtomicUsize::new(0));
        let runs_cl = Arc::clone(&leader_runs);
        let bg_coalesced = tokio::spawn(async move {
            lim_c1
                .coalesce::<u64, String, _, _>(
                    "chan:site:4chan",
                    "thread:g:300",
                    RequestPriority::Background,
                    move |inflight| async move {
                        lim_c1_inner
                            .await_resource_poll_guard(
                                "chan:site:4chan",
                                "thread:g:300",
                                RequestPriority::Background,
                                Some(&inflight),
                            )
                            .await;
                        lim_c1_inner
                            .acquire_for_inflight(&inflight, RequestPriority::Background)
                            .await;
                        runs_cl.fetch_add(1, Ordering::SeqCst);
                        Ok(300_u64)
                    },
                )
                .await
        });
        tokio::task::yield_now().await;
        assert_eq!(leader_runs.load(Ordering::SeqCst), 0);

        // Interactive follower joins at +100ms (well before 10s cooldown) -> wakes leader immediately!
        tokio::time::advance(Duration::from_millis(100)).await;
        let fg_joined = limiter
            .coalesce::<u64, String, _, _>(
                "chan:site:4chan",
                "thread:g:300",
                RequestPriority::Interactive,
                |_| async move { Ok(0_u64) },
            )
            .await
            .expect("fg join ok");
        let bg_joined = bg_coalesced.await.expect("bg join").expect("bg ok");
        assert_eq!(fg_joined, 300);
        assert_eq!(bg_joined, 300);
        assert_eq!(leader_runs.load(Ordering::SeqCst), 1);

        // 4. Live `set_enforce_rate_limits(false)` wakes a Background waiter sleeping in await_resource_poll_guard immediately
        limiter.record_resource_poll("chan:site:4chan", "thread:g:400");
        let bypass_woken = Arc::new(AtomicUsize::new(0));
        let lim_bp = limiter.clone();
        let bp_cl = Arc::clone(&bypass_woken);
        let bp_task = tokio::spawn(async move {
            lim_bp
                .await_resource_poll_guard(
                    "chan:site:4chan",
                    "thread:g:400",
                    RequestPriority::Background,
                    None,
                )
                .await;
            bp_cl.fetch_add(1, Ordering::SeqCst);
        });
        tokio::task::yield_now().await;
        assert_eq!(bypass_woken.load(Ordering::SeqCst), 0);

        limiter.set_enforce_rate_limits(false);
        bp_task.await.expect("live bypass wakes resource poll guard");
        assert_eq!(bypass_woken.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_shell_core_sidebar_and_default_tab_view_models() {
        use scry_core::{
            ContainerViewMode, FeedItem, NavAction, ShellTabKind, TabBadge, TabId, TabModifyOp,
        };
        use crate::{
            PluginCore, PluginOutcome, PluginRouteMeta, PluginSnapshot, PluginStateRef, PluginTask,
            PluginUpdateContext,
        };

        #[derive(Default)]
        struct ProjPlugin {
            mergeable: bool,
            emit_feed: bool,
            id_str: &'static str,
            name_str: &'static str,
        }

        impl PluginCore for ProjPlugin {
            type Route = String;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                self.id_str
            }
            fn name(&self) -> &'static str {
                self.name_str
            }
            fn supports_custom_container(&self) -> bool {
                self.mergeable
            }
            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{route}", self.id_str)),
                    default_title: format!("{}: {route}", self.name_str),
                    icon: "📌".to_string(),
                    display_type: self.name_str.to_string(),
                }
            }
            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let prefix = format!("{}://", self.id_str);
                let slug = input.strip_prefix(&prefix)?;
                Some((
                    NavAction::OpenNew {
                        route: slug.to_string(),
                        title: format!("{}: {slug}", self.name_str),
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
            fn feed_items(
                &self,
                tab_id: TabId,
                route: &Self::Route,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                if !self.emit_feed {
                    return Vec::new();
                }
                vec![FeedItem {
                    id: format!("{}:{route}", self.id_str),
                    plugin_id: self.id_str.to_string(),
                    plugin_badge: "📌".to_string(),
                    source_tab_id: tab_id,
                    source_label: route.clone(),
                    author: Some("Alice".to_string()),
                    timestamp_unix: 1_700_000_100,
                    timestamp_display: "now".to_string(),
                    title: Some(format!("Entry {route}")),
                    body_summary: "Projected summary".to_string(),
                    thumbnail_path: None,
                    target_url: format!("{}://{route}", self.id_str),
                    is_unread: true,
                    is_highlighted: false,
                    ..Default::default()
                }]
            }
        }

        let router = RuntimeRouter::new()
            .with_plugin(ProjPlugin {
                mergeable: true,
                emit_feed: true,
                id_str: "alpha",
                name_str: "Alpha",
            })
            .with_plugin(ProjPlugin {
                mergeable: false,
                emit_feed: false,
                id_str: "beta",
                name_str: "Beta",
            });
        let (_sandbox, mut core) = ShellCore::sandboxed("sidebar_and_default_vms", router);
        let wid = core.workspace().focused_id().expect("primary wid");

        // 1. Default-tab view models: Blank, DormantPlugin, UnclaimedUrl
        let pub_blank = core.blank_tab_view_model(false);
        assert_eq!(pub_blank.heading, "New Tab");
        let priv_blank = core.blank_tab_view_model(true);
        assert_eq!(priv_blank.heading, "🕶️ Private Tab");
        assert!(priv_blank.subtitle.contains("Ephemeral session"));

        let dormant = core.dormant_plugin_view_model("alpha", "Alpha: doc1");
        assert_eq!(dormant.heading, "⏸ Dormant Tab");
        assert_eq!(
            dormant.headline,
            "Plugin \"Alpha\" (alpha) is currently disabled"
        );
        assert!(dormant.subtitle.contains("\"Alpha: doc1\""));
        assert_eq!(dormant.manage_section, "plugins");

        let unclaimed_no_fb = core.unclaimed_url_view_model("https://example.org/x");
        assert!(!unclaimed_no_fb.has_explicit_fallback);
        assert!(unclaimed_no_fb.show_manage_plugins);
        assert_eq!(
            unclaimed_no_fb.headline,
            "No enabled plugin claims: https://example.org/x"
        );
        core.settings_mut().set_fallback_browser("firefox %u");
        let unclaimed_with_fb = core.unclaimed_url_view_model("https://example.org/x");
        assert!(unclaimed_with_fb.has_explicit_fallback);

        // 2. Build hierarchical tree with Container + children + badges + 404 alert + closed tab
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: Some("alpha://root-one".to_string()),
        });
        let root_one = core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("root_one");

        let ws_fx = core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddContainer {
                parent_id: None,
                title: "Mixed Folder".to_string(),
                select: true,
            },
        );
        let folder_id = ws_fx.affected_tab.expect("folder_id");
        let _ = core.commit_workspace(ws_fx);

        let ws_c1 = core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: Some(folder_id),
                title: "Alpha Child".to_string(),
                kind: ShellTabKind::View(
                    PluginRoute::from_typed(
                        "alpha",
                        PluginRouteMeta {
                            canonical_uri: Some("alpha://c1".to_string()),
                            default_title: "Alpha Child".to_string(),
                            icon: "📌".to_string(),
                            display_type: "Alpha".to_string(),
                        },
                        &"c1".to_string(),
                    )
                    .expect("route"),
                ),
                force_private: false,
                select: false,
            },
        );
        let child_alpha = ws_c1.affected_tab.expect("child_alpha");
        let _ = core.commit_workspace(ws_c1);

        let ws_c2 = core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::AddTab {
                parent_id: Some(folder_id),
                title: "Beta Dead Child".to_string(),
                kind: ShellTabKind::View(
                    PluginRoute::from_typed(
                        "beta",
                        PluginRouteMeta {
                            canonical_uri: Some("beta://c2".to_string()),
                            default_title: "Beta Dead Child".to_string(),
                            icon: "📌".to_string(),
                            display_type: "Beta".to_string(),
                        },
                        &"c2".to_string(),
                    )
                    .expect("route"),
                ),
                force_private: true,
                select: false,
            },
        );
        let child_beta = ws_c2.affected_tab.expect("child_beta");
        let _ = core.commit_workspace(ws_c2);

        // Set unread+highlight badge on child_alpha and 404 alert on child_beta
        let fx_b1 = core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::SetBadge {
                tab_id: child_alpha,
                badge: TabBadge {
                    primary_count: 4,
                    highlight_count: 2,
                    highlight_label: Some("You".to_string()),
                    alert_label: None,
                },
            },
        );
        let _ = core.commit_workspace(fx_b1);
        let fx_b2 = core.workspace_mut().modify_tab(
            wid,
            TabModifyOp::SetBadge {
                tab_id: child_beta,
                badge: TabBadge {
                    primary_count: 0,
                    highlight_count: 0,
                    highlight_label: None,
                    alert_label: Some("404".to_string()),
                },
            },
        );
        let _ = core.commit_workspace(fx_b2);

        // Container surface VM: heterogeneous plugins (`alpha` + `beta`) -> Auto resolves to UnifiedFeed
        // with `unprojected_tab_count == 1` (`beta` has no feed items)!
        let cont_vm = core
            .container_surface_view_model(wid, folder_id)
            .expect("container surface vm");
        assert!(!cont_vm.mode_bar.can_plugin_merge);
        assert_eq!(cont_vm.mode_bar.resolved_mode, ContainerViewMode::UnifiedFeed);
        assert_eq!(cont_vm.mode_bar.unprojected_tab_count, 1);
        assert_eq!(
            cont_vm.mode_bar.unprojected_note.as_deref(),
            Some("1 child tab(s) have no feed items yet")
        );
        assert_eq!(
            cont_vm
                .mode_bar
                .buttons
                .iter()
                .map(|b| b.label)
                .collect::<Vec<_>>(),
            vec!["Auto", "Unified Feed", "Folder Overview"]
        );
        assert_eq!(core.folder_overview_rows(wid, folder_id).len(), 2);

        // Context-menu enablement on `folder_id` vs leaf `root_one`
        let folder_menu = core
            .tab_context_menu_model(wid, folder_id)
            .expect("folder menu");
        assert!(folder_menu.can_close_child_tabs);
        assert!(folder_menu.can_close_dead_tabs);
        assert!(folder_menu.can_move_up);
        assert!(!folder_menu.can_move_down);
        assert!(folder_menu.can_move_to_new_window);

        let root_menu = core
            .tab_context_menu_model(wid, root_one)
            .expect("root_one menu");
        assert!(!root_menu.can_close_child_tabs);
        assert!(!root_menu.can_close_dead_tabs);
        assert!(!root_menu.can_move_up);
        assert!(root_menu.can_move_down);

        // Close `root_one`, open history popover, and collapse `folder_id` -> inspect `sidebar_view_model`
        let _ = core.dispatch(ShellAction::CloseTab(root_one));
        let _ = core.dispatch(ShellAction::ToggleHistoryPopover(wid));
        let fx_col = core
            .workspace_mut()
            .modify_tab(wid, TabModifyOp::ToggleCollapse(folder_id));
        let _ = core.commit_workspace(fx_col);

        let sb = core.sidebar_view_model(wid).expect("sidebar vm");
        assert!(sb.is_history_open);
        let hist = sb.closed_history.expect("closed history when open");
        assert_eq!(hist.tabs.len(), 1);
        assert!(hist.tabs[0].display_label.contains("Alpha: root-one"));

        assert_eq!(sb.rows.len(), 1);
        assert_eq!(sb.rows[0].id, folder_id);
        assert_eq!(sb.rows[0].prefix, "▶ ");
        assert_eq!(
            sb.rows[0].badge,
            Some(crate::SidebarBadgeModel {
                kind: crate::SidebarBadgeKind::Highlight,
                label: "+4 (2 You)".to_string(),
            })
        );
    }

    #[tokio::test]
    async fn test_four_stage_scoped_keybind_dispatch_panel_isolation_and_unified_feed_full_parity() {
        use scry_core::{
            ContainerViewMode, DomainKeyCode, DomainNamedKey, FeedItem, KeyPressInput, MediaKey,
            NavAction, PluginKeybindSpec, ShellCommand, TabId,
        };

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct ScopedRoute(String);

        struct ScopedStreamPlugin {
            id: &'static str,
            tab_action_id: &'static str,
            tab_key: &'static str,
            panel_key: Option<&'static str>,
            received_actions: Vec<String>,
            refreshed_tabs: Vec<TabId>,
            items: Vec<(String, String, i64, Option<MediaKey>)>,
        }

        impl PluginCore for ScopedStreamPlugin {
            type Route = ScopedRoute;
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

            fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
                let mut v = vec![PluginKeybindSpec::tab(
                    self.tab_action_id,
                    self.tab_action_id,
                    [self.tab_key],
                    Some("Stream"),
                )];
                if let Some(pk) = self.panel_key {
                    v.push(PluginKeybindSpec::panel(
                        pk,
                        "toggle_panel_mode",
                        "Toggle Panel Mode",
                        ["Alt+m"],
                        true,
                        Some("Composer"),
                    ));
                }
                v
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("https://{}.example/{}", self.id, r.0)),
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
                let prefix = format!("https://{}.example/", self.id);
                input.strip_prefix(&prefix).map(|slug| {
                    (
                        NavAction::OpenNew {
                            title: format!("{} {}", self.id, slug),
                            route: ScopedRoute(slug.to_string()),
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
                self.items
                    .iter()
                    .map(|(id, body, ts, thumb)| FeedItem {
                        id: id.clone(),
                        plugin_id: self.id.to_string(),
                        plugin_badge: "📰".to_string(),
                        source_tab_id: tab_id,
                        source_label: self.id.to_string(),
                        author: Some("Alice".to_string()),
                        title: Some(format!("Item {id}")),
                        body_summary: body.clone(),
                        timestamp_unix: *ts,
                        timestamp_display: ts.to_string(),
                        thumbnail_path: thumb.clone(),
                        is_unread: false,
                        is_highlighted: false,
                        target_url: format!("https://external.example/{id}"),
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
                if let PluginEvent::KeybindAction(act) = event {
                    if act == scry_core::STREAM_ACTION_OPEN_COMPOSER
                        && let Some(pk) = self.panel_key
                    {
                        self.received_actions.push(act);
                        return PluginOutcome::none().with_panel_action(PluginPanelAction::Open {
                            panel_key: pk.to_string(),
                            pin_to_tab: None,
                        });
                    }
                    if act == scry_core::STREAM_ACTION_REFRESH
                        && let Some(tid) = ctx.active_tab
                    {
                        self.refreshed_tabs.push(tid);
                    }
                    self.received_actions.push(act);
                }
                PluginOutcome::none()
            }
        }

        let thumb_a = MediaKey::ephemeral("thumb_a");
        let thumb_b = MediaKey::ephemeral("thumb_b");
        let router = RuntimeRouter::new()
            .with_plugin(ScopedStreamPlugin {
                id: "alpha",
                tab_action_id: "like_post",
                tab_key: "f",
                panel_key: Some("alpha_composer"),
                received_actions: Vec::new(),
                refreshed_tabs: Vec::new(),
                items: vec![
                    ("a1".to_string(), "Newest alpha body".to_string(), 400, Some(thumb_a)),
                    ("a2".to_string(), String::new(), 200, None),
                ],
            })
            .with_plugin(ScopedStreamPlugin {
                id: "beta",
                tab_action_id: "toggle_view",
                tab_key: "v",
                panel_key: None,
                received_actions: Vec::new(),
                refreshed_tabs: Vec::new(),
                items: vec![
                    ("b1".to_string(), "Middle beta match needle".to_string(), 300, Some(thumb_b)),
                    ("b2".to_string(), "Oldest beta body".to_string(), 100, None),
                ],
            });

        let (_sandbox, mut core) = ShellCore::sandboxed("scoped_kb_and_uf_parity", router);
        let _ = core.settle().await;
        let wid = core.frame().windows[0].id;

        // Open alpha tab, press 'a' (SharedKeybind open_composer) -> opens workspace panel "alpha_composer"
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: Some("https://alpha.example/feed".to_string()),
        });
        let alpha_tid = core.workspace().window(wid).and_then(|w| w.active_tab_id()).unwrap();
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("a", DomainKeyCode::KeyA),
            is_input_focused: false,
        });
        assert!(core.dockable_panels().values().any(|p| p.is_open));

        // Open beta tab (alpha_composer stays docked open over beta tab!)
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: ShellCommand::NewTab,
        });
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: Some("https://beta.example/feed".to_string()),
        });
        let beta_tid = core.workspace().window(wid).and_then(|w| w.active_tab_id()).unwrap();
        core.router_mut().plugin_mut::<ScopedStreamPlugin>("alpha").unwrap().received_actions.clear();
        core.router_mut().plugin_mut::<ScopedStreamPlugin>("beta").unwrap().received_actions.clear();

        // 1) Panel isolation: pressing 'f' (alpha's Tab keybind) on beta tab MUST NOT leak to alpha!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("f", DomainKeyCode::KeyF),
            is_input_focused: false,
        });
        assert!(
            core.router().plugin::<ScopedStreamPlugin>("alpha").unwrap().received_actions.is_empty(),
            "Tab-scoped 'f' from open-panel plugin alpha must NEVER fire on beta tab"
        );

        // 2) Panel("alpha_composer") 'Alt+m' and SharedKeybind AnyOpenPanel 'Ctrl+Enter' DO fire on alpha!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("m", DomainKeyCode::KeyM).with_alt(),
            is_input_focused: true,
        });
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter).with_ctrl(),
            is_input_focused: true,
        });
        assert_eq!(
            core.router().plugin::<ScopedStreamPlugin>("alpha").unwrap().received_actions,
            vec!["toggle_panel_mode".to_string(), "submit_composer".to_string()]
        );

        // 3) Active plugin Tab ('v') and SharedKeybind Tab ('j') fire on beta, and single rebind propagates!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("v", DomainKeyCode::KeyV),
            is_input_focused: false,
        });
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        core.settings_mut().set_stream_keybind("stream_next", "m");
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("m", DomainKeyCode::KeyM),
            is_input_focused: false,
        });
        assert_eq!(
            core.router().plugin::<ScopedStreamPlugin>("beta").unwrap().received_actions,
            vec!["toggle_view".to_string(), "stream_next".to_string(), "stream_next".to_string()]
        );
        core.settings_mut().reset_all_stream_keybinds();

        // Close panel & move alpha_tid + beta_tid into a UnifiedFeed container!
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: ShellCommand::CloseOverlay,
        });
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: ShellCommand::NewContainer,
        });
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: ShellCommand::CloseOverlay, // cancel inline rename
        });
        let cid = core.workspace().window(wid).and_then(|w| w.active_tab_id()).unwrap();
        for tid in [alpha_tid, beta_tid] {
            let _ = core.dispatch(ShellAction::MoveSubtree {
                tab_id: tid,
                target_window: wid,
                pos: scry_core::SubtreeDropPos::Into(cid),
            });
        }
        let _ = core.dispatch(ShellAction::SetContainerViewMode {
            container_id: cid,
            mode: ContainerViewMode::UnifiedFeed,
        });
        let _ = core.dispatch(ShellAction::SelectTab {
            window_id: Some(wid),
            tab_id: cid,
        });

        // Sorted newest-first items: [0: a1 (400, thumb), 1: b1 (300, thumb, "needle"), 2: a2 (200, empty body), 3: b2 (100)]
        // Step 'j' twice -> idx 2, set scroll_y = 340.0, viewport_height = 500.0
        for _ in 0..2 {
            let _ = core.dispatch(ShellAction::KeyPressed {
                window_id: Some(wid),
                input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
                is_input_focused: false,
            });
        }
        assert_eq!(core.unified_feed_stream(cid).map(|s| s.focused_idx), Some(2));
        {
            let uf = core.unified_feed_stream_mut(cid, false);
            uf.scroll_y = 340.0;
            uf.viewport_height = 500.0;
        }

        // Single-stroke 'g' -> jumps to top (idx 0) and records idx 2 @ 340.0 in StreamJumpList!
        let fx_top = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("g", DomainKeyCode::KeyG),
            is_input_focused: false,
        });
        assert_eq!(core.unified_feed_stream(cid).map(|s| s.focused_idx), Some(0));
        assert!(fx_top.unified_feed_scroll_ops.iter().any(|(_, op)| matches!(op, ScrollOp::SnapTop)));
        core.unified_feed_stream_mut(cid, false).scroll_y = 15.0;

        // Ctrl+o -> jumps back to idx 2 @ 340.0; Ctrl+i -> jumps forward to idx 0 @ 15.0!
        let fx_jb = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
            is_input_focused: false,
        });
        assert_eq!(core.unified_feed_stream(cid).map(|s| (s.focused_idx, s.scroll_y)), Some((2, 340.0)));
        assert!(fx_jb.unified_feed_scroll_ops.iter().any(|(_, op)| matches!(op, ScrollOp::ScrollToY(y) if (*y - 340.0).abs() < 0.01)));

        let fx_jf = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("i", DomainKeyCode::KeyI).with_ctrl(),
            is_input_focused: false,
        });
        assert_eq!(core.unified_feed_stream(cid).map(|s| (s.focused_idx, s.scroll_y)), Some((0, 15.0)));
        assert!(fx_jf.unified_feed_scroll_ops.iter().any(|(_, op)| matches!(op, ScrollOp::ScrollToY(y) if (*y - 15.0).abs() < 0.01)));

        // MouseNav Back & Forward parity on UnifiedFeed!
        let _ = core.dispatch(ShellAction::MouseNav { window_id: Some(wid), forward: false });
        assert_eq!(core.unified_feed_stream(cid).map(|s| (s.focused_idx, s.scroll_y)), Some((2, 340.0)));
        let _ = core.dispatch(ShellAction::MouseNav { window_id: Some(wid), forward: true });
        assert_eq!(core.unified_feed_stream(cid).map(|s| (s.focused_idx, s.scroll_y)), Some((0, 15.0)));

        // Search jump records prior position in StreamJumpList too!
        let _ = core.dispatch(ShellAction::SearchQueryChanged {
            window_id: wid,
            query: "needle".to_string(),
        });
        let _ = core.dispatch(ShellAction::SearchStep {
            window_id: Some(wid),
            forward: true,
        });
        assert_eq!(core.unified_feed_stream(cid).map(|s| s.focused_idx), Some(1));
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("o", DomainKeyCode::KeyO).with_ctrl(),
            is_input_focused: false,
        });
        assert_eq!(core.unified_feed_stream(cid).map(|s| s.focused_idx), Some(0));

        // 't' & 'b' -> AlignEdge(true / false), ArrowDown/Up -> ScrollBy(+-80), Ctrl+d/u -> ScrollBy(+-400)
        let fx_align_t = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("t", DomainKeyCode::KeyT),
            is_input_focused: false,
        });
        assert!(fx_align_t.unified_feed_scroll_ops.iter().any(|(_, op)| matches!(
            op,
            ScrollOp::AlignItem { mode: ScrollAlignMode::AlignEdge { align_top: true }, .. }
        )));
        let fx_align_b = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("b", DomainKeyCode::KeyB),
            is_input_focused: false,
        });
        assert!(fx_align_b.unified_feed_scroll_ops.iter().any(|(_, op)| matches!(
            op,
            ScrollOp::AlignItem { mode: ScrollAlignMode::AlignEdge { align_top: false }, .. }
        )));
        let fx_down = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::named(DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown),
            is_input_focused: false,
        });
        assert!(fx_down.unified_feed_scroll_ops.iter().any(|(_, op)| matches!(op, ScrollOp::ScrollBy(dy) if (*dy - 80.0).abs() < 0.01)));
        let fx_pgdn = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("d", DomainKeyCode::KeyD).with_ctrl(),
            is_input_focused: false,
        });
        assert!(fx_pgdn.unified_feed_scroll_ops.iter().any(|(_, op)| matches!(op, ScrollOp::ScrollBy(dy) if (*dy - 400.0).abs() < 0.01)));

        // 'e' toggles inline media on idx 0; 'E' expands ALL media items (idx 0 & idx 1), then second 'E' collapses all!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("e", DomainKeyCode::KeyE),
            is_input_focused: false,
        });
        assert_eq!(core.unified_feed_stream(cid).unwrap().expanded_media.len(), 1);
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("E", DomainKeyCode::KeyE).with_shift(),
            is_input_focused: false,
        });
        assert_eq!(core.unified_feed_stream(cid).unwrap().expanded_media.len(), 2);
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("E", DomainKeyCode::KeyE).with_shift(),
            is_input_focused: false,
        });
        assert!(core.unified_feed_stream(cid).unwrap().expanded_media.is_empty());

        // 'r' refreshes child tabs of the container!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("r", DomainKeyCode::KeyR),
            is_input_focused: false,
        });
        assert_eq!(core.router().plugin::<ScopedStreamPlugin>("alpha").unwrap().refreshed_tabs, vec![alpha_tid]);
        assert_eq!(core.router().plugin::<ScopedStreamPlugin>("beta").unwrap().refreshed_tabs, vec![beta_tid]);

        // 'y' copies focused FeedItem body_summary ("Newest alpha body"), or target_url when body is empty (idx 2: "a2")!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("y", DomainKeyCode::KeyY),
            is_input_focused: false,
        });
        assert_eq!(core.sandbox_clipboard(), Some(&ClipboardPayload::Text("Newest alpha body".to_string())));

        for _ in 0..2 {
            let _ = core.dispatch(ShellAction::KeyPressed {
                window_id: Some(wid),
                input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
                is_input_focused: false,
            });
        }
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("y", DomainKeyCode::KeyY),
            is_input_focused: false,
        });
        assert_eq!(core.sandbox_clipboard(), Some(&ClipboardPayload::Text("https://external.example/a2".to_string())));

        // 'w' opens focused FeedItem URL in external browser (ForceExternal)!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("w", DomainKeyCode::KeyW),
            is_input_focused: false,
        });
        assert_eq!(core.recorded_external_urls(), &["https://external.example/a2".to_string()]);
    }

    #[test]
    fn test_scry_system_routes_plugin_id_and_default_tracing_filter() {
        assert_eq!(SYSTEM_PLUGIN_ID, "__scry__");

        let root_settings = PluginRoute::settings(None);
        assert_eq!(root_settings.plugin_id, "__scry__");
        assert_eq!(root_settings.uri, "scry://settings");
        assert!(root_settings.is_settings());
        assert_eq!(root_settings.settings_section(), Some("appearance"));

        let privacy_settings = PluginRoute::settings(Some("privacy"));
        assert_eq!(privacy_settings.uri, "scry://settings/privacy");
        assert_eq!(privacy_settings.settings_section(), Some("privacy"));

        let parsed_root = RuntimeRouter::parse_system_settings_url("scry://settings")
            .expect("scry://settings must parse");
        assert_eq!(parsed_root.uri, "scry://settings");
        let parsed_sec = RuntimeRouter::parse_system_settings_url("scry://settings/keybindings")
            .expect("scry://settings/keybindings must parse");
        assert_eq!(parsed_sec.uri, "scry://settings/keybindings");
        assert_eq!(parsed_sec.settings_section(), Some("keybindings"));

        // Non-scry custom scheme must not be accepted as a legacy alias
        assert!(RuntimeRouter::parse_system_settings_url("legacy://settings").is_none());

        let unclaimed = PluginRoute::unclaimed("https://unclaimed.example/page");
        assert_eq!(unclaimed.plugin_id, "__scry__");
        assert_eq!(unclaimed.unclaimed_url(), Some("https://unclaimed.example/page"));

        let profile = ShellProfile::multi_plugin("scry", "scry").with_toolkit_id("iced");
        let filter = default_tracing_filter(&profile);
        assert_eq!(
            filter,
            "warn,scry=info,scry_core=info,scry_runtime=info,scry_iced=info,scry_plugin_chan=info,scry_plugin_notes=info,scry_plugin_x=info,scry_plugin_reddit=info,scry_plugin_rss=info"
        );
    }

    #[test]
    fn test_standalone_launcher_router_help_and_settings_chrome() {
        use scry_core::PluginCliSubcommand;

        const DEMO_SUBS: &[PluginCliSubcommand] = &[PluginCliSubcommand {
            name: "sync",
            args_synopsis: "[--full]",
            summary: "Synchronize demo store",
        }];

        #[derive(Default)]
        struct StandaloneDemoPlugin;

        impl PluginCore for StandaloneDemoPlugin {
            type Route = SampleRoute;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                "demo"
            }

            fn name(&self) -> &'static str {
                "Demo"
            }

            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("demo://{}/{}", route.board, route.thread_id)),
                    default_title: format!("Demo {}", route.thread_id),
                    icon: "🧪".to_string(),
                    display_type: "Demo".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                _input: &str,
                _active_route: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(scry_core::NavAction<Self::Route>, PluginTask<Self::Message>)> {
                None
            }

            fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
                DEMO_SUBS
            }

            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                PluginOutcome::none()
            }
        }

        let sandbox = TestSandbox::new("scry_runtime_standalone_launcher");
        let profile = ShellProfile::standalone("scry-demo", "scry Demo")
            .with_url_placeholder("Open demo URL...")
            .with_profile_dir(sandbox.path())
            .with_ipc_enabled(false);

        let router = RuntimeRouter::standalone(StandaloneDemoPlugin);
        let help = router
            .dispatch_headless_cli_args(profile.clone(), &["--help".to_string()])
            .expect("standalone --help")
            .expect("help text");
        assert!(help.contains("scry-demo [OPTIONS] [URL...]"));
        assert!(help.contains("scry-demo sync [--full]"));
        assert!(!help.contains("scry-demo demo sync"));

        for flag in ["--version", "-V"] {
            let ver = router
                .dispatch_headless_cli_args(profile.clone(), &[flag.to_string()])
                .expect("standalone --version")
                .expect("version text");
            assert_eq!(ver, format!("scry-demo {}\n", env!("CARGO_PKG_VERSION")));
        }

        let summaries = router.settings_summaries(&scry_core::ShellSettings::default(), true);
        let sections = ordered_settings_sections(true, &summaries);
        assert!(
            !sections.iter().any(|id| id == "plugins"),
            "Standalone single-plugin settings must omit multi-plugin 'plugins' toggle section: {sections:?}"
        );

        let fn_ptr: fn(ShellProfile, fn() -> StandaloneDemoPlugin) =
            RuntimeRouter::run_headless_standalone;
        let _ = fn_ptr;
        let tk_ptr: fn(bool, bool) -> Option<&'static str> = resolve_process_launch_toolkit;
        let _ = tk_ptr;

        // Verify TestSandbox::isolate_command creates all 7 isolated directories and binds all 7 OS env vars
        let cmd_sandbox = TestSandbox::new("scry_runtime_isolate_cmd");
        let mut isolated_cmd = std::process::Command::new("echo");
        cmd_sandbox.isolate_command(&mut isolated_cmd);
        let envs: std::collections::HashMap<String, std::path::PathBuf> = isolated_cmd
            .get_envs()
            .filter_map(|(k, v)| {
                Some((
                    k.to_str()?.to_string(),
                    std::path::PathBuf::from(v?),
                ))
            })
            .collect();
        for (subdir, env_var) in [
            ("home", "HOME"),
            ("xdg-config", "XDG_CONFIG_HOME"),
            ("xdg-data", "XDG_DATA_HOME"),
            ("xdg-cache", "XDG_CACHE_HOME"),
            ("xdg-runtime", "XDG_RUNTIME_DIR"),
            ("appdata", "APPDATA"),
            ("localappdata", "LOCALAPPDATA"),
        ] {
            let expected_dir = cmd_sandbox.root().join(subdir);
            assert!(
                expected_dir.is_dir(),
                "isolate_command must create directory {}",
                expected_dir.display()
            );
            assert_eq!(
                envs.get(env_var),
                Some(&expected_dir),
                "isolate_command must set {env_var} to {}",
                expected_dir.display()
            );
        }

        // Verify `launch_standalone!` macro compiles cleanly in headless context without executing process::exit
        if false {
            crate::launch_standalone!(profile, || StandaloneDemoPlugin);
        }
    }

    #[tokio::test]
    async fn test_shell_core_unified_screenshot_orchestration_archive_routing_private_safety_and_chan_migration() {
        use scry_core::{
            ContainerViewMode, CustomColors, DomainKeyCode, FeedItem, KeyPressInput, NavAction,
            ScreenshotCaptureScope, ScreenshotFilenameContext, ScreenshotStorageMode, ShellCommand,
            ShellTabKind, TabId, TabModifyOp, TestSandbox,
        };
        use std::sync::Arc;

        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        enum ShotPluginRoute {
            ArchivedThread(u64),
            UnarchivedTimeline,
        }

        #[derive(Debug, Clone)]
        struct ShotPluginMsg;

        #[derive(Default)]
        struct ShotPlugin {
            archive_root: std::path::PathBuf,
        }

        impl PluginCore for ShotPlugin {
            type Route = ShotPluginRoute;
            type Settings = ();
            type Message = ShotPluginMsg;
            type TabState = ();

            fn id(&self) -> &'static str {
                "shotdemo"
            }
            fn name(&self) -> &'static str {
                "Shot Demo"
            }
            fn supports_shared_stream_keybinds(&self) -> bool {
                true
            }
            fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
                match route {
                    ShotPluginRoute::ArchivedThread(no) => PluginRouteMeta {
                        canonical_uri: Some(format!("shot://thread/{no}")),
                        default_title: format!("Thread #{no}"),
                        icon: String::new(),
                        display_type: String::new(),
                    },
                    ShotPluginRoute::UnarchivedTimeline => PluginRouteMeta {
                        canonical_uri: Some("shot://timeline".to_string()),
                        default_title: "Timeline".to_string(),
                        icon: String::new(),
                        display_type: String::new(),
                    },
                }
            }
            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                if let Some(rest) = input.strip_prefix("shot://thread/")
                    && let Ok(no) = rest.parse::<u64>()
                {
                    return Some((
                        NavAction::OpenNew {
                            route: ShotPluginRoute::ArchivedThread(no),
                            title: format!("Thread #{no}"),
                        },
                        PluginTask::none(),
                    ));
                }
                if input == "shot://timeline" {
                    return Some((
                        NavAction::OpenNew {
                            route: ShotPluginRoute::UnarchivedTimeline,
                            title: "Timeline".to_string(),
                        },
                        PluginTask::none(),
                    ));
                }
                None
            }
            fn update(
                &mut self,
                _ctx: PluginUpdateContext,
                _state: PluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> PluginOutcome<Self::Route, Self::Message> {
                PluginOutcome::none()
            }
            fn feed_items(
                &self,
                tab_id: TabId,
                route: &Self::Route,
                _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Vec<FeedItem> {
                match route {
                    ShotPluginRoute::ArchivedThread(no) => vec![
                        FeedItem {
                            plugin_id: "shotdemo".to_string(),
                            plugin_badge: "SD".to_string(),
                            source_tab_id: tab_id,
                            source_label: format!("#{no}"),
                            id: format!("{no}_1"),
                            author: Some("alice".to_string()),
                            title: Some("First item".to_string()),
                            body_summary: "Hello from item 1".to_string(),
                            timestamp_unix: 1_750_000_100,
                            timestamp_display: "now".to_string(),
                            target_url: format!("shot://thread/{no}"),
                            ..FeedItem::default()
                        },
                        FeedItem {
                            plugin_id: "shotdemo".to_string(),
                            plugin_badge: "SD".to_string(),
                            source_tab_id: tab_id,
                            source_label: format!("#{no}"),
                            id: format!("{no}_2"),
                            author: Some("bob".to_string()),
                            title: Some("Second item".to_string()),
                            body_summary: "Hello from item 2".to_string(),
                            timestamp_unix: 1_750_000_200,
                            timestamp_display: "now".to_string(),
                            target_url: format!("shot://thread/{no}"),
                            ..FeedItem::default()
                        },
                    ],
                    ShotPluginRoute::UnarchivedTimeline => Vec::new(),
                }
            }
            fn archive_screenshot_dir(
                &self,
                _tab_id: TabId,
                route: &Self::Route,
                snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
            ) -> Option<std::path::PathBuf> {
                if snap.topology.active_tab.is_some_and(|tid| snap.is_tab_private(tid)) {
                    return None;
                }
                match route {
                    ShotPluginRoute::ArchivedThread(no) => Some(
                        self.archive_root
                            .join(format!("thread_{no}"))
                            .join("screenshots"),
                    ),
                    ShotPluginRoute::UnarchivedTimeline => None,
                }
            }
            fn prepare_screenshot(
                &mut self,
                _ctx: PluginUpdateContext,
                state: PluginStateRef<'_, Self::Route, Self::TabState>,
                tab_id: TabId,
                scope: ScreenshotCaptureScope,
                _render_width_override: Option<u32>,
                _effective_theme: CustomColors,
            ) -> Result<PreparedStreamScreenshot, String> {
                let is_private = state.is_tab_private(tab_id);
                let route = state
                    .topology
                    .route(tab_id)
                    .cloned()
                    .ok_or_else(|| "Route missing".to_string())?;
                let archive_dir = if is_private {
                    None
                } else {
                    self.archive_screenshot_dir(tab_id, &route, state.as_snapshot())
                };
                let (stream_str, ids) = match route {
                    ShotPluginRoute::ArchivedThread(no) => (no.to_string(), vec![no]),
                    ShotPluginRoute::UnarchivedTimeline => ("timeline".to_string(), vec![9001]),
                };
                Ok(PreparedStreamScreenshot {
                    plugin_id: "shotdemo".to_string(),
                    tab_id,
                    is_private,
                    metadata: ScreenshotFilenameContext {
                        plugin: "shotdemo".to_string(),
                        site: "demo".to_string(),
                        collection: "tech".to_string(),
                        stream: stream_str,
                        author: "alice".to_string(),
                        title: "Demo Stream".to_string(),
                        mode: "all".to_string(),
                        scope,
                        item_ids: ids,
                        is_container: false,
                    },
                    preformatted_filename: None,
                    archive_screenshots_dir: archive_dir,
                    payload: Box::new(42u32),
                })
            }
        }

        // 1. Automatic one-time migration from legacy `plugins/chan.json` on `SettingsController::load`
        let sandbox = TestSandbox::new("runtime_unified_screenshot_seam");
        let plugins_cfg_dir = sandbox.root().join("config").join("plugins");
        std::fs::create_dir_all(&plugins_cfg_dir).expect("create plugins cfg dir");
        let fallback_shots_dir = sandbox.root().join("global_screenshots");
        let archive_root = sandbox.root().join("plugin_archives");
        let legacy_chan_json = serde_json::json!({
            "screenshot_save_to_archive": true,
            "screenshot_copy_to_clipboard": true,
            "screenshots_directory": fallback_shots_dir.to_string_lossy(),
            "screenshot_storage_mode": "relative_to_data",
            "screenshot_filename_config": {
                "thread_template": "{plugin}-{collection}-{stream}-{target}",
                "container_template": "{plugin}-uf-{title}-{target}",
                "target_single_post": "p{post}",
                "target_selected_posts": "sel-{first}-{last}-{count}",
                "target_full_stream": "mode-{mode}"
            }
        });
        std::fs::write(
            plugins_cfg_dir.join("chan.json"),
            serde_json::to_string_pretty(&legacy_chan_json).expect("json"),
        )
        .expect("write legacy chan.json");

        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
        let router = RuntimeRouter::new().with_plugin(ShotPlugin {
            archive_root: archive_root.clone(),
        });
        let (mut core, _) = ShellCore::boot(
            ShellBoot::new(profile, router).with_capabilities(HostCapabilities::desktop()),
        );

        assert_eq!(
            core.settings().shell_settings().screenshot_storage_mode,
            ScreenshotStorageMode::RelativeToArchive
        );
        assert_eq!(
            core.settings().effective_screenshots_directory(),
            fallback_shots_dir
        );
        // Global "screenshots" section and legacy "chan:screenshots" redirect both build cleanly
        let shots_spec = core.settings().global_section_spec("screenshots", core.router());
        assert!(!shots_spec.cards.is_empty());
        core.settings_mut().select_window_section("chan:screenshots");
        assert_eq!(core.settings().window_section(), "screenshots");

        // Helper simulating a frontend offscreen PNG renderer (`1x1` valid PNG)
        let fake_png_render = || -> RenderedScreenshot {
            let rgba = vec![12u8, 34, 56, 255];
            let img = image::RgbaImage::from_raw(1, 1, rgba.clone()).expect("1x1");
            let mut png_bytes = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
                .expect("encode png");
            RenderedScreenshot {
                width: 1,
                height: 1,
                rgba: Arc::new(rgba),
                png_bytes,
            }
        };

        let wid = core.workspace().focused_id().expect("wid");

        // 2. Archived plugin tab in RelativeToArchive saves into plugin's archive_screenshot_dir!
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: Some("shot://thread/555".to_string()),
        });
        let archived_tid = core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("archived tab");
        let fx_arch = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("P", DomainKeyCode::KeyP).with_shift(),
            is_input_focused: false,
        });
        assert_eq!(
            core.tab_screenshot_status(archived_tid),
            Some("Capturing screenshot...")
        );
        assert_eq!(fx_arch.screenshot_requests.len(), 1);
        for (_pid, req) in fx_arch.screenshot_requests {
            let rmsg = (req.on_complete)(Ok(fake_png_render()));
            let _ = core.dispatch(ShellAction::PluginMessage(rmsg));
        }
        let expected_arch_png = archive_root
            .join("thread_555")
            .join("screenshots")
            .join("shotdemo-tech-555-p555.png");
        assert!(
            expected_arch_png.is_file(),
            "Archived thread under RelativeToArchive must save inside plugin archive folder: {}",
            expected_arch_png.display()
        );
        assert!(
            core.tab_screenshot_status(archived_tid)
                .unwrap_or_default()
                .contains("Saved & Copied")
        );

        // 3. Unarchived timeline tab in RelativeToArchive falls back cleanly to global screenshots_directory!
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: ShellCommand::NewTab,
        });
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: Some("shot://timeline".to_string()),
        });
        let _unarchived_tid = core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("unarchived tab");
        let fx_unarch = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("P", DomainKeyCode::KeyP).with_shift(),
            is_input_focused: false,
        });
        assert_eq!(fx_unarch.screenshot_requests.len(), 1);
        for (_pid, req) in fx_unarch.screenshot_requests {
            let rmsg = (req.on_complete)(Ok(fake_png_render()));
            let _ = core.dispatch(ShellAction::PluginMessage(rmsg));
        }
        let expected_fallback_png = fallback_shots_dir.join("shotdemo-tech-timeline-p9001.png");
        assert!(
            expected_fallback_png.is_file(),
            "Unarchived stream under RelativeToArchive must fall back to global screenshots_directory: {}",
            expected_fallback_png.display()
        );

        // 4. UnifiedFeed selection (`Alt+s`, `Alt+Shift+v`, `Ctrl+Alt+s`) & screenshot fallback to global dir
        let _ = core.dispatch(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::AddContainer {
                parent_id: None,
                title: "My Feed".to_string(),
                select: true,
            },
        });
        let uf_cid = core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("uf container");
        let _ = core.dispatch(ShellAction::SetContainerViewMode {
            container_id: uf_cid,
            mode: ContainerViewMode::UnifiedFeed,
        });
        let shell_cfg = core.settings().shell_settings().clone();
        let (nav, _) = core
            .router_mut()
            .parse_url("shot://thread/777", None, false, &shell_cfg, false)
            .expect("parse");
        let NavAction::OpenNew { route: child_route, .. } = nav else {
            panic!("expected OpenNew");
        };
        let _ = core.dispatch(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::AddTab {
                parent_id: Some(uf_cid),
                title: "Child #777".to_string(),
                kind: ShellTabKind::View(child_route),
                force_private: false,
                select: false,
            },
        });
        // Mark item 0 with Alt+s, toggle SelectedOnly with Alt+Shift+v, screenshot with S
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
            is_input_focused: false,
        });
        assert_eq!(
            core.unified_feed_stream(uf_cid).map(|s| s.selected_count()),
            Some(1)
        );
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("v", DomainKeyCode::KeyV)
                .with_alt()
                .with_shift(),
            is_input_focused: false,
        });
        assert_eq!(
            core.unified_feed_stream(uf_cid).map(|s| s.is_selected_only()),
            Some(true)
        );
        let fx_uf = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("P", DomainKeyCode::KeyP).with_shift(),
            is_input_focused: false,
        });
        assert_eq!(fx_uf.screenshot_requests.len(), 1);
        assert_eq!(fx_uf.screenshot_requests[0].0, UNIFIED_FEED_SCREENSHOT_PLUGIN_ID);
        for (_pid, req) in fx_uf.screenshot_requests {
            let rmsg = (req.on_complete)(Ok(fake_png_render()));
            let _ = core.dispatch(ShellAction::PluginMessage(rmsg));
        }
        // Clear selection with Ctrl+Alt+s -> resets selected_keys and selected_only!
        let _ = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("s", DomainKeyCode::KeyS)
                .with_ctrl()
                .with_alt(),
            is_input_focused: false,
        });
        assert_eq!(
            core.unified_feed_stream(uf_cid).map(|s| s.selected_count()),
            Some(0)
        );
        assert_eq!(
            core.unified_feed_stream(uf_cid).map(|s| s.is_selected_only()),
            Some(false)
        );

        // 5. PrivateTab safety:
        //    - `S` / `Ctrl+Shift+s` NEVER auto-write to disk (clipboard-only while open)
        //    - `Alt+Shift+s` (Save Screenshot As...) writes ONLY to explicit user-chosen path
        //    - `AllPrivateClosed` cancels in-flight private captures AND wipes private clipboard!
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: ShellCommand::NewPrivateTab,
        });
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: Some("shot://thread/999".to_string()),
        });
        let priv_tid = core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .expect("private tab");
        assert!(core.workspace().is_tab_private(priv_tid));

        let fx_priv_auto = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("P", DomainKeyCode::KeyP).with_shift(),
            is_input_focused: false,
        });
        assert_eq!(fx_priv_auto.screenshot_requests.len(), 1);
        for (_pid, req) in fx_priv_auto.screenshot_requests {
            let rmsg = (req.on_complete)(Ok(fake_png_render()));
            let fx_done = core.dispatch(ShellAction::PluginMessage(rmsg));
            assert!(
                matches!(
                    fx_done.clipboard_writes.first(),
                    Some(ClipboardPayload::RgbaImage { .. })
                ),
                "PrivateTab screenshot must still copy to clipboard while session is open"
            );
        }
        assert!(
            !archive_root.join("thread_999").exists()
                && !fallback_shots_dir
                    .join("shotdemo-tech-999-p999.png")
                    .exists(),
            "PrivateTab auto-screenshot must NEVER write files to disk"
        );
        assert_eq!(
            core.tab_screenshot_status(priv_tid),
            Some("Copied to clipboard")
        );

        // Explicit Save Screenshot As (`Alt+Shift+p`) in PrivateTab saves ONLY to staged path
        let explicit_priv_dest = sandbox.root().join("user_chosen_private_save.png");
        core.stage_next_save_screenshot_path(Some(explicit_priv_dest.clone()));
        let fx_priv_save_as = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("p", DomainKeyCode::KeyP)
                .with_alt()
                .with_shift(),
            is_input_focused: false,
        });
        assert_eq!(fx_priv_save_as.screenshot_requests.len(), 1);
        for (_pid, req) in fx_priv_save_as.screenshot_requests {
            let rmsg = (req.on_complete)(Ok(fake_png_render()));
            let _ = core.dispatch(ShellAction::PluginMessage(rmsg));
        }
        assert!(
            explicit_priv_dest.is_file(),
            "Explicit Save Screenshot As in PrivateTab must write to the user-chosen path"
        );

        // Start another PrivateTab screenshot, then close the last PrivateTab (`AllPrivateClosed`) BEFORE it finishes!
        let fx_priv_inflight = core.dispatch(ShellAction::KeyPressed {
            window_id: Some(wid),
            input: KeyPressInput::char("p", DomainKeyCode::KeyP)
                .with_ctrl()
                .with_shift(),
            is_input_focused: false,
        });
        assert_eq!(fx_priv_inflight.screenshot_requests.len(), 1);
        let fx_close_priv = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: ShellCommand::CloseActiveTab,
        });
        assert!(
            fx_close_priv.clear_private_clipboard,
            "AllPrivateClosed must signal hosts to clear private screenshot clipboard bytes"
        );
        for (_pid, req) in fx_priv_inflight.screenshot_requests {
            let rmsg = (req.on_complete)(Ok(fake_png_render()));
            let fx_late = core.dispatch(ShellAction::PluginMessage(rmsg));
            assert!(
                fx_late.clipboard_writes.is_empty(),
                "Late in-flight private screenshot after AllPrivateClosed must be cancelled by epoch"
            );
        }
    }
}
