//! Toolkit-independent **KeybindCheatSheet** modal controller and projection builder
//! embedded in [`ShellCore`] and shared by both `scry-iced` and `scry-egui` overlays as well as
//! the headless `scry keybinds --png` CLI exporter.

use std::collections::HashMap;
use std::path::PathBuf;

use scry_core::{
    KeybindScope, KeybindSequence, PluginKeybindSpec, ShellCommand, ShellSettings,
    deduplicate_keybind_sequences, default_shell_keybinds, default_stream_keybind_specs,
    shell_command_category,
};

use crate::route::SYSTEM_PLUGIN_ID;
use crate::router::RuntimeRouter;
use crate::settings_controller::SettingsPluginHost;
use crate::shell_core::{ActiveModal, HostEffects, ShellCore, ShellFocusRequest};
use crate::workspace::RuntimeWindowId;

/// Broad origin bucket for visual grouping/accent tinting inside [`KeybindCheatSheetState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeybindCheatSheetSectionKind {
    Shell,
    Stream,
    Plugin,
}

/// Single effective keybind row projected into a [`KeybindCheatSheetGroup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindCheatSheetEntry {
    pub action_id: String,
    pub label: String,
    pub chords: Vec<String>,
    pub is_customized: bool,
    pub scope_badge: Option<String>,
}

/// Categorized group of effective keybindings rendered as one card/column block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindCheatSheetGroup {
    pub title: String,
    pub section_kind: KeybindCheatSheetSectionKind,
    pub entries: Vec<KeybindCheatSheetEntry>,
}

/// Plugin keybind source passed into [`build_keybind_cheat_sheet_groups`].
#[derive(Debug, Clone)]
pub struct KeybindCheatSheetPluginSource {
    pub plugin_id: String,
    pub plugin_label: String,
    pub enabled: bool,
    pub keybind_specs: Vec<PluginKeybindSpec>,
}

/// Interactive actions emitted by both `scry-iced` and `scry-egui` `KeybindCheatSheet` overlays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeybindCheatSheetAction {
    Open,
    Close,
    SetQuery(String),
    ToggleShowAll,
    OpenKeybindSettings,
    RequestExportPng,
    ExportPngCompleted(Result<PathBuf, String>),
}

/// Persistent in-memory state of the centered `KeybindCheatSheet` overlay owned by [`ShellCore`].
#[derive(Debug, Clone, Default)]
pub struct KeybindCheatSheetState {
    pub is_open: bool,
    pub window_id: Option<RuntimeWindowId>,
    pub query: String,
    pub show_all_plugins: bool,
    pub active_plugin_id: Option<String>,
    pub active_plugin_label: Option<String>,
    pub groups: Vec<KeybindCheatSheetGroup>,
    pub total_count: usize,
    pub matched_count: usize,
    pub export_status: Option<Result<String, String>>,
}

fn format_group_title(prefix: &str, category: &str) -> String {
    let cat = category.trim();
    if cat.is_empty() || cat.eq_ignore_ascii_case(prefix) {
        return prefix.to_string();
    }
    if cat.len() > prefix.len()
        && cat.is_char_boundary(prefix.len())
        && cat[..prefix.len()].eq_ignore_ascii_case(prefix)
        && cat[prefix.len()..].starts_with(' ')
    {
        let rest = cat[prefix.len()..].trim_start();
        if !rest.is_empty() {
            return format!("{prefix} — {rest}");
        }
    }
    format!("{prefix} — {cat}")
}

/// Distributes `groups` across `num_cols` columns using greedy height balancing so multi-column
/// `KeybindCheatSheet` overlays and offscreen PNG posters stay visually even.
pub fn balance_keybind_groups_into_columns(
    groups: &[KeybindCheatSheetGroup],
    num_cols: usize,
) -> Vec<Vec<&KeybindCheatSheetGroup>> {
    let n = num_cols.max(1);
    let mut cols: Vec<Vec<&KeybindCheatSheetGroup>> = vec![Vec::new(); n];
    let mut heights: Vec<usize> = vec![0; n];
    for g in groups {
        let target = heights
            .iter()
            .enumerate()
            .min_by_key(|(_, h)| **h)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        heights[target] += g.entries.len() + 2;
        cols[target].push(g);
    }
    cols
}

fn format_effective_chords(raw: &[String]) -> Vec<String> {
    deduplicate_keybind_sequences(raw)
        .into_iter()
        .map(|s| {
            KeybindSequence::parse(&s)
                .map(|seq| seq.format_display_for_os())
                .unwrap_or(s)
        })
        .collect()
}

fn scope_badge_for_spec(scope: &KeybindScope) -> Option<String> {
    match scope {
        KeybindScope::Tab => None,
        KeybindScope::Panel(panel_key) => {
            let pretty = panel_key
                .split(['_', '-'])
                .filter(|p| !p.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            Some(if pretty.is_empty() {
                "Panel".to_string()
            } else {
                pretty
            })
        }
        KeybindScope::AnyOpenPanel => Some("Panel".to_string()),
    }
}

fn matches_query_tokens(
    tokens: &[String],
    group_title: &str,
    entry: &KeybindCheatSheetEntry,
) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let title_l = group_title.to_lowercase();
    let label_l = entry.label.to_lowercase();
    let action_l = entry.action_id.to_lowercase();
    let chords_l = entry.chords.join(" ").to_lowercase();
    let scope_l = entry
        .scope_badge
        .as_deref()
        .unwrap_or_default()
        .to_lowercase();
    tokens.iter().all(|tok| {
        title_l.contains(tok)
            || label_l.contains(tok)
            || action_l.contains(tok)
            || chords_l.contains(tok)
            || scope_l.contains(tok)
    })
}

/// Pure, toolkit-free projection of all effective Shell, Shared Stream, and Plugin keybindings
/// (reflecting live `ShellSettings` overrides) filtered by `active_plugin_id`, `show_all_plugins`,
/// and multi-token `query`. Returns `(groups, matched_count, total_count)`.
pub fn build_keybind_cheat_sheet_groups(
    settings: &ShellSettings,
    plugins: &[KeybindCheatSheetPluginSource],
    active_plugin_id: Option<&str>,
    show_all_plugins: bool,
    query: &str,
) -> (Vec<KeybindCheatSheetGroup>, usize, usize) {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect();

    let mut raw_groups: Vec<KeybindCheatSheetGroup> = Vec::new();

    // 1. Global Shell Commands (grouped by canonical Settings category order)
    let shell_defaults = default_shell_keybinds();
    let mut shell_cat_order: Vec<&'static str> = Vec::new();
    let mut shell_by_cat: HashMap<&'static str, Vec<KeybindCheatSheetEntry>> = HashMap::new();
    for &cmd in ShellCommand::ALL {
        let cat = shell_command_category(cmd);
        if !shell_by_cat.contains_key(cat) {
            shell_cat_order.push(cat);
        }
        let action_id = cmd.action_name().to_string();
        let default_seqs = shell_defaults
            .get(&action_id)
            .cloned()
            .unwrap_or_default();
        let override_seqs = settings.shell_keybinds.get(&action_id);
        let eff_raw = override_seqs.unwrap_or(&default_seqs);
        let chords = format_effective_chords(eff_raw);
        let is_customized = override_seqs
            .is_some_and(|ov| format_effective_chords(ov) != format_effective_chords(&default_seqs));
        shell_by_cat
            .entry(cat)
            .or_default()
            .push(KeybindCheatSheetEntry {
                action_id,
                label: cmd.description().to_string(),
                chords,
                is_customized,
                scope_badge: None,
            });
    }
    for cat in shell_cat_order {
        if let Some(entries) = shell_by_cat.remove(cat)
            && !entries.is_empty()
        {
            raw_groups.push(KeybindCheatSheetGroup {
                title: format_group_title("Shell", cat),
                section_kind: KeybindCheatSheetSectionKind::Shell,
                entries,
            });
        }
    }

    // 2. Shared Stream Keybinds (grouped by canonical category order)
    let mut stream_cat_order: Vec<String> = Vec::new();
    let mut stream_by_cat: HashMap<String, Vec<KeybindCheatSheetEntry>> = HashMap::new();
    for spec in default_stream_keybind_specs() {
        let cat = spec
            .category
            .clone()
            .unwrap_or_else(|| "Stream".to_string());
        if !stream_by_cat.contains_key(&cat) {
            stream_cat_order.push(cat.clone());
        }
        let override_seqs = settings.stream_keybinds.get(&spec.action_id);
        let eff_raw = override_seqs.unwrap_or(&spec.default_sequences);
        let chords = format_effective_chords(eff_raw);
        let is_customized = override_seqs.is_some_and(|ov| {
            format_effective_chords(ov) != format_effective_chords(&spec.default_sequences)
        });
        stream_by_cat
            .entry(cat)
            .or_default()
            .push(KeybindCheatSheetEntry {
                action_id: spec.action_id,
                label: spec.label,
                chords,
                is_customized,
                scope_badge: scope_badge_for_spec(&spec.scope),
            });
    }
    for cat in stream_cat_order {
        if let Some(entries) = stream_by_cat.remove(&cat)
            && !entries.is_empty()
        {
            raw_groups.push(KeybindCheatSheetGroup {
                title: format_group_title("Stream", &cat),
                section_kind: KeybindCheatSheetSectionKind::Stream,
                entries,
            });
        }
    }

    // 3. Plugin-specific Keybinds (active plugin by default, or all enabled plugins when show_all_plugins)
    for plug in plugins {
        if !plug.enabled || plug.keybind_specs.is_empty() {
            continue;
        }
        if !show_all_plugins {
            let Some(active_pid) = active_plugin_id else {
                continue;
            };
            if plug.plugin_id != active_pid {
                continue;
            }
        }
        let plug_overrides = settings.plugin_keybinds.get(&plug.plugin_id);
        let mut plug_cat_order: Vec<String> = Vec::new();
        let mut plug_by_cat: HashMap<String, Vec<KeybindCheatSheetEntry>> = HashMap::new();
        for spec in &plug.keybind_specs {
            let cat = spec
                .category
                .clone()
                .unwrap_or_else(|| "Actions".to_string());
            if !plug_by_cat.contains_key(&cat) {
                plug_cat_order.push(cat.clone());
            }
            let override_seqs = plug_overrides.and_then(|m| m.get(&spec.action_id));
            let eff_raw = override_seqs.unwrap_or(&spec.default_sequences);
            let chords = format_effective_chords(eff_raw);
            let is_customized = override_seqs.is_some_and(|ov| {
                format_effective_chords(ov) != format_effective_chords(&spec.default_sequences)
            });
            plug_by_cat
                .entry(cat)
                .or_default()
                .push(KeybindCheatSheetEntry {
                    action_id: spec.action_id.clone(),
                    label: spec.label.clone(),
                    chords,
                    is_customized,
                    scope_badge: scope_badge_for_spec(&spec.scope),
                });
        }
        for cat in plug_cat_order {
            if let Some(entries) = plug_by_cat.remove(&cat)
                && !entries.is_empty()
            {
                raw_groups.push(KeybindCheatSheetGroup {
                    title: format_group_title(&plug.plugin_label, &cat),
                    section_kind: KeybindCheatSheetSectionKind::Plugin,
                    entries,
                });
            }
        }
    }

    let total_count: usize = raw_groups.iter().map(|g| g.entries.len()).sum();
    let mut filtered_groups = Vec::with_capacity(raw_groups.len());
    let mut matched_count = 0usize;
    for group in raw_groups {
        let entries: Vec<KeybindCheatSheetEntry> = group
            .entries
            .into_iter()
            .filter(|e| matches_query_tokens(&tokens, &group.title, e))
            .collect();
        if !entries.is_empty() {
            matched_count += entries.len();
            filtered_groups.push(KeybindCheatSheetGroup {
                title: group.title,
                section_kind: group.section_kind,
                entries,
            });
        }
    }

    (filtered_groups, matched_count, total_count)
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    pub fn keybind_help(&self) -> &KeybindCheatSheetState {
        &self.keybind_help
    }

    fn collect_keybind_plugin_sources(&self) -> Vec<KeybindCheatSheetPluginSource> {
        let summaries = self.router.as_ref().settings_summaries(
            self.settings.shell_settings(),
            self.settings.profile().is_standalone,
        );
        summaries
            .into_iter()
            .map(|s| KeybindCheatSheetPluginSource {
                plugin_id: s.plugin_id,
                plugin_label: s.short_name,
                enabled: s.enabled || self.settings.profile().is_standalone,
                keybind_specs: s.keybind_specs,
            })
            .collect()
    }

    fn resolve_active_plugin_context(
        &self,
        window_id: Option<RuntimeWindowId>,
    ) -> (Option<String>, Option<String>) {
        let eff_wid = crate::shell_core::resolve_target_window(&self.workspace, window_id);
        let active_pid = eff_wid
            .and_then(|wid| self.workspace.window(wid))
            .and_then(|w| w.active_tab())
            .and_then(|t| match &t.kind {
                scry_core::ShellTabKind::View(route) if route.plugin_id != SYSTEM_PLUGIN_ID => {
                    Some(route.plugin_id.clone())
                }
                _ => None,
            });
        let label = active_pid.as_deref().and_then(|pid| {
            self.router
                .as_ref()
                .settings_summaries(
                    self.settings.shell_settings(),
                    self.settings.profile().is_standalone,
                )
                .into_iter()
                .find(|s| s.plugin_id == pid)
                .map(|s| s.short_name)
        });
        (active_pid, label)
    }

    pub(super) fn rebuild_keybind_help_groups(&mut self) {
        let sources = self.collect_keybind_plugin_sources();
        let (groups, matched_count, total_count) = build_keybind_cheat_sheet_groups(
            self.settings.shell_settings(),
            &sources,
            self.keybind_help.active_plugin_id.as_deref(),
            self.keybind_help.show_all_plugins,
            &self.keybind_help.query,
        );
        self.keybind_help.groups = groups;
        self.keybind_help.matched_count = matched_count;
        self.keybind_help.total_count = total_count;
    }

    pub(super) fn open_keybind_help_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
    ) -> HostEffects {
        let mut fx = self.close_active_modal_internal();
        let Some(wid) = crate::shell_core::resolve_target_window(&self.workspace, window_id) else {
            return fx;
        };
        let (active_pid, active_label) = self.resolve_active_plugin_context(Some(wid));
        self.keybind_help.is_open = true;
        self.keybind_help.window_id = Some(wid);
        self.keybind_help.query.clear();
        self.keybind_help.active_plugin_id = active_pid;
        self.keybind_help.active_plugin_label = active_label;
        self.keybind_help.export_status = None;
        self.active_modal = ActiveModal::KeybindHelp(wid);
        self.rebuild_keybind_help_groups();
        fx.focus_requests
            .push(ShellFocusRequest::KeybindHelpInput(wid));
        fx
    }

    pub(super) fn close_keybind_help_internal(&mut self) -> HostEffects {
        if !self.keybind_help.is_open {
            return HostEffects::none();
        }
        self.keybind_help.is_open = false;
        self.keybind_help.window_id = None;
        self.keybind_help.query.clear();
        self.keybind_help.export_status = None;
        if matches!(self.active_modal, ActiveModal::KeybindHelp(_)) {
            self.active_modal = ActiveModal::None;
        }
        HostEffects::none()
    }

    pub(super) fn toggle_keybind_help_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
    ) -> HostEffects {
        if self.keybind_help.is_open {
            self.close_keybind_help_internal()
        } else {
            self.open_keybind_help_internal(window_id)
        }
    }

    pub(super) fn handle_keybind_help_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        action: KeybindCheatSheetAction,
    ) -> HostEffects {
        match action {
            KeybindCheatSheetAction::Open => self.open_keybind_help_internal(window_id),
            KeybindCheatSheetAction::Close => self.close_keybind_help_internal(),
            KeybindCheatSheetAction::SetQuery(q) => {
                self.keybind_help.query = q;
                self.rebuild_keybind_help_groups();
                HostEffects::none()
            }
            KeybindCheatSheetAction::ToggleShowAll => {
                self.keybind_help.show_all_plugins = !self.keybind_help.show_all_plugins;
                self.rebuild_keybind_help_groups();
                HostEffects::none()
            }
            KeybindCheatSheetAction::OpenKeybindSettings => {
                let mut fx = self.close_keybind_help_internal();
                fx.merge(self.open_settings_internal(Some("keybindings")));
                fx
            }
            KeybindCheatSheetAction::RequestExportPng => {
                let eff_wid = window_id
                    .or(self.keybind_help.window_id)
                    .or_else(|| crate::shell_core::resolve_target_window(&self.workspace, None));
                self.keybind_help.export_status = None;
                let mut fx = HostEffects::none();
                fx.export_keybind_cheat_sheet_png = eff_wid;
                fx
            }
            KeybindCheatSheetAction::ExportPngCompleted(res) => {
                self.keybind_help.export_status = Some(
                    res.map(|p| format!("Saved PNG to {}", p.display()))
                        .map_err(|e| format!("Export failed: {e}")),
                );
                HostEffects::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_cheat_sheet_groups_respects_context_overrides_query_and_deduped_titles() {
        let mut settings = ShellSettings::default();
        settings.shell_keybinds.insert(
            "toggle_keybind_help".to_string(),
            vec!["F1".to_string(), "Alt+h".to_string()],
        );
        let plugins = vec![
            KeybindCheatSheetPluginSource {
                plugin_id: "reddit".to_string(),
                plugin_label: "Reddit".to_string(),
                enabled: true,
                keybind_specs: vec![PluginKeybindSpec::tab(
                    "cycle_sort",
                    "Cycle Sort",
                    ["s"],
                    Some("Reddit"),
                )],
            },
            KeybindCheatSheetPluginSource {
                plugin_id: "rss".to_string(),
                plugin_label: "RSS".to_string(),
                enabled: true,
                keybind_specs: vec![PluginKeybindSpec::tab(
                    "mark_read",
                    "Mark Read",
                    ["m"],
                    Some("RSS"),
                )],
            },
        ];

        // Current context = reddit -> includes Reddit, excludes RSS, avoids "Reddit — Reddit"
        let (groups, matched, total) = build_keybind_cheat_sheet_groups(
            &settings,
            &plugins,
            Some("reddit"),
            false,
            "",
        );
        assert_eq!(matched, total);
        assert!(groups.iter().any(|g| g.title == "Reddit"));
        assert!(!groups.iter().any(|g| g.title == "RSS"));
        assert!(groups.iter().any(|g| g.title == "Stream — Navigation"));

        // Reflects live ShellSettings customization
        let help_entry = groups
            .iter()
            .flat_map(|g| &g.entries)
            .find(|e| e.action_id == "toggle_keybind_help")
            .expect("toggle_keybind_help entry");
        assert!(help_entry.is_customized);
        assert_eq!(help_entry.chords, vec!["F1".to_string(), "Alt+h".to_string()]);

        // Multi-token query filters cleanly
        let (q_groups, q_matched, _) = build_keybind_cheat_sheet_groups(
            &settings,
            &plugins,
            Some("reddit"),
            true,
            "rss read",
        );
        assert_eq!(q_matched, 1);
        assert_eq!(q_groups.len(), 1);
        assert_eq!(q_groups[0].title, "RSS");
    }
}
