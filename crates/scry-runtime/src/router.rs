//! Toolkit-free `RuntimeRouter` hosting type-erased [`PluginCore`] instances, `PluginTabStore`
//! lifecycles, priority/enable/disable URL claiming, `FeedItem` aggregation, declarative
//! `SettingsSectionSpec` inspection, `SettingsPluginHost` bundle persistence, and headless dispatch.

use std::any::Any;
use std::sync::Arc;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::Path;

use scry_core::{
    CompiledKeybinds, CompiledPluginKeybinds, ExternalOpenRequest, FeedItem, KeyModifiers,
    KeybindCollision, NavAction, ParsedShellCli, PluginCliSubcommand, PluginKeybindSpec,
    PluginTabStore, ShellCommand, ShellSettings, ShellTabKind, Size2D, TabBadge, TabId, TabTree,
    WorkspaceEffects, format_shell_help, parse_shell_cli_args, strip_profile_dir_args,
    strip_proxy_args,
};

use crate::ipc::{strip_no_ipc_args, strip_toolkit_args};
use crate::media::MediaStore;
use crate::plugin::{
    ClipboardPayload, ClipboardReadData, ClipboardReadKind, OpenPanelInfo, PluginCore, PluginEvent,
    PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginSnapshot, PluginStateRef,
    PluginSubscriptions, PluginTask, PluginTopology, PluginUpdateContext, PreparedStreamScreenshot,
    RegisteredPluginTypes, RouteInPlaceUpdate, ScrollIntent, ScrollOp, SearchStatus,
    StreamScrollerKind,
};
use crate::profile::{PluginContext, ShellProfile, persist_file_atomic_nonblocking};
use crate::route::{PluginHeaderAction, PluginRoute, PluginSettingsSection, SYSTEM_PLUGIN_ID};
use crate::settings_controller::{PluginSettingsSummary, SettingsController, SettingsPluginHost};
use crate::settings_spec::SettingsSectionSpec;
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

/// Capability diagnostic returned when a zero-GUI build is invoked without a headless CLI subcommand.
pub const NO_UI_FRONTEND_ERROR: &str =
    "No UI frontend feature is enabled (compile with Cargo feature `iced`)";

/// Router capability interface shared by [`RuntimeRouter`] and UI frontend routers (`ViewRouter`)
/// so flag stripping (`--profile-dir`, `--no-ipc`), `--help` formatting, and plugin CLI subcommand
/// execution live in a single canonical implementation in `scry-runtime`.
pub trait CliDispatchHost {
    fn cli_subcommand_specs(&self) -> Vec<(&'static str, &'static [PluginCliSubcommand])>;
    fn claim_plugin_for_cli_url(
        &self,
        _profile: &ShellProfile,
        _url: &str,
        _shell_settings: &ShellSettings,
        _is_standalone: bool,
        _explicit_config: Option<&std::path::Path>,
    ) -> Option<&'static str> {
        None
    }
    fn execute_shell_cli(
        &self,
        _profile: &ShellProfile,
        _shell_settings: &ShellSettings,
        _subcommand: &str,
        _args: &[String],
    ) -> Result<(), i32> {
        Err(1)
    }
    fn execute_plugin_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32>;

    fn keybind_plugin_sources(
        &self,
        _shell_settings: &ShellSettings,
        _is_standalone: bool,
    ) -> Vec<crate::KeybindCheatSheetPluginSource> {
        Vec::new()
    }
}

/// Outcome of [`resolve_and_dispatch_cli`] shared across GUI shells and headless builds.
#[derive(Debug, Clone)]
pub enum RuntimeCliOutcome {
    Help(String),
    SubcommandExecuted,
    KeybindsExportPng {
        profile: Box<ShellProfile>,
        output_path: std::path::PathBuf,
        width: u32,
        plugin_filter: Option<String>,
        show_all_plugins: bool,
        theme_override: Option<String>,
    },
    GuiLaunch {
        profile: Box<ShellProfile>,
        request: ExternalOpenRequest,
        cli_proxy_override: Option<scry_core::ProxyPolicy>,
    },
}

/// Formats full CLI help text including runtime IPC flags (`--no-ipc`).
pub fn format_runtime_shell_help<H: CliDispatchHost + ?Sized>(
    host: &H,
    profile: &ShellProfile,
) -> String {
    let specs = host.cli_subcommand_specs();
    let base = format_shell_help(
        &profile.app_id,
        &profile.app_name,
        profile.is_standalone,
        &specs,
    );
    let mut out = base.replacen(
        "    --profile-dir <DIR>",
        "    --toolkit <iced|egui>     Select UI frontend toolkit at launch\n    --no-ipc                  Disable single-instance IPC socket forwarding and binding\n    --proxy <URL|direct|system>  Override global network proxy for this process\n    --profile-dir <DIR>",
        1,
    );
    out.push_str(&format!(
        "\nARCHIVE EXPORT:\n    {} export <URL> [--format markdown|json] [--output <PATH>]  Export a thread/post as Markdown or JSON\n",
        profile.app_id
    ));
    out.push_str(&format!(
        "\nKEYBINDS CHEAT SHEET:\n    {} keybinds [--png [PATH]] [--all] [--plugin <ID>] [--width <PX>] [--theme <PRESET>]\n",
        profile.app_id
    ));
    out
}

fn extract_first_positional_cli_arg(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            return args.get(i + 1).map(String::as_str);
        }
        if matches!(
            a,
            "-o" | "--output"
                | "--posts"
                | "--width"
                | "--mode"
                | "-d"
                | "--directory"
                | "-c"
                | "--config"
                | "--site"
                | "--api-base"
        ) {
            i += 2;
            continue;
        }
        if a.starts_with('-') {
            i += 1;
            continue;
        }
        return Some(a);
    }
    None
}

fn extract_explicit_cli_config_arg(args: &[String]) -> Option<std::path::PathBuf> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            break;
        }
        if matches!(a, "-c" | "--config") {
            return args.get(i + 1).map(std::path::PathBuf::from);
        }
        if let Some(val) = a.strip_prefix("--config=") {
            return Some(std::path::PathBuf::from(val));
        }
        i += 1;
    }
    None
}

/// Shared CLI argument resolver and subcommand dispatcher used by both `BrowserShell::run` and
/// `RuntimeRouter::run_headless`.
pub fn resolve_and_dispatch_cli<H: CliDispatchHost + ?Sized>(
    host: &H,
    mut profile: ShellProfile,
    raw_args: &[String],
) -> Result<RuntimeCliOutcome, (i32, String)> {
    let (no_ipc, after_no_ipc) = strip_no_ipc_args(raw_args);
    if no_ipc {
        profile = profile.with_ipc_enabled(false);
    }
    let (toolkit_opt, after_toolkit) = match strip_toolkit_args(&after_no_ipc) {
        Ok(pair) => pair,
        Err(err) => {
            return Err((
                1,
                format!("Error: {err}\n{}", format_runtime_shell_help(host, &profile)),
            ));
        }
    };
    if let Some(tk) = toolkit_opt {
        profile = profile.with_toolkit_id(tk);
    }
    let (profile_dir_opt, after_profile_dir) = match strip_profile_dir_args(&after_toolkit) {
        Ok(pair) => pair,
        Err(err) => {
            return Err((
                1,
                format!("Error: {err}\n{}", format_runtime_shell_help(host, &profile)),
            ));
        }
    };
    if let Some(ref dir) = profile_dir_opt {
        profile = profile.with_profile_dir(dir);
    }
    let (cli_proxy_override, stripped_args) = match strip_proxy_args(&after_profile_dir) {
        Ok(pair) => pair,
        Err(err) => {
            return Err((
                1,
                format!("Error: {err}\n{}", format_runtime_shell_help(host, &profile)),
            ));
        }
    };
    let effective_cli_settings = |settings: &SettingsController| -> ShellSettings {
        let mut eff = settings.shell_settings().clone();
        if let Some(ref cli_proxy) = cli_proxy_override {
            eff.network_proxy.global = cli_proxy.clone();
        }
        eff
    };

    let specs = host.cli_subcommand_specs();
    let subcommand_names: Vec<(&str, Vec<&str>)> = specs
        .iter()
        .map(|(pid, list)| (*pid, list.iter().map(|s| s.name).collect()))
        .collect();
    let subcommand_slices: Vec<(&str, &[&str])> = subcommand_names
        .iter()
        .map(|(pid, v)| (*pid, v.as_slice()))
        .collect();
    let standalone_plugin = if profile.is_standalone {
        subcommand_slices.first().copied()
    } else {
        None
    };

    if stripped_args.first().map(String::as_str) == Some("export") {
        let export_args = stripped_args.get(1..).unwrap_or(&[]);
        let settings = SettingsController::load(profile);
        let eff_settings = effective_cli_settings(&settings);
        return host
            .execute_shell_cli(settings.profile(), &eff_settings, "export", export_args)
            .map(|()| RuntimeCliOutcome::SubcommandExecuted)
            .map_err(|code| (code, String::new()));
    }

    if stripped_args.first().map(String::as_str) == Some("keybinds") {
        let kb_args = stripped_args.get(1..).unwrap_or(&[]);
        if kb_args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
            return Ok(RuntimeCliOutcome::Help(format!(
                "Usage: {} keybinds [--png [PATH]] [-o <PATH>] [--all] [--plugin <ID>] [--width <PX>] [--theme <PRESET>]\n\nPrint effective keybindings as text, or render a multi-column PNG cheat sheet with --png.\n",
                profile.app_id
            )));
        }
        let mut wants_png = false;
        let mut output_path: Option<std::path::PathBuf> = None;
        let mut width: u32 = 1480;
        let mut plugin_filter: Option<String> = None;
        let mut show_all_plugins = true;
        let mut theme_override: Option<String> = None;
        let mut i = 0;
        while i < kb_args.len() {
            match kb_args[i].as_str() {
                "--png" => {
                    wants_png = true;
                    if let Some(next) = kb_args.get(i + 1)
                        && !next.starts_with('-')
                    {
                        output_path = Some(std::path::PathBuf::from(next));
                        i += 2;
                        continue;
                    }
                    i += 1;
                }
                "-o" | "--output" => {
                    wants_png = true;
                    let Some(next) = kb_args.get(i + 1) else {
                        return Err((1, "Error: --output requires a file path\n".to_string()));
                    };
                    output_path = Some(std::path::PathBuf::from(next));
                    i += 2;
                }
                "--all" => {
                    show_all_plugins = true;
                    plugin_filter = None;
                    i += 1;
                }
                "--plugin" => {
                    let Some(next) = kb_args.get(i + 1) else {
                        return Err((1, "Error: --plugin requires a plugin ID\n".to_string()));
                    };
                    plugin_filter = Some(next.clone());
                    show_all_plugins = false;
                    i += 2;
                }
                "--width" => {
                    let Some(next) = kb_args.get(i + 1) else {
                        return Err((1, "Error: --width requires a pixel width\n".to_string()));
                    };
                    width = next
                        .parse::<u32>()
                        .map_err(|_| (1, format!("Error: invalid --width '{next}'\n")))?
                        .clamp(640, 3200);
                    i += 2;
                }
                "--theme" => {
                    let Some(next) = kb_args.get(i + 1) else {
                        return Err((1, "Error: --theme requires a theme preset name\n".to_string()));
                    };
                    theme_override = Some(next.clone());
                    i += 2;
                }
                other => {
                    return Err((
                        1,
                        format!(
                            "Error: unknown argument '{other}' for 'keybinds'. Run `{} keybinds --help`.\n",
                            profile.app_id
                        ),
                    ));
                }
            }
        }
        if wants_png {
            let final_path = output_path.unwrap_or_else(|| {
                profile
                    .data_dir
                    .join("screenshots")
                    .join("scry-keybinds.png")
            });
            return Ok(RuntimeCliOutcome::KeybindsExportPng {
                profile: Box::new(profile),
                output_path: final_path,
                width,
                plugin_filter,
                show_all_plugins,
                theme_override,
            });
        }
        let settings = SettingsController::load(profile);
        let plugin_sources = host.keybind_plugin_sources(
            settings.shell_settings(),
            settings.profile().is_standalone,
        );
        let (groups, _, _) = crate::build_keybind_cheat_sheet_groups(
            settings.shell_settings(),
            &plugin_sources,
            plugin_filter.as_deref(),
            show_all_plugins,
            "",
        );
        let mut out = String::from("# scry Keyboard Shortcuts\n\n");
        for g in &groups {
            out.push_str(&format!("## {}\n", g.title));
            for e in &g.entries {
                let chords = if e.chords.is_empty() {
                    "(unbound)".to_string()
                } else {
                    e.chords.join(", ")
                };
                out.push_str(&format!("  {:<42} {}\n", e.label, chords));
            }
            out.push('\n');
        }
        return Ok(RuntimeCliOutcome::Help(out));
    }

    match parse_shell_cli_args(&stripped_args, standalone_plugin, &subcommand_slices) {
        Ok(ParsedShellCli::Help) => {
            Ok(RuntimeCliOutcome::Help(format_runtime_shell_help(host, &profile)))
        }
        Ok(ParsedShellCli::Version) => Ok(RuntimeCliOutcome::Help(format!(
            "{} {}\n",
            profile.app_id,
            env!("CARGO_PKG_VERSION")
        ))),
        Ok(ParsedShellCli::ShellSubcommand { subcommand, args }) => {
            if subcommand == "screenshot" {
                if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
                    return Ok(RuntimeCliOutcome::Help(format!(
                        "Usage: {} {subcommand} <URL> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]\n",
                        profile.app_id
                    )));
                }
                let Some(target_url) = extract_first_positional_cli_arg(&args) else {
                    return Err((
                        1,
                        format!(
                            "Error: Missing <URL> for '{subcommand}'. Usage: {} {subcommand} <URL> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]",
                            profile.app_id
                        ),
                    ));
                };
                let settings = SettingsController::load(profile);
                let eff_settings = effective_cli_settings(&settings);
                let explicit_cfg = extract_explicit_cli_config_arg(&args);
                let Some(plugin_id) = host.claim_plugin_for_cli_url(
                    settings.profile(),
                    target_url,
                    &eff_settings,
                    settings.profile().is_standalone,
                    explicit_cfg.as_deref(),
                ) else {
                    return Err((
                        1,
                        format!(
                            "Error: No enabled plugin claims URL '{target_url}' for '{subcommand}'"
                        ),
                    ));
                };
                return host
                    .execute_plugin_cli(
                        settings.profile(),
                        &eff_settings,
                        plugin_id,
                        &subcommand,
                        &args,
                    )
                    .map(|()| RuntimeCliOutcome::SubcommandExecuted)
                    .map_err(|code| (code, String::new()));
            }
            let settings = SettingsController::load(profile);
            let eff_settings = effective_cli_settings(&settings);
            host.execute_shell_cli(settings.profile(), &eff_settings, &subcommand, &args)
                .map(|()| RuntimeCliOutcome::SubcommandExecuted)
                .map_err(|code| (code, String::new()))
        }
        Ok(ParsedShellCli::PluginSubcommand {
            plugin_id,
            subcommand,
            args,
        }) => {
            let settings = SettingsController::load(profile);
            let eff_settings = effective_cli_settings(&settings);
            host.execute_plugin_cli(
                settings.profile(),
                &eff_settings,
                &plugin_id,
                &subcommand,
                &args,
            )
            .map(|()| RuntimeCliOutcome::SubcommandExecuted)
            .map_err(|code| (code, String::new()))
        }
        Ok(ParsedShellCli::GuiLaunch(mut ext_req)) => {
            ext_req.profile_dir = profile_dir_opt;
            Ok(RuntimeCliOutcome::GuiLaunch {
                profile: Box::new(profile),
                request: ext_req,
                cli_proxy_override,
            })
        }
        Err(err) => Err((
            1,
            format!("Error: {err}\n{}", format_runtime_shell_help(host, &profile)),
        )),
    }
}

/// Type-erased cloneable message payload carried by [`RouterMessage`].
pub trait DynPluginMessage: std::fmt::Debug + Send + 'static {
    fn clone_box(&self) -> Box<dyn DynPluginMessage>;
    fn as_any(&self) -> &dyn Any;
    fn into_any(self: Box<Self>) -> Box<dyn Any + Send>;
}

impl<T: Clone + std::fmt::Debug + Send + 'static> DynPluginMessage for T {
    fn clone_box(&self) -> Box<dyn DynPluginMessage> {
        Box::new(self.clone())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any + Send> {
        self
    }
}

/// Type-erased message envelope routed by [`RuntimeRouter`] and UI frontend routers.
#[derive(Debug)]
pub struct RouterMessage {
    pub plugin_id: String,
    pub payload: Box<dyn DynPluginMessage>,
}

impl Clone for RouterMessage {
    fn clone(&self) -> Self {
        Self {
            plugin_id: self.plugin_id.clone(),
            payload: self.payload.clone_box(),
        }
    }
}

impl RouterMessage {
    pub fn new<M: Clone + std::fmt::Debug + Send + 'static>(
        plugin_id: impl Into<String>,
        msg: M,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            payload: Box::new(msg),
        }
    }

    pub fn downcast_ref<M: 'static>(&self) -> Option<&M> {
        self.payload.as_any().downcast_ref::<M>()
    }
}

/// Action emitted by buttons in the sidebar's top action bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouterHeaderAction {
    OpenSettings,
    PluginAction {
        plugin_id: String,
        action_id: String,
    },
}

/// Detailed causal step returned by [`RuntimeRouter::reconcile_detailed`] so retained UI
/// frontends (`scry-iced`) can invoke `PluginView::on_core_event` with the exact [`PluginEvent`]
/// and [`PluginUpdateContext`] alongside the resulting [`PluginOutcome`].
pub struct ReconciledPluginStep {
    pub plugin_id: String,
    pub ctx: PluginUpdateContext,
    pub event: Option<PluginEvent<PluginRoute>>,
    pub tab_reset: Option<TabId>,
    pub outcome: PluginOutcome<PluginRoute, RouterMessage>,
}

/// Decodes a type-erased [`PluginEvent<PluginRoute>`] into [`PluginEvent<C::Route>`].
pub fn decode_plugin_event<C: PluginCore>(
    event: PluginEvent<PluginRoute>,
) -> Option<PluginEvent<C::Route>> {
    match event {
        PluginEvent::ProfilePathsChanged(ctx) => Some(PluginEvent::ProfilePathsChanged(ctx)),
        PluginEvent::SessionTreeLoaded(items) => {
            let decoded = items
                .into_iter()
                .filter_map(|(tid, r, b, priv_flag)| {
                    Some((tid, r.decode_payload::<C::Route>()?, b, priv_flag))
                })
                .collect();
            Some(PluginEvent::SessionTreeLoaded(decoded))
        }
        PluginEvent::TabActivated {
            tab_id,
            route,
            is_private,
        } => Some(PluginEvent::TabActivated {
            tab_id,
            route: route.decode_payload::<C::Route>()?,
            is_private,
        }),
        PluginEvent::TabOpenedBackground {
            tab_id,
            route,
            is_private,
        } => Some(PluginEvent::TabOpenedBackground {
            tab_id,
            route: route.decode_payload::<C::Route>()?,
            is_private,
        }),
        PluginEvent::TabRestored {
            tab_id,
            route,
            is_private,
        } => Some(PluginEvent::TabRestored {
            tab_id,
            route: route.decode_payload::<C::Route>()?,
            is_private,
        }),
        PluginEvent::AllPrivateClosed => Some(PluginEvent::AllPrivateClosed),
        PluginEvent::ContainerActivated {
            container_id,
            descendants,
            is_private,
        } => {
            let decoded = descendants
                .into_iter()
                .filter_map(|(tid, r)| Some((tid, r.decode_payload::<C::Route>()?)))
                .collect();
            Some(PluginEvent::ContainerActivated {
                container_id,
                descendants: decoded,
                is_private,
            })
        }
        PluginEvent::ContainerChildrenChanged {
            container_id,
            descendants,
            is_private,
        } => {
            let decoded = descendants
                .into_iter()
                .filter_map(|(tid, r)| Some((tid, r.decode_payload::<C::Route>()?)))
                .collect();
            Some(PluginEvent::ContainerChildrenChanged {
                container_id,
                descendants: decoded,
                is_private,
            })
        }
        PluginEvent::ContainerInputsChanged {
            container_id,
            descendants,
            is_private,
        } => {
            let decoded = descendants
                .into_iter()
                .filter_map(|(tid, r)| Some((tid, r.decode_payload::<C::Route>()?)))
                .collect();
            Some(PluginEvent::ContainerInputsChanged {
                container_id,
                descendants: decoded,
                is_private,
            })
        }
        PluginEvent::HeaderAction(act) => Some(PluginEvent::HeaderAction(act)),
        PluginEvent::KeybindAction(act) => Some(PluginEvent::KeybindAction(act)),
        PluginEvent::CountedKeybindAction { action_id, count } => {
            Some(PluginEvent::CountedKeybindAction { action_id, count })
        }
        PluginEvent::WindowResized {
            active_tab,
            content_width,
            content_height,
        } => Some(PluginEvent::WindowResized {
            active_tab,
            content_width,
            content_height,
        }),
        PluginEvent::FileDropped {
            window_id,
            active_tab,
            path,
        } => Some(PluginEvent::FileDropped {
            window_id,
            active_tab,
            path,
        }),
        PluginEvent::SearchQueryChanged { tab_id, query } => {
            Some(PluginEvent::SearchQueryChanged { tab_id, query })
        }
        PluginEvent::SearchStep {
            tab_id,
            forward,
            query,
        } => Some(PluginEvent::SearchStep {
            tab_id,
            forward,
            query,
        }),
        PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
            Some(PluginEvent::SearchToggleHighlight { tab_id, enabled })
        }
        PluginEvent::SearchClosed { tab_id } => Some(PluginEvent::SearchClosed { tab_id }),
        PluginEvent::PanelClosed {
            panel_key,
            target_tab,
        } => Some(PluginEvent::PanelClosed {
            panel_key,
            target_tab,
        }),
        PluginEvent::PanelPinChanged {
            panel_key,
            pinned_tab_id,
        } => Some(PluginEvent::PanelPinChanged {
            panel_key,
            pinned_tab_id,
        }),
        PluginEvent::AuthRecoveryResolved(res) => Some(PluginEvent::AuthRecoveryResolved(res)),
    }
}

trait ErasedPluginCore: Send + 'static {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn short_display_name(&self) -> &str;
    fn description(&self) -> &'static str;
    fn wrapper_any(&self) -> &dyn Any;
    fn wrapper_any_mut(&mut self) -> &mut dyn Any;
    fn core_any(&self) -> &dyn Any;
    fn core_any_mut(&mut self) -> &mut dyn Any;
    fn tabs_any(&self) -> &dyn Any;
    fn tabs_any_mut(&mut self) -> &mut dyn Any;
    fn core_and_tabs_any(&self) -> (&dyn Any, &dyn Any);
    fn core_and_tabs_any_mut(&mut self) -> (&mut dyn Any, &mut dyn Any);
    fn is_tab_private(&self, tab_id: TabId) -> bool;
    fn has_live_tab(&self, tab_id: TabId) -> bool;
    fn live_tab_ids(&self) -> Vec<TabId>;
    fn take_mutated_tabs(&mut self) -> HashSet<TabId>;

    fn init_from_disk(&mut self, ctx: &PluginContext) -> PluginTask<RouterMessage>;
    fn serialize_exported_settings(&self) -> Option<String>;
    fn export_settings_value(&self) -> Option<serde_json::Value>;
    fn validate_settings_value(&self, value: &serde_json::Value) -> Result<(), String>;
    fn apply_imported_settings_in_memory(&mut self, value: &serde_json::Value) -> Result<(), String>;
    fn apply_default_settings_in_memory(&mut self);

    fn encode_typed_any_route(&self, route_any: &dyn Any) -> Option<PluginRoute>;

    fn parse_url_erased(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
    ) -> Option<(NavAction<PluginRoute>, PluginTask<RouterMessage>)>;

    fn routes_match_erased(&self, a: &PluginRoute, b: &PluginRoute) -> bool;
    fn standalone_default_tabs_erased(&self) -> Vec<(String, PluginRoute)>;
    fn sidebar_header_actions(&self, active_route: Option<&PluginRoute>) -> Vec<PluginHeaderAction>;
    fn panel_default_geometry(&self, panel_key: &str) -> (f32, f32, f32, f32);
    fn sync_open_panels_erased(&mut self, panels: Vec<OpenPanelInfo>);
    fn open_panels(&self) -> &[OpenPanelInfo];
    fn keybind_specs(&self) -> Vec<PluginKeybindSpec>;
    fn supports_shared_stream_keybinds(&self) -> bool;
    fn has_focused_custom_control_erased(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaStore,
    ) -> bool;
    fn settings_sections(&self) -> Vec<PluginSettingsSection>;
    fn settings_section_spec_erased(&self, section_id: &str) -> SettingsSectionSpec<RouterMessage>;

    fn sync_live_private_tabs(&mut self, live_private_ids: &HashSet<TabId>);
    fn stash_tab(&mut self, tab_id: TabId, is_private: bool);
    fn remove_tab(&mut self, tab_id: TabId);
    fn notify_private_tab_closed(&mut self, tab_id: TabId);
    fn prune_closed(&mut self, retained_closed_ids: &HashSet<TabId>);
    fn purge_all_private(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn update_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        payload: Box<dyn DynPluginMessage>,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn tab_scroll_restore_erased(
        &mut self,
        workspace: &ShellWorkspace,
        media: &mut MediaStore,
        tab_id: TabId,
    ) -> Option<(StreamScrollerKind, f32)>;

    fn dispatch_event_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        event: PluginEvent<PluginRoute>,
    ) -> (PluginOutcome<PluginRoute, RouterMessage>, Option<TabId>);

    fn dispatch_input_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>>;

    fn supports_custom_container(&self) -> bool;
    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)>;

    fn feed_items_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaStore,
    ) -> Vec<FeedItem>;

    fn has_feed_items_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaStore,
    ) -> bool;

    fn search_open_tab_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        matcher: &crate::CompiledTextMatcher,
        media: &MediaStore,
    ) -> Vec<crate::plugin::OpenTabMatch>;

    fn spawn_cold_open_tab_search_task_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        query: String,
        media: &MediaStore,
    ) -> Option<
        std::pin::Pin<
            Box<dyn std::future::Future<Output = Vec<crate::plugin::OpenTabMatch>> + Send>,
        >,
    >;

    fn focus_item_in_tab_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        item_key: u64,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    #[allow(clippy::too_many_arguments)]
    fn collect_visible_hint_targets_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        viewport_width: f32,
        viewport_height: f32,
        media: &MediaStore,
    ) -> Vec<scry_core::HintCandidate>;

    #[allow(clippy::too_many_arguments)]
    fn activate_hint_target_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        target_id: &str,
        kind: scry_core::HintActivationKind,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn context_sidebar_capabilities_erased(
        &self,
        tab_id: TabId,
        route: Option<&PluginRoute>,
    ) -> scry_core::ContextSidebarCapabilities;

    fn project_context_sidebar_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: Option<&PluginRoute>,
        is_private: bool,
        media: &MediaStore,
    ) -> Vec<scry_core::ContextSidebarPanelSpec>;

    fn on_context_sidebar_visible_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: Option<&PluginRoute>,
        is_private: bool,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    #[allow(clippy::too_many_arguments)]
    fn on_context_sidebar_action_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: Option<&PluginRoute>,
        is_private: bool,
        action: &scry_core::ContextSidebarAction,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn tab_refresh_wave_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        media: &MediaStore,
    ) -> scry_core::RefreshWave;

    fn is_panel_active_erased(
        &self,
        workspace: &ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &MediaStore,
    ) -> bool;

    fn search_status(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        query: &str,
        media: &MediaStore,
    ) -> SearchStatus;

    fn subscriptions_erased(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaStore,
    ) -> PluginSubscriptions<RouterMessage>;

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand];
    fn claims_cli_url(&self, ctx: &PluginContext, url: &str) -> bool;
    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32>;
    fn agent_ops(&self) -> Option<Arc<dyn crate::plugin::PluginAgentOps>>;

    fn cookie_store(&self) -> Option<crate::cookies::SharedCookieStore>;
    fn cookie_domains(&self) -> Vec<scry_core::CookieDomainSpec>;
    fn on_cookies_updated(&mut self);
    fn on_shell_settings_changed(
        &mut self,
        settings: &ShellSettings,
        active_tab: Option<TabId>,
    ) -> PluginTask<RouterMessage>;
    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy);
    fn archive_screenshot_dir_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaStore,
    ) -> Option<std::path::PathBuf>;
    #[allow(clippy::too_many_arguments)]
    fn prepare_screenshot_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        tab_id: TabId,
        scope: scry_core::ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        effective_theme: scry_core::CustomColors,
    ) -> Result<PreparedStreamScreenshot, String>;
    fn on_screenshot_clipboard_written_erased(&mut self, payload: &ClipboardPayload);
}

struct CoreSlotWrapper<C: PluginCore> {
    core: C,
    tabs: PluginTabStore<C::TabState>,
    last_routes: HashMap<TabId, C::Route>,
    open_panels_cache: Vec<OpenPanelInfo>,
}

impl<C: PluginCore> CoreSlotWrapper<C> {
    fn new(core: C) -> Self {
        Self {
            core,
            tabs: PluginTabStore::new(),
            last_routes: HashMap::new(),
            open_panels_cache: Vec::new(),
        }
    }

    fn topology<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        active_tab: Option<TabId>,
    ) -> PluginTopology<'a, C::Route> {
        PluginTopology::new(
            workspace,
            self.core.id(),
            active_tab,
            &self.open_panels_cache,
        )
    }

    fn snapshot<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        active_tab: Option<TabId>,
        media: &'a MediaStore,
    ) -> PluginSnapshot<'a, C::Route, C::TabState> {
        PluginSnapshot {
            tabs: &self.tabs,
            topology: self.topology(workspace, active_tab),
            media,
        }
    }

    fn encode_route(&self, r: &C::Route) -> Option<PluginRoute> {
        PluginRoute::from_typed(self.core.id(), self.core.route_meta(r), r)
    }

    fn map_nav(&self, nav: NavAction<C::Route>) -> Option<NavAction<PluginRoute>> {
        match nav {
            NavAction::OpenNew { route, title } => Some(NavAction::OpenNew {
                route: self.encode_route(&route)?,
                title,
            }),
            NavAction::OpenBackground { route, title } => Some(NavAction::OpenBackground {
                route: self.encode_route(&route)?,
                title,
            }),
            NavAction::FocusOrOpen {
                route,
                title,
                focus,
            } => Some(NavAction::FocusOrOpen {
                route: self.encode_route(&route)?,
                title,
                focus,
            }),
            NavAction::ReplaceActive { route, title } => Some(NavAction::ReplaceActive {
                route: self.encode_route(&route)?,
                title,
            }),
        }
    }

    fn map_outcome(
        &self,
        outcome: PluginOutcome<C::Route, C::Message>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let pid = self.core.id();
        let wrap = move |m: C::Message| RouterMessage::new(pid, m);
        let nav_actions = outcome
            .nav_actions
            .into_iter()
            .filter_map(|(src, nav)| Some((src, self.map_nav(nav)?)))
            .collect();
        let private_nav_actions = outcome
            .private_nav_actions
            .into_iter()
            .filter_map(|(src, nav)| Some((src, self.map_nav(nav)?)))
            .collect();
        let mut route_updates = Vec::with_capacity(outcome.route_updates.len());
        for upd in outcome.route_updates {
            if let Some(encoded) = self.encode_route(&upd.route) {
                route_updates.push(RouteInPlaceUpdate {
                    tab_id: upd.tab_id,
                    route: encoded,
                    new_title: upd.new_title,
                    record_history: upd.record_history,
                });
            }
        }
        PluginOutcome {
            tasks: outcome.tasks.map(wrap),
            scroll_intents: outcome.scroll_intents,
            focus_cycle: outcome.focus_cycle,
            focus_target: outcome.focus_target,
            clipboard_write: outcome.clipboard_write,
            clipboard_reads: outcome
                .clipboard_reads
                .into_iter()
                .map(|r| r.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            file_dialogs: outcome
                .file_dialogs
                .into_iter()
                .map(|d| d.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            screenshot_requests: outcome
                .screenshot_requests
                .into_iter()
                .map(|s| s.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            stream_screenshot_intents: outcome.stream_screenshot_intents,
            auth_recovery_requests: outcome.auth_recovery_requests,
            tab_toasts: outcome.tab_toasts,
            nav_actions,
            private_nav_actions,
            cross_url_actions: outcome.cross_url_actions,
            badge_updates: outcome.badge_updates,
            notification_icon_updates: outcome.notification_icon_updates,
            title_updates: outcome.title_updates,
            route_updates,
            shell_commands: outcome.shell_commands,
            open_settings_section: outcome.open_settings_section,
            open_lightbox: outcome.open_lightbox,
            saved_media_exports: outcome.saved_media_exports,
            settings_status: outcome.settings_status,
            shell_settings_messages: outcome.shell_settings_messages,
            panel_actions: outcome.panel_actions,
            save_settings: outcome.save_settings,
        }
    }

    fn decode_event(&self, event: PluginEvent<PluginRoute>) -> Option<PluginEvent<C::Route>> {
        decode_plugin_event::<C>(event)
    }
}

impl<C: PluginCore> ErasedPluginCore for CoreSlotWrapper<C> {
    fn id(&self) -> &'static str {
        self.core.id()
    }

    fn name(&self) -> &'static str {
        self.core.name()
    }

    fn short_display_name(&self) -> &str {
        self.core.short_display_name()
    }

    fn description(&self) -> &'static str {
        self.core.description()
    }

    fn wrapper_any(&self) -> &dyn Any {
        self
    }

    fn wrapper_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn core_any(&self) -> &dyn Any {
        &self.core
    }

    fn core_any_mut(&mut self) -> &mut dyn Any {
        &mut self.core
    }

    fn tabs_any(&self) -> &dyn Any {
        &self.tabs
    }

    fn tabs_any_mut(&mut self) -> &mut dyn Any {
        &mut self.tabs
    }

    fn core_and_tabs_any(&self) -> (&dyn Any, &dyn Any) {
        (&self.core, &self.tabs)
    }

    fn core_and_tabs_any_mut(&mut self) -> (&mut dyn Any, &mut dyn Any) {
        (&mut self.core, &mut self.tabs)
    }

    fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.tabs.is_tab_private(tab_id)
    }

    fn has_live_tab(&self, tab_id: TabId) -> bool {
        self.tabs.contains_live(tab_id)
    }

    fn live_tab_ids(&self) -> Vec<TabId> {
        self.tabs.iter_live().map(|(id, _)| id).collect()
    }

    fn take_mutated_tabs(&mut self) -> HashSet<TabId> {
        self.tabs.take_mutated_tabs()
    }

    fn init_from_disk(&mut self, ctx: &PluginContext) -> PluginTask<RouterMessage> {
        let loaded = std::fs::read_to_string(&ctx.config_file)
            .ok()
            .and_then(|s| serde_json::from_str::<C::Settings>(&s).ok())
            .unwrap_or_else(|| self.core.settings());
        let pid = self.core.id();
        self.core
            .init(ctx, loaded, &mut self.tabs)
            .map(move |m| RouterMessage::new(pid, m))
    }

    fn serialize_exported_settings(&self) -> Option<String> {
        serde_json::to_string_pretty(&self.core.export_settings()).ok()
    }

    fn export_settings_value(&self) -> Option<serde_json::Value> {
        serde_json::to_value(self.core.export_settings()).ok()
    }

    fn validate_settings_value(&self, value: &serde_json::Value) -> Result<(), String> {
        serde_json::from_value::<C::Settings>(value.clone())
            .map(|_| ())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.core.id()))
    }

    fn apply_imported_settings_in_memory(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let parsed: C::Settings = serde_json::from_value(value.clone())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.core.id()))?;
        self.core.apply_settings(parsed, &mut self.tabs);
        Ok(())
    }

    fn apply_default_settings_in_memory(&mut self) {
        self.core
            .apply_settings(C::Settings::default(), &mut self.tabs);
    }

    fn encode_typed_any_route(&self, route_any: &dyn Any) -> Option<PluginRoute> {
        let typed = route_any.downcast_ref::<C::Route>()?;
        self.encode_route(typed)
    }

    fn parse_url_erased(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
    ) -> Option<(NavAction<PluginRoute>, PluginTask<RouterMessage>)> {
        let decoded_active = active_route.and_then(|r| r.typed::<C::Route>());
        let (nav, task) = self.core.parse_url(input, decoded_active, is_private)?;
        let mapped_nav = self.map_nav(nav)?;
        let pid = self.core.id();
        Some((mapped_nav, task.map(move |m| RouterMessage::new(pid, m))))
    }

    fn routes_match_erased(&self, a: &PluginRoute, b: &PluginRoute) -> bool {
        match (a.typed::<C::Route>(), b.typed::<C::Route>()) {
            (Some(ra), Some(rb)) => self.core.routes_match(ra, rb),
            _ => a == b,
        }
    }

    fn standalone_default_tabs_erased(&self) -> Vec<(String, PluginRoute)> {
        self.core
            .standalone_default_tabs()
            .into_iter()
            .filter_map(|(title, r)| Some((title, self.encode_route(&r)?)))
            .collect()
    }

    fn sidebar_header_actions(&self, active_route: Option<&PluginRoute>) -> Vec<PluginHeaderAction> {
        let filtered = active_route.filter(|r| {
            r.plugin_id == self.core.id()
                || (r.is_archive()
                    && r.archive_plugin_filter()
                        .is_none_or(|p| p == self.core.id()))
        });
        self.core
            .sidebar_header_actions(PluginHeaderContext::new(&self.open_panels_cache, filtered))
    }

    fn panel_default_geometry(&self, panel_key: &str) -> (f32, f32, f32, f32) {
        self.core.panel_default_geometry(panel_key)
    }

    fn sync_open_panels_erased(&mut self, panels: Vec<OpenPanelInfo>) {
        self.open_panels_cache = panels;
    }

    fn open_panels(&self) -> &[OpenPanelInfo] {
        &self.open_panels_cache
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        self.core.keybind_specs()
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        self.core.supports_shared_stream_keybinds()
    }

    fn has_focused_custom_control_erased(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaStore,
    ) -> bool {
        self.core
            .has_focused_custom_control(self.snapshot(workspace, active_tab, media))
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        self.core.settings_sections()
    }

    fn settings_section_spec_erased(&self, section_id: &str) -> SettingsSectionSpec<RouterMessage> {
        let pid = self.core.id();
        self.core
            .settings_section_spec(section_id)
            .map(move |m| RouterMessage::new(pid, m))
    }

    fn sync_live_private_tabs(&mut self, live_private_ids: &HashSet<TabId>) {
        self.tabs.sync_live_private_tabs(live_private_ids);
    }

    fn stash_tab(&mut self, tab_id: TabId, is_private: bool) {
        let eff_priv = is_private || self.tabs.is_tab_private(tab_id);
        self.tabs.stash_tab(tab_id, eff_priv);
        self.core.on_tab_closed(tab_id, eff_priv);
    }

    fn remove_tab(&mut self, tab_id: TabId) {
        let was_priv = self.tabs.is_tab_private(tab_id);
        self.tabs.remove(tab_id);
        self.last_routes.remove(&tab_id);
        self.core.on_tab_closed(tab_id, was_priv);
    }

    fn notify_private_tab_closed(&mut self, tab_id: TabId) {
        self.core.on_tab_closed(tab_id, true);
    }

    fn prune_closed(&mut self, retained_closed_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_closed_ids);
        self.last_routes
            .retain(|id, _| self.tabs.contains_live(*id) || retained_closed_ids.contains(id));
    }

    fn purge_all_private(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        self.tabs.purge_all_private();
        self.last_routes
            .retain(|id, _| self.tabs.contains_live(*id) || self.tabs.contains_stashed(*id));
        if let Some(store) = self.core.cookie_store() {
            store.clear_private_overlay();
        }
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let out = self.core.on_event(ctx, state, PluginEvent::AllPrivateClosed);
        self.map_outcome(out)
    }

    fn update_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        payload: Box<dyn DynPluginMessage>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Ok(typed_msg) = payload.into_any().downcast::<C::Message>() else {
            return PluginOutcome::none();
        };
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let out = self.core.update(ctx, state, *typed_msg);
        self.map_outcome(out)
    }

    fn tab_scroll_restore_erased(
        &mut self,
        workspace: &ShellWorkspace,
        media: &mut MediaStore,
        tab_id: TabId,
    ) -> Option<(StreamScrollerKind, f32)> {
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            Some(tab_id),
            &self.open_panels_cache,
        );
        let state_ref = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        self.core.tab_scroll_restore(state_ref, tab_id)
    }

    fn dispatch_event_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        event: PluginEvent<PluginRoute>,
    ) -> (PluginOutcome<PluginRoute, RouterMessage>, Option<TabId>) {
        let Some(typed_event) = self.decode_event(event) else {
            return (PluginOutcome::none(), None);
        };

        let mut tab_reset = None;
        match &typed_event {
            PluginEvent::SessionTreeLoaded(items) => {
                for &(tab_id, ref route, _, is_private) in items {
                    self.tabs.entry_or_default(tab_id, is_private);
                    self.last_routes.insert(tab_id, route.clone());
                }
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            }
            | PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            } => {
                let reset = self
                    .last_routes
                    .get(tab_id)
                    .is_some_and(|prev| !self.core.routes_match(prev, route));
                self.tabs.activate_or_open(*tab_id, *is_private, reset);
                if reset {
                    tab_reset = Some(*tab_id);
                }
                self.last_routes.insert(*tab_id, route.clone());
            }
            PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => {
                self.tabs.restore_tab(*tab_id, *is_private);
                self.last_routes.insert(*tab_id, route.clone());
            }
            PluginEvent::AllPrivateClosed => {
                self.tabs.purge_all_private();
                self.last_routes.retain(|id, _| {
                    self.tabs.contains_live(*id) || self.tabs.contains_stashed(*id)
                });
                if let Some(store) = self.core.cookie_store() {
                    store.clear_private_overlay();
                }
            }
            _ => {}
        }

        let restore_tab_id = match &typed_event {
            PluginEvent::TabActivated { tab_id, .. } | PluginEvent::TabRestored { tab_id, .. } => {
                Some(*tab_id)
            }
            _ => None,
        };

        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let mut out = self.core.on_event(ctx, state, typed_event);
        if let Some(tab_id) = restore_tab_id {
            let already_has_scroll_intent = out
                .scroll_intents
                .iter()
                .any(|intent| intent.tab_id == tab_id);
            if !already_has_scroll_intent {
                let state_ref = PluginStateRef {
                    tabs: &mut self.tabs,
                    topology,
                    media,
                };
                if let Some((scroller, y)) = self.core.tab_scroll_restore(state_ref, tab_id)
                    && y.is_finite()
                    && y >= 0.0
                {
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller,
                        op: ScrollOp::ScrollToY(y),
                    });
                }
            }
        }
        (self.map_outcome(out), tab_reset)
    }

    fn dispatch_input_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let out = self.core.on_input(ctx, state, input)?;
        Some(self.map_outcome(out))
    }

    fn supports_custom_container(&self) -> bool {
        self.core.supports_custom_container()
    }

    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)> {
        self.core.preferred_card_width()
    }

    fn feed_items_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaStore,
    ) -> Vec<FeedItem> {
        let Some(typed) = route.typed::<C::Route>() else {
            return Vec::new();
        };
        self.core
            .feed_items(tab_id, typed, self.snapshot(workspace, Some(tab_id), media))
    }

    fn has_feed_items_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaStore,
    ) -> bool {
        let Some(typed) = route.typed::<C::Route>() else {
            return false;
        };
        self.core
            .has_feed_items(tab_id, typed, self.snapshot(workspace, Some(tab_id), media))
    }

    fn search_open_tab_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        matcher: &crate::CompiledTextMatcher,
        media: &MediaStore,
    ) -> Vec<crate::plugin::OpenTabMatch> {
        let Some(typed) = route.typed::<C::Route>() else {
            return Vec::new();
        };
        self.core.search_open_tab(
            tab_id,
            typed,
            is_private,
            matcher,
            self.snapshot(workspace, Some(tab_id), media),
        )
    }

    fn spawn_cold_open_tab_search_task_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        query: String,
        media: &MediaStore,
    ) -> Option<
        std::pin::Pin<
            Box<dyn std::future::Future<Output = Vec<crate::plugin::OpenTabMatch>> + Send>,
        >,
    > {
        let typed = route.typed::<C::Route>()?;
        self.core.spawn_cold_open_tab_search_task(
            tab_id,
            typed,
            is_private,
            query,
            self.snapshot(workspace, Some(tab_id), media),
        )
    }

    fn focus_item_in_tab_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        item_key: u64,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            Some(tab_id),
            &self.open_panels_cache,
        );
        let outcome = {
            let state = PluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media,
            };
            self.core.focus_item_in_tab(tab_id, item_key, state)
        };
        self.map_outcome(outcome)
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_visible_hint_targets_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        viewport_width: f32,
        viewport_height: f32,
        media: &MediaStore,
    ) -> Vec<scry_core::HintCandidate> {
        let Some(typed) = route.typed::<C::Route>() else {
            return Vec::new();
        };
        self.core.collect_visible_hint_targets(
            tab_id,
            typed,
            is_private,
            viewport_width,
            viewport_height,
            self.snapshot(workspace, Some(tab_id), media),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn activate_hint_target_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        target_id: &str,
        kind: scry_core::HintActivationKind,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(typed) = route.typed::<C::Route>() else {
            return PluginOutcome::none();
        };
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            Some(tab_id),
            &self.open_panels_cache,
        );
        let outcome = {
            let state = PluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media,
            };
            self.core
                .activate_hint_target(tab_id, typed, is_private, target_id, kind, state)
        };
        self.map_outcome(outcome)
    }

    fn context_sidebar_capabilities_erased(
        &self,
        tab_id: TabId,
        route: Option<&PluginRoute>,
    ) -> scry_core::ContextSidebarCapabilities {
        let typed = route.and_then(|r| r.typed::<C::Route>());
        self.core.context_sidebar_capabilities(tab_id, typed)
    }

    fn project_context_sidebar_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: Option<&PluginRoute>,
        is_private: bool,
        media: &MediaStore,
    ) -> Vec<scry_core::ContextSidebarPanelSpec> {
        let typed = route.and_then(|r| r.typed::<C::Route>());
        self.core.project_context_sidebar(
            tab_id,
            typed,
            is_private,
            self.snapshot(workspace, Some(tab_id), media),
        )
    }

    fn on_context_sidebar_visible_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: Option<&PluginRoute>,
        is_private: bool,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let typed = route.and_then(|r| r.typed::<C::Route>());
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            Some(tab_id),
            &self.open_panels_cache,
        );
        let outcome = {
            let state = PluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media,
            };
            self.core
                .on_context_sidebar_visible(tab_id, typed, is_private, state)
        };
        self.map_outcome(outcome)
    }

    fn on_context_sidebar_action_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: Option<&PluginRoute>,
        is_private: bool,
        action: &scry_core::ContextSidebarAction,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let typed = route.and_then(|r| r.typed::<C::Route>());
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            Some(tab_id),
            &self.open_panels_cache,
        );
        let outcome = {
            let state = PluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media,
            };
            self.core
                .on_context_sidebar_action(tab_id, typed, is_private, action, state)
        };
        self.map_outcome(outcome)
    }

    fn tab_refresh_wave_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        media: &MediaStore,
    ) -> scry_core::RefreshWave {
        self.core
            .tab_refresh_wave(tab_id, self.snapshot(workspace, Some(tab_id), media))
    }

    fn is_panel_active_erased(
        &self,
        workspace: &ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &MediaStore,
    ) -> bool {
        self.core
            .is_panel_active(panel_key, target_tab, self.snapshot(workspace, target_tab, media))
    }

    fn search_status(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        query: &str,
        media: &MediaStore,
    ) -> SearchStatus {
        self.core
            .search_status(tab_id, query, self.snapshot(workspace, Some(tab_id), media))
    }

    fn subscriptions_erased(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaStore,
    ) -> PluginSubscriptions<RouterMessage> {
        let pid = self.core.id();
        self.core
            .subscriptions(self.snapshot(workspace, active_tab, media))
            .map(move |m| RouterMessage::new(pid, m))
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        self.core.cli_subcommands()
    }

    fn claims_cli_url(&self, ctx: &PluginContext, url: &str) -> bool {
        self.core.claims_cli_url(ctx, url)
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.core.execute_cli(ctx, subcommand, args)
    }

    fn agent_ops(&self) -> Option<Arc<dyn crate::plugin::PluginAgentOps>> {
        self.core.agent_ops()
    }

    fn cookie_store(&self) -> Option<crate::cookies::SharedCookieStore> {
        self.core.cookie_store()
    }

    fn cookie_domains(&self) -> Vec<scry_core::CookieDomainSpec> {
        self.core.cookie_domains()
    }

    fn on_cookies_updated(&mut self) {
        self.core.on_cookies_updated();
    }

    fn on_shell_settings_changed(
        &mut self,
        settings: &ShellSettings,
        active_tab: Option<TabId>,
    ) -> PluginTask<RouterMessage> {
        self.core.on_shell_settings_changed(settings);
        let pid = self.core.id();
        self.core
            .on_shell_settings_changed_with_tabs(settings, &mut self.tabs, active_tab)
            .map(move |m| RouterMessage::new(pid, m))
    }

    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy) {
        self.core.on_proxy_policy_changed(policy);
    }

    fn archive_screenshot_dir_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaStore,
    ) -> Option<std::path::PathBuf> {
        let typed = route.typed::<C::Route>()?;
        self.core
            .archive_screenshot_dir(tab_id, typed, self.snapshot(workspace, Some(tab_id), media))
    }

    fn prepare_screenshot_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        tab_id: TabId,
        scope: scry_core::ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        effective_theme: scry_core::CustomColors,
    ) -> Result<PreparedStreamScreenshot, String> {
        let topology = PluginTopology::new(
            workspace,
            self.core.id(),
            Some(tab_id),
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        self.core.prepare_screenshot(
            ctx,
            state,
            tab_id,
            scope,
            render_width_override,
            effective_theme,
        )
    }

    fn on_screenshot_clipboard_written_erased(&mut self, payload: &ClipboardPayload) {
        self.core.on_screenshot_clipboard_written(payload);
    }
}

struct RuntimePluginSlot {
    plugin: Box<dyn ErasedPluginCore>,
    compiled_keybinds: CompiledPluginKeybinds,
    compiled_scoped_keybinds: scry_core::CompiledScopedKeybinds,
}

/// Toolkit-free multi-plugin runtime coordinator managing registered [`PluginCore`]s,
/// `PluginTabStore` lifecycles, priority/enable/disable URL claiming, `FeedItem` aggregation,
/// `SettingsSectionSpec` inspection, `SettingsBundle` persistence, and headless effect execution.
#[derive(Default)]
pub struct RuntimeRouter {
    entries: Vec<RuntimePluginSlot>,
    initial_routes: Vec<(Option<usize>, String, PluginRoute)>,
    last_clipboard_payload: Option<ClipboardPayload>,
    /// Deferred `RouteHistory` Back/Forward scroll restores waiting for an async route load
    /// to hydrate after `TabActivated` reset the tab session.
    pending_history_scrolls: HashMap<TabId, (StreamScrollerKind, f32)>,
    /// Ephemeral process-level CLI `--proxy` override applied on top of `ShellSettings.network_proxy.global`
    /// (without mutating persisted settings).
    cli_proxy_override: Option<scry_core::ProxyPolicy>,
}

impl AsRef<RuntimeRouter> for RuntimeRouter {
    fn as_ref(&self) -> &RuntimeRouter {
        self
    }
}

impl AsMut<RuntimeRouter> for RuntimeRouter {
    fn as_mut(&mut self) -> &mut RuntimeRouter {
        self
    }
}

impl RuntimeRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_plugin<C: PluginCore>(&mut self, core: C) {
        let specs = core.keybind_specs();
        let empty = HashMap::new();
        let compiled = CompiledPluginKeybinds::compile(&specs, &empty);
        let compiled_scoped = scry_core::CompiledScopedKeybinds::compile(&specs, &empty);
        self.entries.push(RuntimePluginSlot {
            plugin: Box::new(CoreSlotWrapper::new(core)),
            compiled_keybinds: compiled,
            compiled_scoped_keybinds: compiled_scoped,
        });
    }

    pub fn with_plugin<C: PluginCore>(mut self, core: C) -> Self {
        self.register_plugin(core);
        self
    }

    pub fn with_initial_tab(mut self, parent_idx: Option<usize>, route: PluginRoute) -> Self {
        let title = route.title.clone();
        self.initial_routes.push((parent_idx, title, route));
        self
    }

    pub fn with_initial_typed_tab<P: RegisteredPluginTypes>(
        mut self,
        plugin_id: &str,
        parent_idx: Option<usize>,
        route: &P::Route,
    ) -> Self {
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id)
            && let Some(encoded) = entry.plugin.encode_typed_any_route(route)
        {
            let title = encoded.title.clone();
            self.initial_routes.push((parent_idx, title, encoded));
        }
        self
    }

    pub fn encode_route<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
        route: &P::Route,
    ) -> Option<PluginRoute> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry.plugin.encode_typed_any_route(route)
    }

    pub fn plugin<P: 'static>(&self, plugin_id: &str) -> Option<&P> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.core_any().downcast_ref::<P>())
    }

    pub fn plugin_mut<P: 'static>(&mut self, plugin_id: &str) -> Option<&mut P> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.core_any_mut().downcast_mut::<P>())
    }

    pub fn plugin_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<&PluginTabStore<P::TabState>> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| {
                e.plugin
                    .tabs_any()
                    .downcast_ref::<PluginTabStore<P::TabState>>()
            })
    }

    pub fn plugin_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<&mut PluginTabStore<P::TabState>> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| {
                e.plugin
                    .tabs_any_mut()
                    .downcast_mut::<PluginTabStore<P::TabState>>()
            })
    }

    pub fn plugin_with_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<(&P, &PluginTabStore<P::TabState>)> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        let (p_any, t_any) = entry.plugin.core_and_tabs_any();
        Some((
            p_any.downcast_ref::<P>()?,
            t_any.downcast_ref::<PluginTabStore<P::TabState>>()?,
        ))
    }

    pub fn plugin_with_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<(&mut P, &mut PluginTabStore<P::TabState>)> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)?;
        let (p_any, t_any) = entry.plugin.core_and_tabs_any_mut();
        Some((
            p_any.downcast_mut::<P>()?,
            t_any.downcast_mut::<PluginTabStore<P::TabState>>()?,
        ))
    }

    #[allow(clippy::type_complexity)]
    pub fn plugin_with_tabs_and_panels<C: PluginCore>(
        &self,
        plugin_id: &str,
    ) -> Option<(&C, &PluginTabStore<C::TabState>, &[OpenPanelInfo])> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.wrapper_any().downcast_ref::<CoreSlotWrapper<C>>())
            .map(|w| (&w.core, &w.tabs, w.open_panels_cache.as_slice()))
    }

    #[allow(clippy::type_complexity)]
    pub fn plugin_with_tabs_and_panels_mut<C: PluginCore>(
        &mut self,
        plugin_id: &str,
    ) -> Option<(&mut C, &mut PluginTabStore<C::TabState>, &[OpenPanelInfo])> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| {
                e.plugin
                    .wrapper_any_mut()
                    .downcast_mut::<CoreSlotWrapper<C>>()
            })
            .map(|w| (&mut w.core, &mut w.tabs, w.open_panels_cache.as_slice()))
    }

    pub fn map_plugin_outcome<C: PluginCore>(
        &self,
        plugin_id: &str,
        outcome: PluginOutcome<C::Route, C::Message>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.wrapper_any().downcast_ref::<CoreSlotWrapper<C>>())
            .map(|w| w.map_outcome(outcome))
            .unwrap_or_default()
    }

    pub fn is_tab_private_in_plugin(&self, plugin_id: &str, tab_id: TabId) -> bool {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| e.plugin.is_tab_private(tab_id))
    }

    pub fn plugin_live_tab_ids(&self, plugin_id: &str) -> Vec<TabId> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.live_tab_ids())
            .unwrap_or_default()
    }

    pub fn plugin_has_live_tab(&self, plugin_id: &str, tab_id: TabId) -> bool {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| e.plugin.has_live_tab(tab_id))
    }

    /// Returns `true` if any plugin other than `except_plugin_id` currently owns a live tab
    /// state for `tab_id` (e.g., before cross-plugin navigation replaces it).
    pub fn any_other_plugin_has_live_tab(
        &self,
        except_plugin_id: Option<&str>,
        tab_id: TabId,
    ) -> bool {
        self.entries
            .iter()
            .any(|e| except_plugin_id != Some(e.plugin.id()) && e.plugin.has_live_tab(tab_id))
    }

    pub fn take_plugin_mutated_tabs(&mut self, plugin_id: &str) -> HashSet<TabId> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.take_mutated_tabs())
            .unwrap_or_default()
    }

    pub fn registered_ids(&self) -> Vec<&'static str> {
        self.entries.iter().map(|e| e.plugin.id()).collect()
    }

    pub fn plugin_name(&self, plugin_id: &str) -> Option<&'static str> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.name())
    }

    pub fn plugin_preferred_card_width(
        &self,
        plugin_id: &str,
    ) -> Option<(scry_core::CardWidthMode, f32)> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.preferred_card_width())
    }

    /// Searches a single open tab's live in-memory content via its owning plugin.
    pub fn search_open_tab(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        matcher: &crate::CompiledTextMatcher,
        media: &MediaStore,
    ) -> Vec<crate::plugin::OpenTabMatch> {
        let Some(entry) = self
            .entries
            .iter()
            .find(|e| e.plugin.id() == route.plugin_id)
        else {
            return Vec::new();
        };
        entry
            .plugin
            .search_open_tab_erased(workspace, tab_id, route, is_private, matcher, media)
    }

    /// Returns an optional off-thread local-store search task for a cold/unhydrated non-private tab.
    pub fn spawn_cold_open_tab_search_task(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        query: String,
        media: &MediaStore,
    ) -> Option<
        std::pin::Pin<
            Box<dyn std::future::Future<Output = Vec<crate::plugin::OpenTabMatch>> + Send>,
        >,
    > {
        let entry = self
            .entries
            .iter()
            .find(|e| e.plugin.id() == route.plugin_id)?;
        entry.plugin.spawn_cold_open_tab_search_task_erased(
            workspace, tab_id, route, is_private, query, media,
        )
    }

    /// Focuses and scrolls to `item_key` inside `tab_id` via its owning plugin.
    pub fn focus_item_in_tab(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        item_key: u64,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        self.focus_item_in_plugin_tab(workspace, tab_id, &route.plugin_id, item_key, media)
    }

    /// Focuses and scrolls to `item_key` inside `tab_id` via the named `plugin_id` (used for both
    /// standard view tabs and homogeneous plugin-merged Container tabs).
    pub fn focus_item_in_plugin_tab(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        plugin_id: &str,
        item_key: u64,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
        else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .focus_item_in_tab_erased(workspace, tab_id, item_key, media)
    }

    /// Collects visible-viewport `HintCandidate`s for `tab_id` from its owning plugin.
    #[allow(clippy::too_many_arguments)]
    pub fn collect_visible_hint_targets(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        viewport_width: f32,
        viewport_height: f32,
        media: &MediaStore,
    ) -> Vec<scry_core::HintCandidate> {
        let Some(entry) = self
            .entries
            .iter()
            .find(|e| e.plugin.id() == route.plugin_id)
        else {
            return Vec::new();
        };
        entry.plugin.collect_visible_hint_targets_erased(
            workspace,
            tab_id,
            route,
            is_private,
            viewport_width,
            viewport_height,
            media,
        )
    }

    /// Activates a plugin-owned `HintTarget` inside `tab_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn activate_hint_target(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        target_id: &str,
        kind: scry_core::HintActivationKind,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == route.plugin_id)
        else {
            return PluginOutcome::none();
        };
        entry.plugin.activate_hint_target_erased(
            workspace,
            tab_id,
            route,
            is_private,
            target_id,
            kind,
            media,
        )
    }

    /// Cheap `O(1)` query returning [`scry_core::ContextSidebarCapabilities`] for `tab_id` from
    /// `plugin_id`.
    pub fn context_sidebar_capabilities(
        &self,
        tab_id: TabId,
        plugin_id: &str,
        route: Option<&PluginRoute>,
    ) -> scry_core::ContextSidebarCapabilities {
        let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id) else {
            return scry_core::ContextSidebarCapabilities::NONE;
        };
        entry
            .plugin
            .context_sidebar_capabilities_erased(tab_id, route)
    }

    /// Projects declarative `ContextSidebar` panels for `tab_id` from `plugin_id`.
    pub fn project_context_sidebar(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        plugin_id: &str,
        route: Option<&PluginRoute>,
        is_private: bool,
        media: &MediaStore,
    ) -> Vec<scry_core::ContextSidebarPanelSpec> {
        let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id) else {
            return Vec::new();
        };
        entry
            .plugin
            .project_context_sidebar_erased(workspace, tab_id, route, is_private, media)
    }

    /// Notifies `plugin_id` that `ContextSidebar` is visible for `tab_id`.
    pub fn on_context_sidebar_visible(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        plugin_id: &str,
        route: Option<&PluginRoute>,
        is_private: bool,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_context_sidebar_visible_erased(workspace, tab_id, route, is_private, media)
    }

    /// Routes a `ContextSidebarAction` to `plugin_id` for `tab_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_context_sidebar_action(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        plugin_id: &str,
        route: Option<&PluginRoute>,
        is_private: bool,
        action: &scry_core::ContextSidebarAction,
        media: &mut MediaStore,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry.plugin.on_context_sidebar_action_erased(
            workspace, tab_id, route, is_private, action, media,
        )
    }

    pub fn plugin_cookie_store(
        &self,
        plugin_id: &str,
    ) -> Option<crate::cookies::SharedCookieStore> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.cookie_store())
    }

    pub fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<scry_core::CookieDomainSpec> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.cookie_domains())
            .unwrap_or_default()
    }

    pub fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) {
            entry.plugin.on_cookies_updated();
        }
    }

    pub fn enabled_plugin_cookie_targets(
        &self,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<crate::cookies::PluginCookieTarget> {
        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        let mut out = Vec::new();
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, is_standalone) {
                continue;
            }
            if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid)
                && let Some(store) = entry.plugin.cookie_store()
            {
                out.push(crate::cookies::PluginCookieTarget {
                    plugin_id: pid,
                    plugin_name: entry.plugin.name().to_string(),
                    store,
                    domains: entry.plugin.cookie_domains(),
                });
            }
        }
        out
    }

    pub fn is_plugin_enabled(
        &self,
        plugin_id: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> bool {
        if plugin_id == SYSTEM_PLUGIN_ID || is_standalone {
            return true;
        }
        shell_settings.is_plugin_enabled(plugin_id)
    }

    pub fn cli_proxy_override(&self) -> Option<&scry_core::ProxyPolicy> {
        self.cli_proxy_override.as_ref()
    }

    pub fn set_cli_proxy_override(&mut self, policy: Option<scry_core::ProxyPolicy>) {
        self.cli_proxy_override = policy;
    }

    /// Broadcasts each registered plugin's effective [`scry_core::ProxyPolicy`] (per-plugin
    /// override if set, else `cli_override` if set, else `network_proxy.global`).
    pub fn broadcast_proxy_policies(
        &mut self,
        network_proxy: &scry_core::NetworkProxySettings,
        cli_override: Option<&scry_core::ProxyPolicy>,
    ) {
        for entry in &mut self.entries {
            let effective = network_proxy.effective_for_plugin(entry.plugin.id(), cli_override);
            entry.plugin.on_proxy_policy_changed(effective);
        }
    }

    pub fn init_all(
        &mut self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) -> PluginTask<RouterMessage> {
        self.recompile_plugin_keybinds(shell_settings);
        let cli_override = self.cli_proxy_override.clone();
        let mut tasks = PluginTask::none();
        for entry in &mut self.entries {
            let mut ctx = profile.plugin_context_for(entry.plugin.id(), shell_settings);
            let effective = shell_settings
                .network_proxy
                .effective_for_plugin(entry.plugin.id(), cli_override.as_ref());
            ctx.proxy_policy = effective.clone();
            tasks.extend(entry.plugin.init_from_disk(&ctx));
            if let Some(cs) = entry.plugin.cookie_store() {
                cs.sync_shell_privacy_policy(shell_settings);
            }
            tasks.extend(entry.plugin.on_shell_settings_changed(shell_settings, None));
            entry.plugin.on_proxy_policy_changed(effective);
        }
        tasks
    }

    pub fn sync_shell_settings(&mut self, shell_settings: &ShellSettings) {
        let _ = self.sync_shell_settings_with_tasks(shell_settings, None);
    }

    pub fn sync_shell_settings_with_tasks(
        &mut self,
        shell_settings: &ShellSettings,
        active_tab: Option<TabId>,
    ) -> PluginTask<RouterMessage> {
        let cli_override = self.cli_proxy_override.clone();
        let mut tasks = PluginTask::none();
        for entry in &mut self.entries {
            if let Some(cs) = entry.plugin.cookie_store() {
                cs.sync_shell_privacy_policy(shell_settings);
            }
            tasks.extend(
                entry
                    .plugin
                    .on_shell_settings_changed(shell_settings, active_tab),
            );
            let effective = shell_settings
                .network_proxy
                .effective_for_plugin(entry.plugin.id(), cli_override.as_ref());
            entry.plugin.on_proxy_policy_changed(effective);
        }
        tasks
    }

    pub fn plugin_archive_screenshot_dir(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaStore,
    ) -> Option<std::path::PathBuf> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry
            .plugin
            .archive_screenshot_dir_erased(workspace, tab_id, route, media)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_plugin_screenshot(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        tab_id: TabId,
        scope: scry_core::ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        effective_theme: scry_core::CustomColors,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
        else {
            return Err(format!("Plugin '{plugin_id}' is not registered"));
        };
        entry.plugin.prepare_screenshot_erased(
            workspace,
            ctx,
            media,
            tab_id,
            scope,
            render_width_override,
            effective_theme,
        )
    }

    pub fn cli_subcommand_specs(&self) -> Vec<(&'static str, &'static [PluginCliSubcommand])> {
        self.entries
            .iter()
            .map(|e| (e.plugin.id(), e.plugin.cli_subcommands()))
            .collect()
    }

    pub fn claim_plugin_for_cli_url(
        &self,
        profile: &ShellProfile,
        url: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        explicit_config: Option<&std::path::Path>,
    ) -> Option<&'static str> {
        let reg_ids = self.registered_ids();
        for pid in shell_settings.effective_plugin_order(&reg_ids) {
            if !self.is_plugin_enabled(&pid, shell_settings, is_standalone) {
                continue;
            }
            if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid) {
                let mut probe_ctx = profile.plugin_context_for(&pid, shell_settings);
                if let Some(cfg) = explicit_config {
                    probe_ctx.config_file = cfg.to_path_buf();
                }
                if entry.plugin.claims_cli_url(&probe_ctx, url) {
                    return Some(entry.plugin.id());
                }
            }
        }
        None
    }

    pub fn format_help(&self, profile: &ShellProfile) -> String {
        format_runtime_shell_help(self, profile)
    }

    pub(crate) fn has_plugin(&self, plugin_id: &str) -> bool {
        self.entries.iter().any(|e| e.plugin.id() == plugin_id)
    }

    pub(crate) fn plugin_agent_ops(
        &self,
        plugin_id: &str,
    ) -> Option<Arc<dyn crate::plugin::PluginAgentOps>> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.agent_ops())
    }

    pub(crate) fn plugin_claims_cli_url(
        &self,
        plugin_id: &str,
        ctx: &PluginContext,
        url: &str,
    ) -> bool {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| e.plugin.claims_cli_url(ctx, url))
    }

    /// Headless `AgentBridge` fetch dispatching `url` to the first claiming enabled plugin
    /// (falling back to all enabled plugins with `agent_ops()` when no plugin claims `url`).
    pub fn agent_fetch(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        url: &str,
        opts: &crate::agent_bridge::AgentFetchOptions,
    ) -> Result<crate::agent_bridge::AgentDocument, String> {
        let plan = crate::agent_queries::plan_url_fetch_candidates(
            self,
            profile,
            shell_settings,
            url,
            "fetch",
        )?;
        crate::agent_queries::execute_fetch_candidates(&plan, url, "fetch", opts)
    }

    /// Headless `AgentBridge` search fanning out across enabled plugins (or a single `--plugin`).
    pub fn agent_search(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        opts: &crate::agent_bridge::AgentSearchOptions,
    ) -> Result<Vec<crate::agent_bridge::AgentSearchHit>, String> {
        let candidates = crate::agent_queries::plan_enabled_agent_ops(
            self,
            profile,
            shell_settings,
            opts.plugin.as_deref(),
        );
        crate::agent_queries::execute_search_candidates(&candidates, opts)
    }

    /// Headless `AgentBridge` cross-plugin archive listing (also reused by `scry://archive`).
    pub fn agent_list_archives(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        opts: &crate::agent_bridge::AgentArchiveListOptions,
    ) -> Result<Vec<crate::agent_bridge::AgentArchiveEntry>, String> {
        let candidates = crate::agent_queries::plan_enabled_agent_ops(
            self,
            profile,
            shell_settings,
            opts.plugin.as_deref(),
        );
        Ok(crate::agent_queries::execute_list_archives_candidates(
            &candidates,
            opts,
        ))
    }

    /// Off-thread version of [`Self::agent_list_archives`] returning a `'static` future that
    /// executes `PluginAgentOps` SQLite/disk queries inside `tokio::task::spawn_blocking`.
    pub fn spawn_list_archives_task(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        opts: crate::agent_bridge::AgentArchiveListOptions,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<Vec<crate::agent_bridge::AgentArchiveEntry>, String>,
                > + Send
                + 'static,
        >,
    > {
        let candidates = crate::agent_queries::plan_enabled_agent_ops(
            self,
            profile,
            shell_settings,
            opts.plugin.as_deref(),
        );
        Box::pin(async move {
            if candidates.is_empty() {
                return Ok(Vec::new());
            }
            crate::agent_queries::run_blocking_query("Archive query task", move || {
                Ok(crate::agent_queries::execute_list_archives_candidates(
                    &candidates,
                    &opts,
                ))
            })
            .await
        })
    }

    /// Off-thread version of [`Self::agent_search`] returning a `'static` future that
    /// executes `PluginAgentOps::agent_search` inside `tokio::task::spawn_blocking`.
    pub fn spawn_search_archives_task(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        opts: crate::agent_bridge::AgentSearchOptions,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<Vec<crate::agent_bridge::AgentSearchHit>, String>,
                > + Send
                + 'static,
        >,
    > {
        let candidates = crate::agent_queries::plan_enabled_agent_ops(
            self,
            profile,
            shell_settings,
            opts.plugin.as_deref(),
        );
        Box::pin(async move {
            if candidates.is_empty() {
                return Ok(Vec::new());
            }
            crate::agent_queries::run_blocking_query("Archive body search task", move || {
                crate::agent_queries::execute_search_candidates(&candidates, &opts)
            })
            .await
        })
    }

    /// Off-thread archive export returning a `'static` future that fetches the document via
    /// `PluginAgentOps::agent_fetch`, formats it as Markdown or JSON, and writes atomically
    /// via [`crate::verified_io::write_atomic_0600`].
    pub fn spawn_export_archive_task(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        url: String,
        format: crate::agent_bridge::ArchiveExportFormat,
        dest_path: std::path::PathBuf,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<std::path::PathBuf, String>>
                + Send
                + 'static,
        >,
    > {
        let plan = match crate::agent_queries::plan_url_fetch_candidates(
            self,
            profile,
            shell_settings,
            &url,
            "export",
        ) {
            Ok(p) => p,
            Err(err) => return Box::pin(async move { Err(err) }),
        };
        if plan.candidates.is_empty() {
            let err = format!("No enabled plugin claims URL '{url}' for export");
            return Box::pin(async move { Err(err) });
        }
        Box::pin(async move {
            crate::agent_queries::run_blocking_query("Archive export task", move || {
                crate::agent_queries::execute_export_archive(&plan, &url, format, &dest_path)
            })
            .await
        })
    }

    /// Off-thread archive entry deletion returning a `'static` future via `spawn_blocking`.
    pub fn spawn_delete_archive_task(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        site: String,
        container: String,
        thread_id: String,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'static>>
    {
        let planned = match crate::agent_queries::plan_plugin_ops_by_id(
            self,
            profile,
            shell_settings,
            plugin_id,
            "archive deletion",
        ) {
            Ok(p) => p,
            Err(err) => return Box::pin(async move { Err(err) }),
        };
        Box::pin(async move {
            crate::agent_queries::run_blocking_query("Archive delete task", move || {
                planned
                    .ops
                    .delete_archive_entry(&planned.ctx, &site, &container, &thread_id)
            })
            .await
        })
    }

    /// Off-thread archive rescan / DB rebuild returning a `'static` future via `spawn_blocking`.
    pub fn spawn_rescan_archive_task(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        clean_rebuild: bool,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'static>,
    > {
        let planned = match crate::agent_queries::plan_plugin_ops_by_id(
            self,
            profile,
            shell_settings,
            plugin_id,
            "archive rescan",
        ) {
            Ok(p) => p,
            Err(err) => return Box::pin(async move { Err(err) }),
        };
        Box::pin(async move {
            crate::agent_queries::run_blocking_query("Archive rescan task", move || {
                planned.ops.rescan_archive(&planned.ctx, clean_rebuild)
            })
            .await
        })
    }

    /// Headless `AgentBridge` verified single-media export dispatching `url` to the claiming plugin.
    pub fn agent_save_media(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        url: &str,
        post_id: Option<&str>,
        attachment_idx: usize,
        output: Option<&std::path::Path>,
    ) -> Result<crate::agent_bridge::AgentSaveMediaResult, String> {
        let (expanded, planned) = crate::agent_queries::plan_strict_url_owner(
            self,
            profile,
            shell_settings,
            url,
            "save-media",
        )?;
        planned
            .ops
            .agent_save_media(&planned.ctx, &expanded, post_id, attachment_idx, output)
    }

    /// Headless `AgentBridge` silent thread archiving dispatching `url` to the claiming plugin.
    pub fn agent_archive_thread(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        url: &str,
    ) -> Result<crate::agent_bridge::AgentArchiveEntry, String> {
        let (expanded, planned) = crate::agent_queries::plan_strict_url_owner(
            self,
            profile,
            shell_settings,
            url,
            "archive",
        )?;
        planned.ops.agent_archive_thread(&planned.ctx, &expanded)
    }

    /// Deletes a single archived entry owned by `plugin_id` (used by `scry://archive`).
    pub fn delete_archive_entry(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        site: &str,
        container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        let planned = crate::agent_queries::plan_plugin_ops_by_id(
            self,
            profile,
            shell_settings,
            plugin_id,
            "archive deletion",
        )?;
        planned
            .ops
            .delete_archive_entry(&planned.ctx, site, container, thread_id)
    }

    /// Returns enabled plugin `(id, display_name, supports_rescan)` tuples for `scry://archive` filter pills.
    pub fn archive_explorer_plugins(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) -> Vec<crate::shell_core::ArchivePluginEntry> {
        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        let mut out = Vec::new();
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, profile.is_standalone) {
                continue;
            }
            if let Some(slot) = self.entries.iter().find(|e| e.plugin.id() == pid) {
                out.push(crate::shell_core::ArchivePluginEntry {
                    id: pid,
                    display_name: slot.plugin.short_display_name().to_string(),
                    can_rescan: slot
                        .plugin
                        .agent_ops()
                        .is_some_and(|ops| ops.supports_archive_rescan()),
                });
            }
        }
        out
    }

    /// Triggers an on-disk archive rescan / clean DB rebuild on `plugin_id` (used by `scry://archive`).
    pub fn rescan_plugin_archive(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        clean_rebuild: bool,
    ) -> Result<String, String> {
        let planned = crate::agent_queries::plan_plugin_ops_by_id(
            self,
            profile,
            shell_settings,
            plugin_id,
            "archive rescan",
        )?;
        planned.ops.rescan_archive(&planned.ctx, clean_rebuild)
    }

    pub fn execute_shell_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        if subcommand == "download" {
            return self.execute_shell_download_cli(profile, shell_settings, args);
        }
        if subcommand == "export" || scry_core::is_agent_bridge_cli_subcommand(subcommand) {
            return crate::agent_bridge::execute_agent_cli_subcommand(
                self,
                profile,
                shell_settings,
                subcommand,
                args,
            );
        }
        if subcommand != "import-cookies" {
            eprintln!("Unknown shell subcommand: {subcommand}");
            return Err(1);
        }
        let parsed = match crate::cookies::parse_import_cookies_cli_args(args, true) {
            Ok(p) => p,
            Err(err) => {
                eprintln!("Error: {err}");
                eprintln!(
                    "Usage: {} import-cookies {}",
                    profile.app_id,
                    crate::cookies::IMPORT_COOKIES_SYNOPSIS
                );
                return Err(1);
            }
        };
        if parsed.help_requested {
            println!(
                "Usage: {} import-cookies {}",
                profile.app_id,
                crate::cookies::IMPORT_COOKIES_SYNOPSIS
            );
            return Ok(());
        }

        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        let mut targets: Vec<crate::cookies::CookieCliTarget> = Vec::new();
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, profile.is_standalone) {
                continue;
            }
            let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            let specs = entry.plugin.cookie_domains();
            if specs.is_empty() && entry.plugin.cookie_store().is_none() {
                continue;
            }
            let ctx = profile.plugin_context_for(&pid, shell_settings);
            let cookie_path = ctx.plugin_data_dir.join("cookies.json");
            let legacy_fallback = specs
                .first()
                .map(|s| s.primary_domain.as_str())
                .unwrap_or("");
            let store = crate::cookies::SharedCookieStore::load_from_path(
                &cookie_path,
                legacy_fallback,
                &specs,
            );
            store.sync_shell_privacy_policy(shell_settings);
            targets.push(crate::cookies::CookieCliTarget {
                plugin_id: pid,
                store,
                domain_specs: specs,
            });
        }

        let summary = match crate::cookies::execute_import_cookies_cli_on_targets(
            &parsed,
            &shell_settings.cookie_import_source,
            profile.is_sandboxed,
            false,
            &targets,
        ) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("Error: {err}");
                return Err(1);
            }
        };

        for diag in &summary.diagnostics {
            eprintln!("Note: {diag}");
        }
        if summary.imported_count == 0 {
            eprintln!("No matching cookies found to import.");
            return Err(1);
        }
        println!(
            "Imported {} cookie update(s) across {} plugin store(s).",
            summary.imported_count,
            summary.updated_files.len()
        );
        Ok(())
    }

    fn execute_shell_download_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        args: &[String],
    ) -> Result<(), i32> {
        let mut target_url: Option<&str> = None;
        let mut explicit_config: Option<std::path::PathBuf> = None;
        let mut idx = 0usize;
        while idx < args.len() {
            match args[idx].as_str() {
                "-h" | "--help" | "help" => {
                    println!("Usage: {} download <URL> [ARGS...]", profile.app_id);
                    return Ok(());
                }
                "-c" | "--config" => {
                    if let Some(cfg) = args.get(idx + 1) {
                        explicit_config = Some(std::path::PathBuf::from(cfg));
                        idx += 1;
                    }
                }
                "-d" | "--directory" | "--dir" | "-o" | "--output" => {
                    if args.get(idx + 1).is_some() {
                        idx += 1;
                    }
                }
                "--" => {
                    if target_url.is_none()
                        && let Some(pos) = args.get(idx + 1)
                    {
                        target_url = Some(pos.as_str());
                    }
                    break;
                }
                flag if flag.starts_with('-') => {}
                positional => {
                    if target_url.is_none() {
                        target_url = Some(positional);
                    }
                }
            }
            idx += 1;
        }

        let Some(url) = target_url else {
            eprintln!(
                "Error: Missing <URL> argument. Usage: {} download <URL> [ARGS...]",
                profile.app_id
            );
            return Err(1);
        };

        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, profile.is_standalone) {
                continue;
            }
            let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            if !entry
                .plugin
                .cli_subcommands()
                .iter()
                .any(|s| s.name == "download")
            {
                continue;
            }
            let mut probe_ctx = profile.plugin_context_for(&pid, shell_settings);
            if let Some(ref cfg) = explicit_config {
                probe_ctx.config_file = cfg.clone();
            }
            if entry.plugin.claims_cli_url(&probe_ctx, url) {
                return self.execute_plugin_cli(profile, shell_settings, &pid, "download", args);
            }
        }

        eprintln!("Error: No enabled plugin claimed download URL '{url}'");
        Err(1)
    }

    pub fn execute_plugin_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id) else {
            return Err(1);
        };
        let ctx = profile.plugin_context_for(plugin_id, shell_settings);
        entry.plugin.execute_cli(&ctx, subcommand, args)
    }

    /// Parses and executes headless CLI flags (`--help`, `--profile-dir`, `--no-ipc`) and plugin
    /// subcommands without requiring any GUI toolkit crate.
    ///
    /// Returns `Ok(Some(help_text))` for `--help`, `Ok(None)` when a plugin subcommand succeeded,
    /// or `Err((exit_code, formatted_error))` on invalid arguments, subcommand failure, or when
    /// a GUI launch is requested in a headless build.
    pub fn dispatch_headless_cli_args(
        &self,
        profile: ShellProfile,
        raw_args: &[String],
    ) -> Result<Option<String>, (i32, String)> {
        match resolve_and_dispatch_cli(self, profile, raw_args)? {
            RuntimeCliOutcome::Help(help) => Ok(Some(help)),
            RuntimeCliOutcome::SubcommandExecuted => Ok(None),
            RuntimeCliOutcome::KeybindsExportPng { .. } => Err((
                1,
                format!("Error: {NO_UI_FRONTEND_ERROR} (keybinds --png requires a GUI frontend)\n"),
            )),
            RuntimeCliOutcome::GuiLaunch { profile, .. } => Err((
                1,
                format!(
                    "Error: {NO_UI_FRONTEND_ERROR}\n{}",
                    self.format_help(&profile)
                ),
            )),
        }
    }

    /// Constructs a single-plugin [`RuntimeRouter`] hosting `plugin`.
    pub fn standalone<P: PluginCore>(plugin: P) -> Self {
        Self::new().with_plugin(plugin)
    }

    /// Unified headless entry point for binaries compiled with `--no-default-features` (zero UI
    /// toolkit features enabled).
    pub fn run_headless(profile: ShellProfile, build_router: impl FnOnce() -> Self) {
        crate::init_shell_tracing(&profile, &[]);
        let raw_args: Vec<String> = std::env::args().skip(1).collect();
        let router = build_router();
        match router.dispatch_headless_cli_args(profile, &raw_args) {
            Ok(Some(help)) => print!("{help}"),
            Ok(None) => {}
            Err((code, msg)) => {
                if !msg.is_empty() {
                    eprintln!("{msg}");
                }
                std::process::exit(code);
            }
        }
    }

    /// Concise headless entry point for single-plugin standalone binaries (`scry-chan`, `scry-x`)
    /// compiled with `--no-default-features`.
    pub fn run_headless_standalone<P: PluginCore>(
        profile: ShellProfile,
        build_plugin: impl FnOnce() -> P,
    ) {
        Self::run_headless(profile, || Self::standalone(build_plugin()));
    }

    pub fn save_plugin_settings(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) {
        self.save_plugin_settings_with_writer(plugin_id, profile, shell_settings, |path, json| {
            persist_file_atomic_nonblocking(
                path.to_path_buf(),
                json.to_string(),
                profile.is_sandboxed,
            );
        });
    }

    pub fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&Path, &str),
    ) {
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id)
            && let Some(json) = entry.plugin.serialize_exported_settings()
        {
            let ctx = profile.plugin_context_for(plugin_id, shell_settings);
            write_file(&ctx.config_file, &json);
        }
    }

    pub fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        let mut map = HashMap::new();
        for entry in &self.entries {
            if let Some(val) = entry.plugin.export_settings_value() {
                map.insert(entry.plugin.id().to_string(), val);
            }
        }
        map
    }

    pub fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&Path, &str),
    ) -> Result<usize, String> {
        for entry in &self.entries {
            if let Some(val) = plugins.get(entry.plugin.id()) {
                entry.plugin.validate_settings_value(val)?;
            }
        }
        let mut applied = 0usize;
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            if let Some(val) = plugins.get(pid) {
                let ctx = profile.plugin_context_for(pid, shell_settings);
                entry.plugin.apply_imported_settings_in_memory(val)?;
                if let Some(json) = entry.plugin.serialize_exported_settings() {
                    write_file(&ctx.config_file, &json);
                }
                applied += 1;
            }
        }
        Ok(applied)
    }

    pub fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&Path, &str),
    ) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return false;
        };
        let ctx = profile.plugin_context_for(plugin_id, shell_settings);
        entry.plugin.apply_default_settings_in_memory();
        if let Some(json) = entry.plugin.serialize_exported_settings() {
            write_file(&ctx.config_file, &json);
        }
        true
    }

    pub fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&Path, &str),
    ) {
        for entry in &mut self.entries {
            let ctx = profile.plugin_context_for(entry.plugin.id(), shell_settings);
            entry.plugin.apply_default_settings_in_memory();
            if let Some(json) = entry.plugin.serialize_exported_settings() {
                write_file(&ctx.config_file, &json);
            }
        }
    }

    pub fn is_tab_private_in(&self, plugin_id: &str, tab_id: TabId) -> bool {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| e.plugin.is_tab_private(tab_id))
    }

    pub fn is_tab_private_any(&self, tab_id: TabId) -> bool {
        self.entries
            .iter()
            .any(|e| e.plugin.is_tab_private(tab_id))
    }

    pub fn recompile_plugin_keybinds(&mut self, shell_settings: &ShellSettings) {
        let empty = HashMap::new();
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            let specs = entry.plugin.keybind_specs();
            let overrides = shell_settings.plugin_keybinds.get(pid).unwrap_or(&empty);
            entry.compiled_keybinds = CompiledPluginKeybinds::compile(&specs, overrides);
            entry.compiled_scoped_keybinds =
                scry_core::CompiledScopedKeybinds::compile(&specs, overrides);
        }
    }

    pub fn compiled_keybinds_for(&self, plugin_id: &str) -> Option<&CompiledPluginKeybinds> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| &e.compiled_keybinds)
    }

    pub fn compiled_scoped_keybinds_for(
        &self,
        plugin_id: &str,
    ) -> Option<&scry_core::CompiledScopedKeybinds> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| &e.compiled_scoped_keybinds)
    }

    pub fn compiled_tab_keybinds_for(&self, plugin_id: &str) -> Option<&CompiledPluginKeybinds> {
        self.compiled_scoped_keybinds_for(plugin_id)
            .map(|s| &s.tab_map)
    }

    pub fn compiled_panel_keybinds_for(
        &self,
        plugin_id: &str,
        panel_key: &str,
    ) -> Option<&CompiledPluginKeybinds> {
        self.compiled_scoped_keybinds_for(plugin_id)
            .and_then(|s| s.panel_maps.get(panel_key))
    }

    pub fn plugin_supports_shared_stream_keybinds(&self, plugin_id: &str) -> bool {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| e.plugin.supports_shared_stream_keybinds())
    }

    pub fn has_focused_custom_control(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        active_tab: Option<TabId>,
        media: &MediaStore,
    ) -> bool {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| e.plugin.has_focused_custom_control_erased(workspace, active_tab, media))
    }

    pub fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.keybind_specs())
            .unwrap_or_default()
    }

    pub fn keybind_collisions(
        &self,
        shell_compiled: &CompiledKeybinds<ShellCommand>,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<KeybindCollision> {
        let mut all = Vec::new();
        for entry in &self.entries {
            if !self.is_plugin_enabled(entry.plugin.id(), shell_settings, is_standalone) {
                continue;
            }
            all.extend(
                entry
                    .compiled_keybinds
                    .detect_shell_collisions(entry.plugin.id(), shell_compiled),
            );
        }
        all
    }

    pub fn settings_summaries(
        &self,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        let mut out = Vec::new();
        for pid in ordered {
            let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            let sections = entry
                .plugin
                .settings_sections()
                .into_iter()
                .map(|s| (s.id, s.label))
                .collect();
            out.push(PluginSettingsSummary {
                plugin_id: pid.clone(),
                plugin_name: entry.plugin.name().to_string(),
                short_name: entry.plugin.short_display_name().to_string(),
                description: entry.plugin.description().to_string(),
                enabled: self.is_plugin_enabled(&pid, shell_settings, is_standalone),
                sections,
                keybind_specs: entry.plugin.keybind_specs(),
            });
        }
        out
    }

    pub fn active_plugin_for_settings_section<'a>(
        &'a self,
        active_section: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(&'a str, &'a str)> {
        let pid = active_section
            .split_once(':')
            .map(|(p, _)| p)
            .unwrap_or(active_section);
        let entry = self.entries.iter().find(|e| e.plugin.id() == pid)?;
        if !self.is_plugin_enabled(pid, shell_settings, is_standalone) {
            return None;
        }
        if entry.plugin.settings_sections().is_empty() {
            return None;
        }
        Some((entry.plugin.id(), entry.plugin.name()))
    }

    pub fn plugin_settings_sections(&self, plugin_id: &str) -> Vec<PluginSettingsSection> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.settings_sections())
            .unwrap_or_default()
    }

    pub fn plugin_settings_section_spec(
        &self,
        active_section: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<SettingsSectionSpec<RouterMessage>> {
        if let Some((pid, sec_id)) = active_section.split_once(':') {
            if !self.is_plugin_enabled(pid, shell_settings, is_standalone) {
                return None;
            }
            let entry = self.entries.iter().find(|e| e.plugin.id() == pid)?;
            return Some(entry.plugin.settings_section_spec_erased(sec_id));
        }
        let entry = self
            .entries
            .iter()
            .find(|e| e.plugin.id() == active_section)?;
        if !self.is_plugin_enabled(active_section, shell_settings, is_standalone) {
            return None;
        }
        let first_sec = entry.plugin.settings_sections().into_iter().next()?;
        Some(entry.plugin.settings_section_spec_erased(&first_sec.id))
    }

    pub fn default_tree(&mut self, is_standalone: bool) -> TabTree<PluginRoute> {
        let mut tree = TabTree::new();
        if !self.initial_routes.is_empty() {
            let mut added_ids: Vec<TabId> = Vec::new();
            let initial = self.initial_routes.clone();
            for (parent_idx, title, route) in initial {
                let parent = parent_idx.and_then(|idx| added_ids.get(idx).copied());
                let id = tree.add_tab(parent, title, ShellTabKind::View(route));
                added_ids.push(id);
            }
            if let Some(&first) = added_ids.first() {
                tree.select_tab(first);
            }
            return tree;
        }

        if is_standalone
            && let Some(first_entry) = self.entries.first()
        {
            let defaults = first_entry.plugin.standalone_default_tabs_erased();
            if !defaults.is_empty() {
                let mut first_id = None;
                for (title, route) in defaults {
                    let id = tree.add_tab(None, title, ShellTabKind::View(route));
                    if first_id.is_none() {
                        first_id = Some(id);
                    }
                }
                if let Some(fid) = first_id {
                    tree.select_tab(fid);
                }
                return tree;
            }
        }

        tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        tree
    }

    pub fn parse_system_settings_url(input: &str) -> Option<PluginRoute> {
        let trimmed = input.trim();
        if trimmed.eq_ignore_ascii_case("scry://settings")
            || trimmed.eq_ignore_ascii_case("scry://settings/")
            || trimmed.eq_ignore_ascii_case("about:preferences")
            || trimmed.eq_ignore_ascii_case("about:settings")
        {
            return Some(PluginRoute::settings(None));
        }
        const PREFIX: &str = "scry://settings/";
        if let Some(head) = trimmed.get(..PREFIX.len())
            && head.eq_ignore_ascii_case(PREFIX)
            && let Some(rest) = trimmed.get(PREFIX.len()..)
        {
            let sec = rest.trim_matches('/');
            return Some(PluginRoute::settings(if sec.is_empty() {
                None
            } else {
                Some(sec)
            }));
        }
        None
    }

    pub fn parse_system_archive_url(input: &str) -> Option<PluginRoute> {
        let trimmed = input.trim();
        let (path_part, query_part) = match trimmed.split_once('?') {
            Some((p, q)) => (p.trim(), Some(q.trim())),
            None => (trimmed, None),
        };
        let mut site: Option<String> = None;
        let mut container: Option<String> = None;
        let mut query_plugin: Option<String> = None;
        if let Some(q) = query_part {
            for pair in q.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    let val = v.trim();
                    if val.is_empty() {
                        continue;
                    }
                    if k.eq_ignore_ascii_case("plugin") {
                        query_plugin = Some(val.to_string());
                    } else if k.eq_ignore_ascii_case("site") {
                        site = Some(val.to_string());
                    } else if k.eq_ignore_ascii_case("container") || k.eq_ignore_ascii_case("board") {
                        container = Some(val.to_string());
                    }
                }
            }
        }
        if path_part.eq_ignore_ascii_case("scry://archive")
            || path_part.eq_ignore_ascii_case("scry://archive/")
            || path_part.eq_ignore_ascii_case("scry://archives")
            || path_part.eq_ignore_ascii_case("scry://archives/")
            || path_part.eq_ignore_ascii_case("about:archive")
            || path_part.eq_ignore_ascii_case("about:archives")
            || path_part.eq_ignore_ascii_case("archive")
            || path_part.eq_ignore_ascii_case("archives")
        {
            return Some(PluginRoute::archive_filtered(
                query_plugin.as_deref(),
                site.as_deref(),
                container.as_deref(),
            ));
        }
        for prefix in ["scry://archive/", "scry://archives/"] {
            if let Some(head) = path_part.get(..prefix.len())
                && head.eq_ignore_ascii_case(prefix)
                && let Some(rest) = path_part.get(prefix.len()..)
            {
                let plug = rest.trim_matches('/');
                let eff_plug = if plug.is_empty() {
                    query_plugin.as_deref()
                } else {
                    Some(plug)
                };
                return Some(PluginRoute::archive_filtered(
                    eff_plug,
                    site.as_deref(),
                    container.as_deref(),
                ));
            }
        }
        let is_archive_tail = |s: &str| {
            s.eq_ignore_ascii_case("archive") || s.eq_ignore_ascii_case("archives")
        };
        let is_valid_board = |b: &str| {
            !b.is_empty()
                && !b.contains(':')
                && b.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        };

        // Shorthand `chan://archive(s)`, `chan://{board}/archive(s)` (ASCII case-insensitive).
        if let Some(head) = path_part.get(..7)
            && head.eq_ignore_ascii_case("chan://")
            && let Some(rest) = path_part.get(7..)
        {
            let trimmed_rest = rest.trim_matches('/');
            if is_archive_tail(trimmed_rest) {
                return Some(PluginRoute::archive_filtered(
                    Some("chan"),
                    site.as_deref(),
                    container.as_deref(),
                ));
            }
            if let Some((board, tail)) = trimmed_rest.split_once('/')
                && is_archive_tail(tail)
                && is_valid_board(board)
            {
                return Some(PluginRoute::archive_filtered(
                    Some("chan"),
                    site.as_deref(),
                    Some(board),
                ));
            }
        }

        // Full HTTP(S) chan board archive URLs (e.g. `https://boards.4chan.org/g/archive`,
        // `https://8chan.moe/v/archive`).
        let http_rest = path_part
            .get(..8)
            .filter(|h| h.eq_ignore_ascii_case("https://"))
            .and_then(|_| path_part.get(8..))
            .or_else(|| {
                path_part
                    .get(..7)
                    .filter(|h| h.eq_ignore_ascii_case("http://"))
                    .and_then(|_| path_part.get(7..))
            });
        if let Some(rest) = http_rest
            && let Some((host, path)) = rest.split_once('/')
        {
            let mapped_site = if host.eq_ignore_ascii_case("boards.4chan.org")
                || host.eq_ignore_ascii_case("boards.4channel.org")
                || host.eq_ignore_ascii_case("4chan.org")
            {
                Some("4chan")
            } else if host.eq_ignore_ascii_case("8chan.moe")
                || host.eq_ignore_ascii_case("8chan.se")
                || host.eq_ignore_ascii_case("8chan.cc")
            {
                Some("8chan.moe")
            } else {
                None
            };
            if let Some(canonical_site) = mapped_site {
                let p = path.trim_matches('/');
                if is_archive_tail(p) {
                    return Some(PluginRoute::archive_filtered(
                        Some("chan"),
                        Some(canonical_site),
                        container.as_deref(),
                    ));
                }
                if let Some((board, tail)) = p.split_once('/')
                    && is_archive_tail(tail)
                    && is_valid_board(board)
                {
                    return Some(PluginRoute::archive_filtered(
                        Some("chan"),
                        Some(canonical_site),
                        Some(board),
                    ));
                }
            }
        }

        // Bare board archive shorthand (`/{board}/archive(s)` or `{board}/archive(s)`).
        let no_leading = path_part.trim_matches('/');
        if let Some((board, tail)) = no_leading.split_once('/')
            && is_archive_tail(tail)
            && is_valid_board(board)
        {
            return Some(PluginRoute::archive_filtered(
                Some("chan"),
                site.as_deref(),
                Some(board),
            ));
        }
        None
    }

    pub fn parse_url(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(NavAction<PluginRoute>, PluginTask<RouterMessage>)> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let expanded = shell_settings.expand_short_protocol(trimmed);
        let effective = expanded.as_deref().unwrap_or(trimmed);

        if let Some(settings_route) = Self::parse_system_settings_url(effective) {
            return Some((
                NavAction::FocusOrOpen {
                    route: settings_route,
                    title: "Settings".to_string(),
                    focus: true,
                },
                PluginTask::none(),
            ));
        }

        if let Some(archive_route) = Self::parse_system_archive_url(effective) {
            return Some((
                NavAction::FocusOrOpen {
                    route: archive_route,
                    title: "Archives".to_string(),
                    focus: true,
                },
                PluginTask::none(),
            ));
        }

        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, is_standalone) {
                continue;
            }
            let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            let same_plugin_active = active_route.filter(|r| r.plugin_id == pid);
            if let Some(res) = entry
                .plugin
                .parse_url_erased(effective, same_plugin_active, is_private)
            {
                return Some(res);
            }
        }
        None
    }

    pub fn routes_match(&self, a: &PluginRoute, b: &PluginRoute) -> bool {
        if (a.is_settings() && b.is_settings()) || (a.is_archive() && b.is_archive()) {
            return true;
        }
        if a.plugin_id != b.plugin_id {
            return false;
        }
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == a.plugin_id) {
            entry.plugin.routes_match_erased(a, b)
        } else {
            a == b
        }
    }

    pub fn dispatch_event(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        event: PluginEvent<PluginRoute>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        self.dispatch_event_with_meta(workspace, plugin_id, ctx, media, event)
            .0
    }

    pub fn dispatch_event_with_meta(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        event: PluginEvent<PluginRoute>,
    ) -> (PluginOutcome<PluginRoute, RouterMessage>, Option<TabId>) {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return (PluginOutcome::none(), None);
        };
        entry
            .plugin
            .dispatch_event_erased(workspace, ctx, media, event)
    }

    pub fn dispatch_input(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let entry = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id)?;
        entry
            .plugin
            .dispatch_input_erased(workspace, ctx, media, input)
    }

    pub fn update_plugin(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        msg: RouterMessage,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == msg.plugin_id)
        else {
            return PluginOutcome::none();
        };
        let mut out = entry
            .plugin
            .update_erased(workspace, ctx, media, msg.payload);
        if !self.pending_history_scrolls.is_empty() {
            let matching_tabs: Vec<TabId> = self
                .pending_history_scrolls
                .keys()
                .copied()
                .filter(|tid| {
                    workspace
                        .get_tab(*tid)
                        .and_then(|n| n.kind.as_view())
                        .is_some_and(|r| r.plugin_id == msg.plugin_id)
                })
                .collect();
            for tid in matching_tabs {
                let already_scrolled = self
                    .tab_scroll_restore_for_plugin(workspace, &msg.plugin_id, tid, media)
                    .is_some_and(|(_, y)| y > 1.0);
                if already_scrolled || out.scroll_intents.iter().any(|i| i.tab_id == tid) {
                    self.pending_history_scrolls.remove(&tid);
                } else {
                    let tab_hydrated = out.title_updates.iter().any(|(id, _)| *id == tid)
                        || out.badge_updates.iter().any(|(id, _)| *id == tid);
                    if tab_hydrated
                        && let Some((scroller, restored_y)) =
                            self.pending_history_scrolls.remove(&tid)
                    {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id: tid,
                            scroller,
                            op: ScrollOp::ScrollToY(restored_y),
                        });
                    }
                }
            }
        }
        out
    }

    pub fn send_plugin_message<P: RegisteredPluginTypes>(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        plugin_id: &str,
        msg: P::Message,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        self.update_plugin(workspace, ctx, media, RouterMessage::new(plugin_id, msg))
    }

    pub fn last_clipboard_payload(&self) -> Option<&ClipboardPayload> {
        self.last_clipboard_payload.as_ref()
    }

    /// Executes toolkit-free side effects (`clipboard_write`, `clipboard_reads`, sandboxed
    /// `file_dialogs`, headless `screenshot_requests`, and `save_settings`) in headless tests/CLI.
    pub fn apply_headless_effects(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        profile: &ShellProfile,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) {
        if let Some(payload) = outcome.clipboard_write {
            self.last_clipboard_payload = Some(payload);
        }
        let mut followups = Vec::new();
        for read_req in outcome.clipboard_reads {
            let data = self.resolve_headless_clipboard_read(read_req.kind);
            followups.push((read_req.on_read)(data));
        }
        let _ = profile.is_sandboxed;
        for dialog_req in outcome.file_dialogs {
            // Headless RuntimeRouter has no native OS modal dialog backend; resolve to None.
            followups.push((dialog_req.on_picked)(None));
        }
        for shot_req in outcome.screenshot_requests {
            followups.push((shot_req.on_complete)(Err(
                "Screenshot rasterizer not implemented for headless RuntimeRouter".to_string(),
            )));
        }
        for msg in followups {
            let next_out = self.update_plugin(workspace, ctx, media, msg);
            if next_out.clipboard_write.is_some()
                || !next_out.clipboard_reads.is_empty()
                || !next_out.file_dialogs.is_empty()
                || !next_out.screenshot_requests.is_empty()
            {
                self.apply_headless_effects(workspace, ctx, media, profile, next_out);
            }
        }
    }

    fn resolve_headless_clipboard_read(&self, kind: ClipboardReadKind) -> ClipboardReadData {
        let Some(ref last) = self.last_clipboard_payload else {
            return ClipboardReadData::default();
        };
        match (kind, last) {
            (ClipboardReadKind::Text | ClipboardReadKind::TextOrImage, ClipboardPayload::Text(s)) => {
                ClipboardReadData {
                    text: Some(s.clone()),
                    ..Default::default()
                }
            }
            (ClipboardReadKind::Files, ClipboardPayload::Files(files)) => ClipboardReadData {
                files: files.clone(),
                ..Default::default()
            },
            (
                ClipboardReadKind::Image | ClipboardReadKind::TextOrImage,
                ClipboardPayload::RgbaImage {
                    width,
                    height,
                    rgba,
                },
            ) => {
                let png = image::RgbaImage::from_raw(*width, *height, (**rgba).clone()).and_then(
                    |img| {
                        let mut buf = Vec::new();
                        image::DynamicImage::ImageRgba8(img)
                            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
                            .ok()?;
                        Some(buf)
                    },
                );
                ClipboardReadData {
                    image_png: png,
                    ..Default::default()
                }
            }
            _ => ClipboardReadData::default(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Queries the owning plugin's saved scroll position for `tab_id` (used to stamp
    /// `RouteHistoryEntry::scroll_y_px` before stepping Back/Forward).
    pub fn tab_scroll_restore_for_plugin(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        tab_id: TabId,
        media: &mut MediaStore,
    ) -> Option<(StreamScrollerKind, f32)> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.tab_scroll_restore_erased(workspace, media, tab_id))
    }

    /// Queries the current tab's saved scroll position by resolving its owning plugin from `workspace`.
    pub fn tab_scroll_restore_y(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        media: &mut MediaStore,
    ) -> Option<f32> {
        let plugin_id = workspace.get_tab(tab_id).and_then(|n| match &n.kind {
            ShellTabKind::View(r) if r.plugin_id != SYSTEM_PLUGIN_ID => Some(r.plugin_id.clone()),
            _ => None,
        })?;
        self.tab_scroll_restore_for_plugin(workspace, &plugin_id, tab_id, media)
            .map(|(_, y)| y)
    }

    pub fn reconcile(
        &mut self,
        workspace: &ShellWorkspace,
        fx: &WorkspaceEffects<RuntimeWindowId, PluginRoute>,
        modifiers: KeyModifiers,
        media: &mut MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        self.reconcile_detailed(
            workspace,
            fx,
            modifiers,
            media,
            shell_settings,
            is_standalone,
        )
        .into_iter()
        .map(|step| (step.plugin_id, step.outcome))
        .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_detailed(
        &mut self,
        workspace: &ShellWorkspace,
        fx: &WorkspaceEffects<RuntimeWindowId, PluginRoute>,
        modifiers: KeyModifiers,
        media: &mut MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<ReconciledPluginStep> {
        self.reconcile_detailed_with_container_filter(
            workspace,
            fx,
            modifiers,
            media,
            shell_settings,
            is_standalone,
            |_| true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_detailed_with_container_filter(
        &mut self,
        workspace: &ShellWorkspace,
        fx: &WorkspaceEffects<RuntimeWindowId, PluginRoute>,
        modifiers: KeyModifiers,
        media: &mut MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        mut allow_custom_container: impl FnMut(&str) -> bool,
    ) -> Vec<ReconciledPluginStep> {
        let mut steps: Vec<ReconciledPluginStep> = Vec::new();
        let make_ctx = |wid_opt: Option<RuntimeWindowId>| -> PluginUpdateContext {
            let eff_wid = wid_opt
                .filter(|w| workspace.contains_window(*w))
                .or_else(|| workspace.focused_id());
            let (active_tab, is_private, window_size) = eff_wid
                .and_then(|w| workspace.window(w))
                .map(|win| {
                    let act = win.active_tab_id();
                    let priv_flag = win.tab_tree().is_private_context(act);
                    let sz = Size2D::new(win.geometry.width, win.geometry.height);
                    (act, priv_flag, sz)
                })
                .unwrap_or((None, false, Size2D::new(1280.0, 840.0)));
            PluginUpdateContext {
                active_tab,
                is_private,
                current_window: eff_wid,
                window_size,
                modifiers,
                post_font_size: shell_settings.post_font_size,
                timestamp_display_mode: shell_settings.timestamp_display_mode,
            }
        };

        for (tid, maybe_route, is_priv) in &fx.stashed_tabs {
            if *is_priv {
                self.last_clipboard_payload = None;
            }
            if let Some(r) = maybe_route {
                for entry in &mut self.entries {
                    if entry.plugin.id() == r.plugin_id {
                        entry.plugin.stash_tab(*tid, *is_priv);
                    } else if *is_priv {
                        entry.plugin.notify_private_tab_closed(*tid);
                    }
                }
            } else {
                for entry in &mut self.entries {
                    entry.plugin.stash_tab(*tid, *is_priv);
                }
            }
        }

        for &tid in &fx.discarded_tabs {
            for entry in &mut self.entries {
                entry.plugin.remove_tab(tid);
            }
        }

        for (wid, tid, route, is_priv) in &fx.restored_tabs {
            if route.plugin_id == SYSTEM_PLUGIN_ID {
                continue;
            }
            let mut ctx = make_ctx(Some(*wid));
            ctx.is_private = *is_priv;
            let event = PluginEvent::TabRestored {
                tab_id: *tid,
                route: route.clone(),
                is_private: *is_priv,
            };
            let (out, tab_reset) = self.dispatch_event_with_meta(
                workspace,
                &route.plugin_id,
                ctx,
                media,
                event.clone(),
            );
            steps.push(ReconciledPluginStep {
                plugin_id: route.plugin_id.clone(),
                ctx,
                event: Some(event),
                tab_reset,
                outcome: out,
            });
        }

        let live_private = workspace.all_private_live_tab_ids();
        for entry in &mut self.entries {
            entry.plugin.sync_live_private_tabs(&live_private);
        }

        if fx.closed_history_changed || !fx.stashed_tabs.is_empty() || !fx.discarded_tabs.is_empty()
        {
            let retained = workspace.retained_closed_tab_ids();
            for entry in &mut self.entries {
                entry.plugin.prune_closed(&retained);
            }
        }

        if fx.all_private_closed {
            self.last_clipboard_payload = None;
            media.clear_private();
            let ctx = make_ctx(None);
            for entry in &mut self.entries {
                let pid = entry.plugin.id().to_string();
                let out = entry.plugin.purge_all_private(workspace, ctx, media);
                steps.push(ReconciledPluginStep {
                    plugin_id: pid,
                    ctx,
                    event: None,
                    tab_reset: None,
                    outcome: out,
                });
            }
        }

        if !fx.session_loaded_windows.is_empty() {
            let ctx = make_ctx(fx.session_loaded_windows.first().copied());
            for entry in &mut self.entries {
                let pid = entry.plugin.id();
                let mut matching: Vec<(TabId, PluginRoute, TabBadge, bool)> = Vec::new();
                for &wid in &fx.session_loaded_windows {
                    if let Some(win) = workspace.window(wid) {
                        let tree = win.tab_tree();
                        for (&tid, node) in &tree.nodes {
                            if let ShellTabKind::View(route) = &node.kind
                                && route.plugin_id == pid
                            {
                                let is_priv = tree.is_private_window || node.is_private;
                                matching.push((tid, route.clone(), node.badge.clone(), is_priv));
                            }
                        }
                    }
                }
                if !matching.is_empty() {
                    let event = PluginEvent::SessionTreeLoaded(matching);
                    let (out, tab_reset) =
                        entry
                            .plugin
                            .dispatch_event_erased(workspace, ctx, media, event.clone());
                    steps.push(ReconciledPluginStep {
                        plugin_id: pid.to_string(),
                        ctx,
                        event: Some(event),
                        tab_reset,
                        outcome: out,
                    });
                }
            }
        }

        for (wid, tid, route, is_priv) in &fx.background_opened_tabs {
            for entry in &mut self.entries {
                if entry.plugin.id() != route.plugin_id {
                    entry.plugin.remove_tab(*tid);
                }
            }
            if route.plugin_id == SYSTEM_PLUGIN_ID
                || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
            {
                continue;
            }
            let mut ctx = make_ctx(Some(*wid));
            ctx.is_private = *is_priv;
            let event = PluginEvent::TabOpenedBackground {
                tab_id: *tid,
                route: route.clone(),
                is_private: *is_priv,
            };
            let (out, tab_reset) = self.dispatch_event_with_meta(
                workspace,
                &route.plugin_id,
                ctx,
                media,
                event.clone(),
            );
            steps.push(ReconciledPluginStep {
                plugin_id: route.plugin_id.clone(),
                ctx,
                event: Some(event),
                tab_reset,
                outcome: out,
            });
        }

        for (wid, tid, kind, is_priv) in &fx.activated_tabs {
            let mut ctx = make_ctx(Some(*wid));
            ctx.active_tab = Some(*tid);
            ctx.is_private = *is_priv;
            match kind {
                ShellTabKind::View(route) => {
                    for entry in &mut self.entries {
                        if entry.plugin.id() != route.plugin_id {
                            entry.plugin.remove_tab(*tid);
                        }
                    }
                    if route.plugin_id != SYSTEM_PLUGIN_ID
                        && self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
                    {
                        let event = PluginEvent::TabActivated {
                            tab_id: *tid,
                            route: route.clone(),
                            is_private: *is_priv,
                        };
                        let (mut out, tab_reset) = self.dispatch_event_with_meta(
                            workspace,
                            &route.plugin_id,
                            ctx,
                            media,
                            event.clone(),
                        );
                        self.pending_history_scrolls.remove(tid);
                        if let Some(&(_, restored_y)) = fx
                            .restored_history_scrolls
                            .iter()
                            .find(|(id, y)| *id == *tid && y.is_finite() && *y > 0.0)
                        {
                            let scroller = self
                                .tab_scroll_restore_for_plugin(
                                    workspace,
                                    &route.plugin_id,
                                    *tid,
                                    media,
                                )
                                .map(|(s, _)| s)
                                .unwrap_or(StreamScrollerKind::Primary);
                            out.scroll_intents.retain(|i| i.tab_id != *tid);
                            out.scroll_intents.push(ScrollIntent {
                                tab_id: *tid,
                                scroller: scroller.clone(),
                                op: ScrollOp::ScrollToY(restored_y),
                            });
                            if !out.tasks.is_empty() {
                                self.pending_history_scrolls
                                    .insert(*tid, (scroller, restored_y));
                            }
                        }
                        steps.push(ReconciledPluginStep {
                            plugin_id: route.plugin_id.clone(),
                            ctx,
                            event: Some(event),
                            tab_reset,
                            outcome: out,
                        });
                    }
                }
                ShellTabKind::Container => {
                    if let Some(win) = workspace.window(*wid) {
                        let owner_pid = self
                            .homogeneous_container_plugin_with_filter(
                                win.tab_tree(),
                                *tid,
                                shell_settings,
                                is_standalone,
                                &mut allow_custom_container,
                            )
                            .map(|(pid, _)| pid.to_string());
                        for entry in &mut self.entries {
                            if owner_pid.as_deref() != Some(entry.plugin.id()) {
                                entry.plugin.remove_tab(*tid);
                            }
                        }
                        steps.extend(self.dispatch_container_tree_event_detailed(
                            workspace,
                            win.tab_tree(),
                            *tid,
                            *is_priv,
                            ctx,
                            media,
                            shell_settings,
                            is_standalone,
                            false,
                            &mut allow_custom_container,
                        ));
                    }
                }
                ShellTabKind::Blank => {
                    self.pending_history_scrolls.remove(tid);
                    for entry in &mut self.entries {
                        entry.plugin.remove_tab(*tid);
                    }
                }
            }
        }
        if !self.pending_history_scrolls.is_empty() {
            self.pending_history_scrolls
                .retain(|tid, _| workspace.get_tab(*tid).is_some());
        }

        for (wid, cid, is_priv) in &fx.dirty_containers {
            if let Some(win) = workspace.window(*wid) {
                let mut ctx = make_ctx(Some(*wid));
                ctx.is_private = *is_priv;
                steps.extend(self.dispatch_container_tree_event_detailed(
                    workspace,
                    win.tab_tree(),
                    *cid,
                    *is_priv,
                    ctx,
                    media,
                    shell_settings,
                    is_standalone,
                    true,
                    &mut allow_custom_container,
                ));
            }
        }

        steps
    }

    #[allow(clippy::too_many_arguments)]
    pub fn activate_window_current_tab_detailed_with_container_filter(
        &mut self,
        workspace: &ShellWorkspace,
        wid: RuntimeWindowId,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        mut allow_custom_container: impl FnMut(&str) -> bool,
    ) -> Vec<ReconciledPluginStep> {
        let Some(win) = workspace.window(wid) else {
            return Vec::new();
        };
        let Some(active) = win.active_tab() else {
            return Vec::new();
        };
        let is_priv = win.is_private_window() || active.is_private;
        match &active.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID
                    || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
                {
                    return Vec::new();
                }
                let pid = route.plugin_id.clone();
                let event = PluginEvent::TabActivated {
                    tab_id: active.id,
                    route: route.clone(),
                    is_private: is_priv,
                };
                let (out, tab_reset) =
                    self.dispatch_event_with_meta(workspace, &pid, ctx, media, event.clone());
                vec![ReconciledPluginStep {
                    plugin_id: pid,
                    ctx,
                    event: Some(event),
                    tab_reset,
                    outcome: out,
                }]
            }
            ShellTabKind::Container => self.dispatch_container_tree_event_detailed(
                workspace,
                win.tab_tree(),
                active.id,
                is_priv,
                ctx,
                media,
                shell_settings,
                is_standalone,
                false,
                &mut allow_custom_container,
            ),
            ShellTabKind::Blank => Vec::new(),
        }
    }

    pub fn notify_window_resized_detailed(
        &mut self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
    ) -> Vec<ReconciledPluginStep> {
        let mut steps = Vec::with_capacity(self.entries.len());
        let event = PluginEvent::WindowResized {
            active_tab,
            content_width,
            content_height,
        };
        for entry in &mut self.entries {
            let pid = entry.plugin.id().to_string();
            let (out, tab_reset) =
                entry
                    .plugin
                    .dispatch_event_erased(workspace, ctx, media, event.clone());
            steps.push(ReconciledPluginStep {
                plugin_id: pid,
                ctx,
                event: Some(event.clone()),
                tab_reset,
                outcome: out,
            });
        }
        steps
    }

    pub fn homogeneous_container_plugin<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
        container_id: TabId,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(&'static str, Vec<(TabId, &'a PluginRoute)>)> {
        self.homogeneous_container_plugin_with_filter(
            tab_tree,
            container_id,
            shell_settings,
            is_standalone,
            |_| true,
        )
    }

    pub fn homogeneous_container_plugin_with_filter<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
        container_id: TabId,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        mut allow_custom_container: impl FnMut(&str) -> bool,
    ) -> Option<(&'static str, Vec<(TabId, &'a PluginRoute)>)> {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        if descendants.is_empty() {
            return None;
        }
        let first_pid = descendants[0].1.plugin_id.as_str();
        if first_pid == SYSTEM_PLUGIN_ID
            || !self.is_plugin_enabled(first_pid, shell_settings, is_standalone)
        {
            return None;
        }
        if descendants.iter().any(|(_, r)| r.plugin_id != first_pid) {
            return None;
        }
        let entry = self.entries.iter().find(|e| e.plugin.id() == first_pid)?;
        if !entry.plugin.supports_custom_container() || !allow_custom_container(first_pid) {
            return None;
        }
        Some((entry.plugin.id(), descendants))
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_container_tree_event_detailed(
        &mut self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        is_private: bool,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        is_children_changed: bool,
        allow_custom_container: &mut impl FnMut(&str) -> bool,
    ) -> Vec<ReconciledPluginStep> {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        let Some(first_pid) = descendants.first().map(|(_, r)| r.plugin_id.clone()) else {
            return Vec::new();
        };
        let is_homogeneous = first_pid != SYSTEM_PLUGIN_ID
            && self.is_plugin_enabled(&first_pid, shell_settings, is_standalone)
            && descendants.iter().all(|(_, r)| r.plugin_id == first_pid);
        if is_homogeneous
            && allow_custom_container(&first_pid)
            && let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == first_pid)
            && entry.plugin.supports_custom_container()
        {
            let owned_desc: Vec<(TabId, PluginRoute)> = descendants
                .into_iter()
                .map(|(tid, r)| (tid, r.clone()))
                .collect();
            let ev = if is_children_changed {
                PluginEvent::ContainerChildrenChanged {
                    container_id,
                    descendants: owned_desc,
                    is_private,
                }
            } else {
                PluginEvent::ContainerActivated {
                    container_id,
                    descendants: owned_desc,
                    is_private,
                }
            };
            let (out, tab_reset) =
                entry
                    .plugin
                    .dispatch_event_erased(workspace, ctx, media, ev.clone());
            return vec![ReconciledPluginStep {
                plugin_id: first_pid,
                ctx,
                event: Some(ev),
                tab_reset,
                outcome: out,
            }];
        }

        let mut steps = Vec::new();
        for (tid, route) in descendants {
            if route.plugin_id == SYSTEM_PLUGIN_ID
                || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
            {
                continue;
            }
            let child_priv =
                is_private || tab_tree.nodes.get(&tid).is_some_and(|n| n.is_private);
            let pid = route.plugin_id.clone();
            let event = PluginEvent::TabOpenedBackground {
                tab_id: tid,
                route: route.clone(),
                is_private: child_priv,
            };
            let (out, tab_reset) =
                self.dispatch_event_with_meta(workspace, &pid, ctx, media, event.clone());
            steps.push(ReconciledPluginStep {
                plugin_id: pid,
                ctx,
                event: Some(event),
                tab_reset,
                outcome: out,
            });
        }
        steps
    }

    pub fn has_any_feed_items(
        &self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        media: &MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> bool {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        for (tid, route) in descendants {
            if !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone) {
                continue;
            }
            if let Some(entry) = self
                .entries
                .iter()
                .find(|e| e.plugin.id() == route.plugin_id)
                && entry
                    .plugin
                    .has_feed_items_erased(workspace, tid, route, media)
            {
                return true;
            }
        }
        false
    }

    /// Aggregates active manual [`scry_core::RefreshWave`] progress across all enabled descendant
    /// view tabs of a UnifiedFeed container.
    pub fn collect_refresh_wave(
        &self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        media: &MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> scry_core::RefreshWave {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        let mut total_all = 0usize;
        let mut active_count = 0usize;
        for (tid, route) in descendants {
            if !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone) {
                continue;
            }
            if let Some(entry) = self
                .entries
                .iter()
                .find(|e| e.plugin.id() == route.plugin_id)
            {
                total_all += 1;
                if entry
                    .plugin
                    .tab_refresh_wave_erased(workspace, tid, media)
                    .is_active()
                {
                    active_count += 1;
                }
            }
        }
        if active_count == 0 {
            scry_core::RefreshWave::default()
        } else if total_all <= 1 {
            scry_core::RefreshWave::single_active()
        } else {
            scry_core::RefreshWave {
                done: total_all.saturating_sub(active_count) as u32,
                total: total_all as u32,
            }
        }
    }

    pub fn collect_feed_items(
        &self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        media: &MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> (Vec<FeedItem>, usize) {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        let mut items = Vec::new();
        let mut unprojected_tabs = 0usize;
        for (tid, route) in descendants {
            if !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone) {
                unprojected_tabs += 1;
                continue;
            }
            if let Some(entry) = self
                .entries
                .iter()
                .find(|e| e.plugin.id() == route.plugin_id)
            {
                let tab_items = entry.plugin.feed_items_erased(workspace, tid, route, media);
                if tab_items.is_empty() {
                    unprojected_tabs += 1;
                } else {
                    items.extend(tab_items);
                }
            } else {
                unprojected_tabs += 1;
            }
        }
        (items, unprojected_tabs)
    }

    pub fn search_status(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        tab_id: TabId,
        query: &str,
        media: &MediaStore,
    ) -> SearchStatus {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.search_status(workspace, tab_id, query, media))
            .unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn is_plugin_panel_active(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> bool {
        if !self.is_plugin_enabled(plugin_id, shell_settings, is_standalone) {
            return false;
        }
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| {
                e.plugin
                    .is_panel_active_erased(workspace, panel_key, target_tab, media)
            })
    }

    pub fn sync_open_panels(&mut self, panels_by_plugin: &HashMap<String, Vec<OpenPanelInfo>>) {
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            let panels = panels_by_plugin.get(pid).cloned().unwrap_or_default();
            entry.plugin.sync_open_panels_erased(panels);
        }
    }

    pub fn open_panels_for(&self, plugin_id: &str) -> &[OpenPanelInfo] {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.open_panels())
            .unwrap_or(&[])
    }

    pub fn panel_default_geometry(&self, plugin_id: &str, panel_key: &str) -> (f32, f32, f32, f32) {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.panel_default_geometry(panel_key))
            .unwrap_or((420.0, 380.0, 300.0, 180.0))
    }

    pub fn sidebar_header_actions(
        &self,
        active_route: Option<&PluginRoute>,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<(String, PluginHeaderAction)> {
        let mut actions = Vec::new();
        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, is_standalone) {
                continue;
            }
            let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            for act in entry.plugin.sidebar_header_actions(active_route) {
                actions.push((pid.clone(), act));
            }
        }
        actions
    }

    pub fn plugin_subscriptions_for(
        &self,
        plugin_id: &str,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaStore,
    ) -> PluginSubscriptions<RouterMessage> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.subscriptions_erased(workspace, active_tab, media))
            .unwrap_or_else(PluginSubscriptions::none)
    }

    pub fn plugin_subscriptions(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> PluginSubscriptions<RouterMessage> {
        let mut all = PluginSubscriptions::none();
        for entry in &self.entries {
            if !self.is_plugin_enabled(entry.plugin.id(), shell_settings, is_standalone) {
                continue;
            }
            all.extend(
                entry
                    .plugin
                    .subscriptions_erased(workspace, active_tab, media),
            );
        }
        all
    }

    pub fn notify_plugin_screenshot_clipboard(
        &mut self,
        plugin_id: &str,
        payload: &ClipboardPayload,
    ) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
        {
            entry.plugin.on_screenshot_clipboard_written_erased(payload);
        }
    }
}

impl<T: AsRef<RuntimeRouter>> CliDispatchHost for T {
    fn cli_subcommand_specs(&self) -> Vec<(&'static str, &'static [PluginCliSubcommand])> {
        self.as_ref().cli_subcommand_specs()
    }

    fn claim_plugin_for_cli_url(
        &self,
        profile: &ShellProfile,
        url: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        explicit_config: Option<&std::path::Path>,
    ) -> Option<&'static str> {
        self.as_ref().claim_plugin_for_cli_url(
            profile,
            url,
            shell_settings,
            is_standalone,
            explicit_config,
        )
    }

    fn execute_shell_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.as_ref()
            .execute_shell_cli(profile, shell_settings, subcommand, args)
    }

    fn execute_plugin_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.as_ref()
            .execute_plugin_cli(profile, shell_settings, plugin_id, subcommand, args)
    }

    fn keybind_plugin_sources(
        &self,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<crate::KeybindCheatSheetPluginSource> {
        self.as_ref()
            .settings_summaries(shell_settings, is_standalone)
            .into_iter()
            .map(|s| crate::KeybindCheatSheetPluginSource {
                plugin_id: s.plugin_id,
                plugin_label: s.short_name,
                enabled: s.enabled || is_standalone,
                keybind_specs: s.keybind_specs,
            })
            .collect()
    }
}

impl<T: AsRef<RuntimeRouter> + AsMut<RuntimeRouter>> SettingsPluginHost for T {
    fn registered_ids(&self) -> Vec<&str> {
        self.as_ref().registered_ids()
    }

    fn settings_summaries(
        &self,
        settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        self.as_ref().settings_summaries(settings, is_standalone)
    }

    fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec> {
        self.as_ref().plugin_keybind_specs(plugin_id)
    }

    fn recompile_plugin_keybinds(&mut self, settings: &ShellSettings) {
        self.as_mut().recompile_plugin_keybinds(settings);
    }

    fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        self.as_ref().export_all_plugin_settings()
    }

    fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> Result<usize, String> {
        self.as_mut()
            .import_all_plugin_settings_with_writer(plugins, profile, settings, |p, j| {
                write_fn(p, j);
            })
    }

    fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.as_ref()
            .save_plugin_settings_with_writer(plugin_id, profile, settings, |p, j| {
                write_fn(p, j);
            });
    }

    fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> bool {
        self.as_mut()
            .reset_plugin_settings_with_writer(plugin_id, profile, settings, |p, j| {
                write_fn(p, j);
            })
    }

    fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.as_mut()
            .reset_all_plugin_settings_with_writer(profile, settings, |p, j| {
                write_fn(p, j);
            });
    }

    fn plugin_cookie_store(&self, plugin_id: &str) -> Option<crate::cookies::SharedCookieStore> {
        self.as_ref().plugin_cookie_store(plugin_id)
    }

    fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<scry_core::CookieDomainSpec> {
        self.as_ref().plugin_cookie_domains(plugin_id)
    }

    fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.as_mut().notify_plugin_cookies_updated(plugin_id);
    }

    fn sync_shell_settings(&mut self, settings: &ShellSettings) {
        self.as_mut().sync_shell_settings(settings);
    }

    fn cli_proxy_override(&self) -> Option<&scry_core::ProxyPolicy> {
        self.as_ref().cli_proxy_override()
    }

    fn enabled_plugin_cookie_targets(
        &self,
        settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<crate::cookies::PluginCookieTarget> {
        self.as_ref()
            .enabled_plugin_cookie_targets(settings, is_standalone)
    }
}

pub fn collect_view_descendants<'a>(
    tab_tree: &'a TabTree<PluginRoute>,
    parent_id: TabId,
    out: &mut Vec<(TabId, &'a PluginRoute)>,
) {
    if let Some(node) = tab_tree.nodes.get(&parent_id) {
        for &child_id in &node.children {
            if let Some(child) = tab_tree.nodes.get(&child_id) {
                if let ShellTabKind::View(route) = &child.kind {
                    out.push((child_id, route));
                }
                collect_view_descendants(tab_tree, child_id, out);
            }
        }
    }
}

#[cfg(test)]
mod scroll_restore_tests {
    use super::*;
    use crate::plugin::StreamScrollerKind;
    use crate::route::PluginRouteMeta;
    use scry_core::WindowGeometry;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct TestRoute(String);

    #[derive(Debug, Clone)]
    struct TestMsg;

    #[derive(Default)]
    struct TestTabState {
        scroll_y: f32,
        emit_explicit_scroll_op: Option<ScrollOp>,
    }

    struct ScrollRestorePlugin;

    impl PluginCore for ScrollRestorePlugin {
        type Route = TestRoute;
        type Settings = ();
        type Message = TestMsg;
        type TabState = TestTabState;

        fn id(&self) -> &'static str {
            "scroll_test"
        }

        fn name(&self) -> &'static str {
            "ScrollTest"
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("scroll://{}", route.0)),
                default_title: route.0.clone(),
                icon: String::new(),
                display_type: "Test".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            _input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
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

        fn on_event(
            &mut self,
            _ctx: PluginUpdateContext,
            state: PluginStateRef<'_, Self::Route, Self::TabState>,
            event: PluginEvent<Self::Route>,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            match event {
                PluginEvent::TabActivated { tab_id, .. }
                | PluginEvent::TabRestored { tab_id, .. } => {
                    if let Some(explicit_op) = state
                        .tab(tab_id)
                        .and_then(|s| s.emit_explicit_scroll_op.clone())
                    {
                        return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: explicit_op,
                        });
                    }
                    PluginOutcome::none()
                }
                _ => PluginOutcome::none(),
            }
        }

        fn tab_scroll_restore(
            &self,
            state: PluginStateRef<'_, Self::Route, Self::TabState>,
            tab_id: TabId,
        ) -> Option<(StreamScrollerKind, f32)> {
            let tab = state.tab(tab_id)?;
            Some((StreamScrollerKind::Thread, tab.scroll_y))
        }
    }

    fn make_workspace_with_tab(
        route: &PluginRoute,
    ) -> (ShellWorkspace, TabId) {
        let mut tree = TabTree::new();
        let tab_id = tree.add_tab(None, "Test".to_string(), ShellTabKind::View(route.clone()));
        let wid = RuntimeWindowId::unique();
        let (ws, _) = ShellWorkspace::from_single_tree(wid, tree, WindowGeometry::default());
        (ws, tab_id)
    }

    #[test]
    fn test_runtime_router_auto_scroll_restore_on_tab_activated_and_tab_restored() {
        let mut router = RuntimeRouter::new();
        router.register_plugin(ScrollRestorePlugin);

        let route = PluginRoute::from_typed(
            "scroll_test",
            PluginRouteMeta {
                canonical_uri: Some("scroll://a".to_string()),
                default_title: "a".to_string(),
                icon: String::new(),
                display_type: "Test".to_string(),
            },
            &TestRoute("a".to_string()),
        )
        .expect("encode route");

        let (ws, tab_id) = make_workspace_with_tab(&route);
        let mut media = MediaStore::new();
        let ctx = PluginUpdateContext {
            active_tab: Some(tab_id),
            ..PluginUpdateContext::default()
        };

        // Seed tab state with scroll_y = 420.5
        let out_bg = router.dispatch_event(
            &ws,
            "scroll_test",
            ctx,
            &mut media,
            PluginEvent::TabOpenedBackground {
                tab_id,
                route: route.clone(),
                is_private: false,
            },
        );
        assert!(
            out_bg.scroll_intents.is_empty(),
            "TabOpenedBackground must not emit scroll restore"
        );

        router
            .plugin_tabs_mut::<ScrollRestorePlugin>("scroll_test")
            .expect("tabs mut")
            .get_mut(tab_id)
            .expect("tab state")
            .scroll_y = 420.5;

        // 1. TabActivated emits ScrollOp::ScrollToY(420.5) automatically
        let out_act = router.dispatch_event(
            &ws,
            "scroll_test",
            ctx,
            &mut media,
            PluginEvent::TabActivated {
                tab_id,
                route: route.clone(),
                is_private: false,
            },
        );
        assert_eq!(
            out_act.scroll_intents,
            vec![ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Thread,
                op: ScrollOp::ScrollToY(420.5),
            }]
        );

        // 2. Stash then TabRestored restores scroll_y = 420.5 automatically
        router
            .plugin_tabs_mut::<ScrollRestorePlugin>("scroll_test")
            .expect("tabs mut")
            .stash_tab(tab_id, false);
        let out_rest = router.dispatch_event(
            &ws,
            "scroll_test",
            ctx,
            &mut media,
            PluginEvent::TabRestored {
                tab_id,
                route: route.clone(),
                is_private: false,
            },
        );
        assert_eq!(
            out_rest.scroll_intents,
            vec![ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Thread,
                op: ScrollOp::ScrollToY(420.5),
            }]
        );

        // 3. Explicit plugin ScrollToY suppresses automatic duplicate
        router
            .plugin_tabs_mut::<ScrollRestorePlugin>("scroll_test")
            .expect("tabs mut")
            .get_mut(tab_id)
            .expect("tab state")
            .emit_explicit_scroll_op = Some(ScrollOp::ScrollToY(99.0));
        let out_explicit = router.dispatch_event(
            &ws,
            "scroll_test",
            ctx,
            &mut media,
            PluginEvent::TabActivated {
                tab_id,
                route: route.clone(),
                is_private: false,
            },
        );
        assert_eq!(
            out_explicit.scroll_intents,
            vec![ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::ScrollToY(99.0),
            }]
        );

        // 3b. Explicit plugin SnapBottom on TabActivated suppresses automatic tab_scroll_restore
        router
            .plugin_tabs_mut::<ScrollRestorePlugin>("scroll_test")
            .expect("tabs mut")
            .get_mut(tab_id)
            .expect("tab state")
            .emit_explicit_scroll_op = Some(ScrollOp::SnapBottom);
        let out_snap_bottom = router.dispatch_event(
            &ws,
            "scroll_test",
            ctx,
            &mut media,
            PluginEvent::TabActivated {
                tab_id,
                route: route.clone(),
                is_private: false,
            },
        );
        assert_eq!(
            out_snap_bottom.scroll_intents,
            vec![ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::SnapBottom,
            }]
        );

        // 4. Zero scroll_y emits ScrollToY(0.0) so iced's reused scrollable::State never bleeds
        // the previous tab's offset; negative, NaN, and Infinity are still skipped.
        {
            let tab_state = router
                .plugin_tabs_mut::<ScrollRestorePlugin>("scroll_test")
                .expect("tabs mut")
                .get_mut(tab_id)
                .expect("tab state");
            tab_state.emit_explicit_scroll_op = None;
            tab_state.scroll_y = 0.0;

            let out_zero = router.dispatch_event(
                &ws,
                "scroll_test",
                ctx,
                &mut media,
                PluginEvent::TabActivated {
                    tab_id,
                    route: route.clone(),
                    is_private: false,
                },
            );
            assert_eq!(
                out_zero.scroll_intents,
                vec![ScrollIntent {
                    tab_id,
                    scroller: StreamScrollerKind::Thread,
                    op: ScrollOp::ScrollToY(0.0),
                }],
                "scroll_y=0.0 must emit ScrollToY(0.0) to reset reused scroller state"
            );
        }

        for bad_y in [-12.0f32, f32::NAN, f32::INFINITY] {
            let tab_state = router
                .plugin_tabs_mut::<ScrollRestorePlugin>("scroll_test")
                .expect("tabs mut")
                .get_mut(tab_id)
                .expect("tab state");
            tab_state.emit_explicit_scroll_op = None;
            tab_state.scroll_y = bad_y;

            let out_skip = router.dispatch_event(
                &ws,
                "scroll_test",
                ctx,
                &mut media,
                PluginEvent::TabActivated {
                    tab_id,
                    route: route.clone(),
                    is_private: false,
                },
            );
            assert!(
                out_skip.scroll_intents.is_empty(),
                "scroll_y={bad_y:?} must not emit ScrollToY"
            );
        }
    }
}
