//! Toolkit-independent shell orchestration runtime for `scry` browser shells.
//!
//! Re-exports [`scry_plugin_sdk`] so host shells (`scry-iced`, `scry-egui`) and root launchers
//! retain a single import surface, while site plugins depend directly on `scry-plugin-sdk` so
//! edits to `ShellCore`, `RuntimeRouter`, or `SettingsController` never recompile site plugins.

pub mod agent_bridge;
mod agent_queries;
pub mod chrome_models;
pub mod host_effects;
pub mod ipc;
pub mod router;
pub mod settings_controller;
pub mod shell_core;
pub mod system_tray;
pub mod unified_feed_spec;

pub use scry_plugin_sdk::{
    agent_dto, archive_settings_ui, card_layout_settings_ui, cli_screenshot, cookies,
    document_store, http, math, media, media_hydration, media_requests, player, plugin,
    plugin_policies, profile, rate_limiter, rolling_cache, route, settings_spec,
    shell_settings_msg, sqlite, stream_nav, text_matcher, timestamp, verified_io, workspace,
};
pub use scry_plugin_sdk::*;

pub use agent_bridge::{
    IpcRpcRequest, IpcRpcResponse, execute_agent_cli_subcommand, mcp_tool_definitions,
    open_urls_in_live_gui, query_live_gui_tabs, run_mcp_stdio_server,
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
pub use host_effects::{
    HostEffectAdapter, HostEffectExecutor, HostEffectPolicyInput, RuntimeEffectBatch,
    ScreenshotRenderJob, evict_closed_tab_private_media, settings_picker_dialog_spec,
    settings_picker_followup_action,
};
pub use ipc::{
    IpcIncoming, IpcListener, IpcRpcReplySender, bind_ipc_listener, bind_ipc_listener_for_profile,
    peek_cli_toolkit, resolve_launch_toolkit, resolve_process_launch_toolkit,
    send_external_open_if_running, send_ipc_rpc_discover, send_ipc_rpc_on_socket,
    strip_no_ipc_args, strip_toolkit_args, try_forward_for_profile,
    try_send_urls_to_running_instance, windows_pipe_name_for_socket_path,
};
pub use router::{
    CliDispatchHost, DynPluginMessage, NO_UI_FRONTEND_ERROR, ReconciledPluginStep,
    RouterHeaderAction, RouterMessage, RuntimeCliOutcome, RuntimeRouter, collect_view_descendants,
    decode_plugin_event, format_runtime_shell_help, resolve_and_dispatch_cli,
};
pub use settings_controller::{
    ALL_PLUGINS_COOKIE_SCOPE, ActiveKeybindRecording, DEFAULT_KEYBIND_RECORD_TIMEOUT,
    ExternalLaunchRecord, PendingSettingsReset, PluginSettingsSummary, ProfilePathKind,
    SettingsAsyncFuture, SettingsBackupStatus, SettingsController, SettingsEvent, SettingsOutcome,
    SettingsPickerKind, SettingsPluginHost, SettingsSearchAction, SettingsSearchGroup,
    SettingsSearchResults, SettingsSearchState, UNIFIED_FEED_KEYBIND_SCOPE,
    normalize_settings_section_id, ordered_search_sections, ordered_settings_sections,
    settings_section_display_title,
};
pub use shell_core::{
    ActiveModal, ActiveSurface, ArchiveExplorerAction, ArchiveExplorerState, ArchivePluginEntry,
    ContextSidebarViewModel, ContextSidebarWindowState, DEFAULT_SIDEBAR_WIDTH, DesktopNotificationRecord, HostCapabilities, HostEffects,
    KeybindCheatSheetAction, KeybindCheatSheetEntry, KeybindCheatSheetGroup,
    KeybindCheatSheetPluginSource, KeybindCheatSheetSectionKind, KeybindCheatSheetState,
    LightboxRect, LightboxStatus, LightboxStatusTone, LogicalPanelId, LogicalPanelState,
    LogicalPanelUiAction, MAX_SIDEBAR_WIDTH, MIN_CONTENT_HEIGHT, MIN_CONTENT_WIDTH,
    MIN_SIDEBAR_WIDTH, MediaLightboxAction, MediaLightboxState, MediaLightboxZoom,
    OpenTabsSearchAction, OpenTabsSearchState, PanelBounds, PanelFrame, PendingArchiveDelete,
    QuickSwitcherAction, QuickSwitcherState, RuntimeWindowChrome, SettingsWindowFrame,
    ShellAction, ShellAsyncFuture, ShellBoot, ShellCore, ShellFocusRequest, ShellFrame,
    TrayHideStrategy, ViewLifecycleStep, WindowFrame, apply_plugin_outcome_core_mutations,
    apply_settings_tab_section_update, archive_entry_display_title,
    balance_keybind_groups_into_columns, build_keybind_cheat_sheet_groups, fit_contained_rect,
    format_archive_entry_metadata, format_archive_entry_scope, resolve_container_view_mode,
    resolve_target_window,
};
pub use system_tray::{
    SystemTrayEvent, SystemTrayHandle, SystemTraySnapshot, TrayWakeCallback, is_wayland_display,
    rgba_to_sni_argb32, toggle_visibility_menu_label,
};
pub use unified_feed_spec::{
    UnifiedFeedCardAction, UnifiedFeedMediaClickAction, UnifiedFeedMediaKind,
    UnifiedFeedStreamCardCtx, format_unified_feed_source_badge, project_unified_feed_card_spec,
    project_unified_feed_card_spec_with_mode, project_unified_feed_screenshot_job,
    project_unified_feed_stream_card, project_unified_feed_stream_card_live,
    resolve_feed_media_click_action, resolve_feed_quoted_card_url, unified_feed_active_tile,
    unified_feed_attachment_media_kind, unified_feed_est_inner_width,
    unified_feed_grid_page_start, unified_feed_header_text, unified_feed_state_hash,
    unified_feed_stub_subject, unified_feed_sub_header_lines, unified_feed_tile_sub_key,
    unified_feed_timestamp_display,
};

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
        "scry=info,scry_core=info,scry_plugin_sdk=info,scry_runtime=info,scry_{toolkit_target}=info,scry_plugin_chan=info,scry_plugin_notes=info,scry_plugin_x=info,scry_plugin_reddit=info,scry_plugin_rss=info,scry_plugin_hn=info,scry_plugin_forum=info"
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
