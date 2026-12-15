use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use scry_core::{
    CompiledKeybinds, CompiledPluginKeybinds, DomainKey, DomainKeyCode, DomainNamedKey,
    KeyPressInput, KeybindChord, KeybindSequence, SequenceMatchOutcome, ShellCommand,
    ShellSettings, assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive,
    deduplicate_keybind_sequences, default_shell_keybinds, default_stream_keybind_specs,
    extract_candidate_chords, parse_keybind_sequence_csv, shell_command_category,
};

use crate::settings_spec::{
    SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
    SettingsControlSpec, SettingsSectionSpec, SettingsTone,
};

use super::{
    PendingSettingsReset, PluginSettingsSummary, SettingsController, SettingsOutcome,
    SettingsPluginHost, ShellSettingsMessage,
};

pub const UNIFIED_FEED_KEYBIND_SCOPE: &str = "__unified_feed__";


/// Default idle window after which a multi-chord recording auto-commits when ticked by a host shell.
pub const DEFAULT_KEYBIND_RECORD_TIMEOUT: Duration = Duration::from_millis(1500);


#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum KeybindDraftKey {
    Shell(String),
    Stream(String),
    Plugin {
        plugin_id: String,
        action_id: String,
    },
}

/// Alias identifying the target action of a staged text draft or live key-chord capture in [`SettingsController`].
pub type KeybindTarget = KeybindDraftKey;

/// Alias identifying the target action of an active key-chord capture in [`SettingsController`].
pub type RecordingTarget = KeybindDraftKey;

/// Scope selector filter for the `Keybindings` settings section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum KeybindScopeFilter {
    #[default]
    All,
    Shared,
    Shell,
    Plugin(String),
}

/// Active live keybind chord/sequence recording state owned by [`SettingsController`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveKeybindRecording {
    pub target: RecordingTarget,
    pub steps: Vec<KeybindChord>,
    pub last_step_at: Instant,
    pub from_window: bool,
}


impl SettingsController {
    pub(super) fn recompile_shell_keybinds(&mut self) {
        self.compiled_keybinds = CompiledKeybinds::from_overrides(&self.settings.shell_keybinds);
        self.compiled_scoped_stream_keybinds = scry_core::CompiledScopedKeybinds::compile(
            &default_stream_keybind_specs(),
            &self.settings.stream_keybinds,
        );
        self.compiled_stream_keybinds = self.compiled_scoped_stream_keybinds.tab_map.clone();
        self.key_seq_state.clear();
    }

    pub(super) fn recompile_stream_keybinds(&mut self) {
        self.compiled_scoped_stream_keybinds = scry_core::CompiledScopedKeybinds::compile(
            &default_stream_keybind_specs(),
            &self.settings.stream_keybinds,
        );
        self.compiled_stream_keybinds = self.compiled_scoped_stream_keybinds.tab_map.clone();
        self.key_seq_state.clear();
    }

    pub fn compiled_keybinds(&self) -> &CompiledKeybinds<ShellCommand> {
        &self.compiled_keybinds
    }

    pub fn compiled_stream_keybinds(&self) -> &CompiledPluginKeybinds {
        &self.compiled_stream_keybinds
    }

    pub fn compiled_shared_panel_keybinds(&self) -> &CompiledPluginKeybinds {
        &self.compiled_scoped_stream_keybinds.any_panel_map
    }

    pub fn has_pending_key_sequence(&self) -> bool {
        !self.key_seq_state.pending.is_empty()
    }

    pub fn clear_key_sequence(&mut self) {
        self.key_seq_state.clear();
    }

    pub fn match_shell_input(
        &mut self,
        input: &KeyPressInput,
        is_input_focused: bool,
    ) -> (bool, SequenceMatchOutcome<ShellCommand>) {
        let had_prefix = !self.key_seq_state.pending.is_empty();
        let out = self
            .compiled_keybinds
            .match_input(input, is_input_focused, &mut self.key_seq_state);
        (had_prefix, out)
    }


    pub fn keybind_filter_query(&self) -> &str {
        &self.keybind_filter_query
    }


    pub fn shell_keybind_draft(&self, action_name: &str) -> Option<&str> {
        self.keybind_drafts
            .get(&KeybindDraftKey::Shell(action_name.to_string()))
            .map(String::as_str)
    }


    pub fn plugin_keybind_draft(&self, plugin_id: &str, action_id: &str) -> Option<&str> {
        self.keybind_drafts
            .get(&KeybindDraftKey::Plugin {
                plugin_id: plugin_id.to_string(),
                action_id: action_id.to_string(),
            })
            .map(String::as_str)
    }


    pub fn is_recording_keybind(&self) -> bool {
        self.recording_keybind.is_some()
    }

    pub fn active_keybind_recording(&self) -> Option<&ActiveKeybindRecording> {
        self.recording_keybind.as_ref()
    }

    pub fn begin_keybind_recording(&mut self, target: RecordingTarget, from_window: bool) {
        self.keybind_drafts.remove(&target);
        self.recording_keybind = Some(ActiveKeybindRecording {
            target,
            steps: Vec::new(),
            last_step_at: Instant::now(),
            from_window,
        });
    }

    pub fn cancel_keybind_recording(&mut self) -> bool {
        self.recording_keybind.take().is_some()
    }

    pub(super) fn cancel_keybind_recording_for_surface(&mut self, from_window: bool) -> bool {
        if self
            .recording_keybind
            .as_ref()
            .is_some_and(|r| r.from_window == from_window)
        {
            self.recording_keybind = None;
            true
        } else {
            false
        }
    }

    pub fn finish_keybind_recording(&mut self, host: &mut impl SettingsPluginHost) -> SettingsOutcome {
        let Some(rec) = self.recording_keybind.take() else {
            return SettingsOutcome::none();
        };
        if rec.steps.is_empty() {
            return SettingsOutcome::none();
        }
        let formatted = KeybindSequence { steps: rec.steps }.format_display();
        match rec.target {
            KeybindDraftKey::Shell(action_name) => {
                self.set_shell_keybind(action_name, formatted);
            }
            KeybindDraftKey::Stream(action_id) => {
                self.set_stream_keybind(action_id, formatted);
            }
            KeybindDraftKey::Plugin {
                plugin_id,
                action_id,
            } => {
                self.set_plugin_keybind(plugin_id, action_id, formatted, host);
            }
        }
        SettingsOutcome::none()
    }

    #[cfg(test)]
    pub(super) fn flush_recording_timeout(
        &mut self,
        now: Instant,
        timeout: Duration,
        host: &mut impl SettingsPluginHost,
    ) -> Option<SettingsOutcome> {
        let expired = self.recording_keybind.as_ref().is_some_and(|rec| {
            !rec.steps.is_empty() && now.saturating_duration_since(rec.last_step_at) >= timeout
        });
        expired.then(|| self.finish_keybind_recording(host))
    }

    pub fn handle_recording_key_input(
        &mut self,
        input: KeyPressInput,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        if self.recording_keybind.is_none() {
            return SettingsOutcome::none();
        }
        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        if is_plain_escape {
            self.recording_keybind = None;
            return SettingsOutcome::none();
        }

        let is_plain_enter = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Enter
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Enter)));
        if is_plain_enter
            && self
                .recording_keybind
                .as_ref()
                .is_some_and(|r| !r.steps.is_empty())
        {
            return self.finish_keybind_recording(host);
        }

        if let Some(chord) = extract_candidate_chords(&input).into_iter().next()
            && let Some(ref mut rec) = self.recording_keybind
        {
            rec.steps.push(chord);
            rec.last_step_at = Instant::now();
        }
        SettingsOutcome::none()
    }


    pub fn set_keybind_filter_query(&mut self, query: impl Into<String>) {
        self.keybind_filter_query = query.into();
    }


    pub fn set_keybind_scope_filter(&mut self, scope: KeybindScopeFilter) {
        self.keybind_scope_filter = scope;
    }

    /// Stages a direct-typed chord CSV draft for `target` without mutating [`ShellSettings`]
    /// or conflict-stripping any other row mid-keystroke.
    pub fn update_keybind_draft(&mut self, target: KeybindDraftKey, raw_csv: impl Into<String>) {
        self.keybind_drafts.insert(target, raw_csv.into());
    }


    fn effective_sequences_for_target(
        &self,
        target: &KeybindDraftKey,
        host: &impl SettingsPluginHost,
    ) -> Vec<String> {
        match target {
            KeybindDraftKey::Shell(action_name) => self
                .settings
                .shell_keybinds
                .get(action_name)
                .cloned()
                .unwrap_or_else(|| {
                    default_shell_keybinds()
                        .remove(action_name)
                        .unwrap_or_default()
                }),
            KeybindDraftKey::Stream(action_id) => self
                .settings
                .stream_keybinds
                .get(action_id)
                .cloned()
                .unwrap_or_else(|| {
                    default_stream_keybind_specs()
                        .into_iter()
                        .find(|s| &s.action_id == action_id)
                        .map(|s| s.default_sequences)
                        .unwrap_or_default()
                }),
            KeybindDraftKey::Plugin {
                plugin_id,
                action_id,
            } => self
                .settings
                .plugin_keybinds
                .get(plugin_id)
                .and_then(|m| m.get(action_id))
                .cloned()
                .unwrap_or_else(|| {
                    host.plugin_keybind_specs(plugin_id)
                        .into_iter()
                        .find(|s| &s.action_id == action_id)
                        .map(|s| s.default_sequences)
                        .unwrap_or_default()
                }),
        }
    }

    /// Commits a valid staged text draft for `target` (empty `""` commits `Unbound` `Vec::new()`;
    /// non-empty deduplicates via [`deduplicate_keybind_sequences`] and applies exclusive stripping
    /// strictly within `target`'s own scope). Leaves invalid syntax untouched until corrected or cancelled.
    fn commit_keybind_draft(
        &mut self,
        target: KeybindDraftKey,
        host: &mut impl SettingsPluginHost,
    ) -> bool {
        let Some(raw_csv) = self.keybind_drafts.get(&target).cloned() else {
            return false;
        };
        let Ok(parsed) = parse_keybind_sequence_csv(&raw_csv) else {
            return false;
        };
        let deduped = deduplicate_keybind_sequences(&parsed);
        let deduped_csv = deduped.join(", ");
        match target {
            KeybindDraftKey::Shell(action_name) => {
                self.set_shell_keybind(action_name, deduped_csv);
            }
            KeybindDraftKey::Stream(action_id) => {
                self.set_stream_keybind(action_id, deduped_csv);
            }
            KeybindDraftKey::Plugin {
                plugin_id,
                action_id,
            } => {
                self.set_plugin_keybind(plugin_id, action_id, deduped_csv, host);
            }
        }
        true
    }


    fn apply_keybind_csv_for_scope(
        &mut self,
        draft_key: KeybindDraftKey,
        raw_csv: String,
        same_scope_draft: impl Fn(&KeybindDraftKey) -> bool,
        assign_fn: impl FnOnce(&mut ShellSettings, Vec<String>),
    ) -> bool {
        match parse_keybind_sequence_csv(&raw_csv) {
            Ok(parsed) => {
                let canonical_csv = deduplicate_keybind_sequences(&parsed).join(", ");
                assign_fn(&mut self.settings, parsed);
                self.keybind_drafts.retain(|k, _| !same_scope_draft(k));
                if raw_csv != canonical_csv {
                    self.keybind_drafts.insert(draft_key, raw_csv);
                }
                true
            }
            Err(_) => {
                self.keybind_drafts.insert(draft_key, raw_csv);
                false
            }
        }
    }

    pub fn set_shell_keybind(
        &mut self,
        action_name: impl Into<String>,
        raw_csv: impl Into<String>,
    ) {
        let action_name = action_name.into();
        let draft_key = KeybindDraftKey::Shell(action_name.clone());
        if self.apply_keybind_csv_for_scope(
            draft_key,
            raw_csv.into(),
            |k| matches!(k, KeybindDraftKey::Shell(_)),
            |settings, parsed| {
                assign_shell_keybind_exclusive(&mut settings.shell_keybinds, &action_name, parsed);
            },
        ) {
            self.recompile_shell_keybinds();
            self.persist_shell_settings();
        }
    }

    pub fn reset_shell_keybind(&mut self, action_name: &str) {
        self.settings.shell_keybinds.remove(action_name);
        self.keybind_drafts
            .remove(&KeybindDraftKey::Shell(action_name.to_string()));
        self.recompile_shell_keybinds();
        self.persist_shell_settings();
    }

    pub fn reset_all_shell_keybinds(&mut self) {
        self.settings.shell_keybinds.clear();
        self.keybind_drafts
            .retain(|k, _| !matches!(k, KeybindDraftKey::Shell(_)));
        self.recompile_shell_keybinds();
        self.persist_shell_settings();
    }

    pub fn set_stream_keybind(
        &mut self,
        action_id: impl Into<String>,
        raw_csv: impl Into<String>,
    ) {
        let action_id = action_id.into();
        let draft_key = KeybindDraftKey::Stream(action_id.clone());
        let specs = default_stream_keybind_specs();
        if self.apply_keybind_csv_for_scope(
            draft_key,
            raw_csv.into(),
            |k| matches!(k, KeybindDraftKey::Stream(_)),
            |settings, parsed| {
                assign_plugin_keybind_exclusive(
                    &mut settings.stream_keybinds,
                    &specs,
                    &action_id,
                    parsed,
                );
            },
        ) {
            self.recompile_stream_keybinds();
            self.persist_shell_settings();
        }
    }

    pub fn reset_stream_keybind(&mut self, action_id: &str) {
        self.settings.stream_keybinds.remove(action_id);
        self.keybind_drafts
            .remove(&KeybindDraftKey::Stream(action_id.to_string()));
        self.recompile_stream_keybinds();
        self.persist_shell_settings();
    }

    pub fn reset_all_stream_keybinds(&mut self) {
        self.settings.stream_keybinds.clear();
        self.keybind_drafts
            .retain(|k, _| !matches!(k, KeybindDraftKey::Stream(_)));
        self.recompile_stream_keybinds();
        self.persist_shell_settings();
    }

    pub fn set_plugin_keybind(
        &mut self,
        plugin_id: impl Into<String>,
        action_id: impl Into<String>,
        raw_csv: impl Into<String>,
        host: &mut impl SettingsPluginHost,
    ) {
        let plugin_id = plugin_id.into();
        let action_id = action_id.into();
        let draft_key = KeybindDraftKey::Plugin {
            plugin_id: plugin_id.clone(),
            action_id: action_id.clone(),
        };
        let specs = host.plugin_keybind_specs(&plugin_id);
        let pid_filter = plugin_id.clone();
        if self.apply_keybind_csv_for_scope(
            draft_key,
            raw_csv.into(),
            |k| matches!(k, KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == &pid_filter),
            |settings, parsed| {
                assign_plugin_keybind_exclusive(
                    settings
                        .plugin_keybinds
                        .entry(plugin_id.clone())
                        .or_default(),
                    &specs,
                    &action_id,
                    parsed,
                );
            },
        ) {
            host.recompile_plugin_keybinds(&self.settings);
            self.persist_shell_settings();
        }
    }

    pub fn reset_plugin_keybind(
        &mut self,
        plugin_id: &str,
        action_id: &str,
        host: &mut impl SettingsPluginHost,
    ) {
        if let Some(m) = self.settings.plugin_keybinds.get_mut(plugin_id) {
            m.remove(action_id);
            if m.is_empty() {
                self.settings.plugin_keybinds.remove(plugin_id);
            }
        }
        self.keybind_drafts.remove(&KeybindDraftKey::Plugin {
            plugin_id: plugin_id.to_string(),
            action_id: action_id.to_string(),
        });
        host.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
    }


    pub fn reset_all_keybinds(&mut self, host: &mut impl SettingsPluginHost) {
        self.settings.shell_keybinds.clear();
        self.settings.stream_keybinds.clear();
        self.settings.plugin_keybinds.clear();
        self.keybind_drafts.clear();
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
        host.sync_shell_settings(&self.settings);
        self.persist_shell_settings();
        self.pending_reset = None;
    }


    pub(super) fn handle_keybind_message(
        &mut self,
        msg: ShellSettingsMessage,
        from_window: bool,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match msg {
            ShellSettingsMessage::FilterKeybindsChanged(q)
            | ShellSettingsMessage::SetKeybindSearchQuery(q) => {
                self.set_keybind_filter_query(q);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleKeybindModifiedOnly(modified_only) => {
                self.keybind_modified_only = modified_only;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SelectKeybindScopeFilter(scope) => {
                self.set_keybind_scope_filter(scope);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::UpdateKeybindDraft { target, raw_csv } => {
                self.update_keybind_draft(target, raw_csv);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitKeybindDraft(target) => {
                let _ = self.commit_keybind_draft(target, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BlurKeybindDraft(target) => {
                if let Some(raw_csv) = self.keybind_drafts.get(&target).cloned() {
                    match parse_keybind_sequence_csv(&raw_csv) {
                        Ok(parsed) => {
                            let deduped = deduplicate_keybind_sequences(&parsed);
                            let current_eff = self.effective_sequences_for_target(&target, host);
                            if deduped == current_eff {
                                self.keybind_drafts.remove(&target);
                            } else {
                                let _ = self.commit_keybind_draft(target, host);
                            }
                        }
                        Err(_) => {
                            self.keybind_drafts.remove(&target);
                        }
                    }
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CancelKeybindDraft(target) => {
                self.keybind_drafts.remove(&target);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetShellKeybind {
                action_name,
                raw_csv,
            } => {
                self.set_shell_keybind(action_name, raw_csv);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetShellKeybind(action_name) => {
                self.reset_shell_keybind(&action_name);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetAllShellKeybinds => {
                self.reset_all_shell_keybinds();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetStreamKeybind { action_id, raw_csv } => {
                self.set_stream_keybind(action_id, raw_csv);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetStreamKeybind(action_id) => {
                self.reset_stream_keybind(&action_id);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetAllStreamKeybinds => {
                self.reset_all_stream_keybinds();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetPluginKeybind {
                plugin_id,
                action_id,
                raw_csv,
            } => {
                self.set_plugin_keybind(plugin_id, action_id, raw_csv, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetPluginKeybind {
                plugin_id,
                action_id,
            } => {
                self.reset_plugin_keybind(&plugin_id, &action_id, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetAllPluginKeybinds(plugin_id) => {
                self.settings.plugin_keybinds.remove(&plugin_id);
                self.keybind_drafts.retain(|k, _| {
                    !matches!(k, KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == &plugin_id)
                });
                host.recompile_plugin_keybinds(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::StartRecordingKeybind(target) => {
                self.begin_keybind_recording(target, from_window);
                let mut out = SettingsOutcome::none();
                out.unfocus_inputs = true;
                out
            }
            ShellSettingsMessage::CommitRecordingKeybind => self.finish_keybind_recording(host),
            ShellSettingsMessage::CancelRecordingKeybind => {
                let _ = self.cancel_keybind_recording();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::RequestResetAllKeybindings => {
                self.request_reset(PendingSettingsReset::AllKeybindings);
                SettingsOutcome::none()
            }
            _ => SettingsOutcome::none(),
        }
    }

    fn collect_cross_scope_overlap_badges(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> HashMap<KeybindDraftKey, SettingsBadgeSpec> {
        #[derive(Clone, PartialEq, Eq)]
        enum ScopeGroup {
            Shell,
            Shared,
            Plugin(String),
        }

        struct BoundActionEntry {
            key: KeybindDraftKey,
            group: ScopeGroup,
            scope: scry_core::KeybindScope,
            short_scope: String,
            full_scope: String,
            action_label: String,
            sequences: Vec<KeybindSequence>,
        }

        fn effective_with_intra_scope_stripping(
            defaults_order: &[(String, Vec<String>)],
            overrides: &HashMap<String, Vec<String>>,
        ) -> HashMap<String, Vec<KeybindSequence>> {
            let claimed_by_overrides: Vec<KeybindSequence> = overrides
                .iter()
                .filter(|(aid, _)| defaults_order.iter().any(|(d_id, _)| d_id == *aid))
                .flat_map(|(_, list)| list.iter().filter_map(|s| KeybindSequence::parse(s)))
                .collect();

            let mut out = HashMap::with_capacity(defaults_order.len());
            for (aid, def_seqs) in defaults_order {
                let seqs: Vec<KeybindSequence> = if let Some(custom) = overrides.get(aid) {
                    deduplicate_keybind_sequences(custom)
                        .iter()
                        .filter_map(|s| KeybindSequence::parse(s))
                        .collect()
                } else {
                    deduplicate_keybind_sequences(def_seqs)
                        .iter()
                        .filter_map(|s| KeybindSequence::parse(s))
                        .filter(|parsed| {
                            !claimed_by_overrides
                                .iter()
                                .any(|claimed| claimed.conflicts_with(parsed))
                        })
                        .collect()
                };
                out.insert(aid.clone(), seqs);
            }
            out
        }

        let mut entries: Vec<BoundActionEntry> = Vec::new();

        // 1. Browser Shell
        let shell_defaults_map = default_shell_keybinds();
        let shell_order: Vec<(String, Vec<String>)> = ShellCommand::ALL
            .iter()
            .map(|&cmd| {
                let name = cmd.action_name().to_string();
                let def = shell_defaults_map.get(&name).cloned().unwrap_or_default();
                (name, def)
            })
            .collect();
        let mut shell_eff =
            effective_with_intra_scope_stripping(&shell_order, &self.settings.shell_keybinds);
        for &cmd in ShellCommand::ALL {
            let act_name = cmd.action_name();
            let seqs = shell_eff.remove(act_name).unwrap_or_default();
            if !seqs.is_empty() {
                entries.push(BoundActionEntry {
                    key: KeybindDraftKey::Shell(act_name.to_string()),
                    group: ScopeGroup::Shell,
                    scope: scry_core::KeybindScope::Tab,
                    short_scope: "Shell".to_string(),
                    full_scope: "Shell".to_string(),
                    action_label: cmd.description().to_string(),
                    sequences: seqs,
                });
            }
        }

        // 2. Shared Stream & Composer (always active, including standalone)
        let stream_specs = default_stream_keybind_specs();
        let stream_order: Vec<(String, Vec<String>)> = stream_specs
            .iter()
            .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
            .collect();
        let mut stream_eff =
            effective_with_intra_scope_stripping(&stream_order, &self.settings.stream_keybinds);
        for spec in &stream_specs {
            let seqs = stream_eff.remove(&spec.action_id).unwrap_or_default();
            if !seqs.is_empty() {
                entries.push(BoundActionEntry {
                    key: KeybindDraftKey::Stream(spec.action_id.clone()),
                    group: ScopeGroup::Shared,
                    scope: spec.scope.clone(),
                    short_scope: "Shared".to_string(),
                    full_scope: "Shared Stream & Composer".to_string(),
                    action_label: spec.label.clone(),
                    sequences: seqs,
                });
            }
        }

        // 3. Enabled Plugins
        let empty_overrides = HashMap::new();
        for plug in plugins {
            if !self.profile.is_standalone && !plug.enabled {
                continue;
            }
            if plug.keybind_specs.is_empty() {
                continue;
            }
            let ov = self
                .settings
                .plugin_keybinds
                .get(&plug.plugin_id)
                .unwrap_or(&empty_overrides);
            let plug_order: Vec<(String, Vec<String>)> = plug
                .keybind_specs
                .iter()
                .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
                .collect();
            let mut plug_eff = effective_with_intra_scope_stripping(&plug_order, ov);
            let short_name = if plug.short_name.trim().is_empty() {
                plug.plugin_name.clone()
            } else {
                plug.short_name.trim().to_string()
            };
            for spec in &plug.keybind_specs {
                let seqs = plug_eff.remove(&spec.action_id).unwrap_or_default();
                if !seqs.is_empty() {
                    entries.push(BoundActionEntry {
                        key: KeybindDraftKey::Plugin {
                            plugin_id: plug.plugin_id.clone(),
                            action_id: spec.action_id.clone(),
                        },
                        group: ScopeGroup::Plugin(plug.plugin_id.clone()),
                        scope: spec.scope.clone(),
                        short_scope: short_name.clone(),
                        full_scope: plug.plugin_name.clone(),
                        action_label: spec.label.clone(),
                        sequences: seqs,
                    });
                }
            }
        }

        let mut badges = HashMap::new();
        for (idx_a, a) in entries.iter().enumerate() {
            let mut best_match: Option<(u8, &BoundActionEntry, &KeybindSequence)> = None;
            for (idx_b, b) in entries.iter().enumerate() {
                if idx_a == idx_b || a.group == b.group {
                    continue;
                }
                // Two disjoint plugins' Tab shortcuts do not compete on the same tab surface,
                // whereas an open DockablePanel's PanelKeybind CAN overlap another plugin's Tab or PanelKeybind!
                if matches!(
                    (&a.group, &b.group),
                    (ScopeGroup::Plugin(_), ScopeGroup::Plugin(_))
                ) && matches!(a.scope, scry_core::KeybindScope::Tab)
                    && matches!(b.scope, scry_core::KeybindScope::Tab)
                {
                    continue;
                }
                if let Some(conflict_seq) = a
                    .sequences
                    .iter()
                    .find(|sa| b.sequences.iter().any(|sb| sa.conflicts_with(sb)))
                {
                    let priority = match b.group {
                        ScopeGroup::Shell => 0,
                        ScopeGroup::Shared => 1,
                        ScopeGroup::Plugin(_) => 2,
                    };
                    if best_match.as_ref().is_none_or(|(p, _, _)| priority < *p) {
                        best_match = Some((priority, b, conflict_seq));
                    }
                }
            }
            if let Some((_, other, seq)) = best_match {
                let badge =
                    SettingsBadgeSpec::new(other.short_scope.clone(), SettingsTone::Warning)
                    .with_icon(scry_core::IconId::TriangleExclamation)
                    .with_tooltip(format!(
                        "Overlaps {} '{}' ({})",
                        other.full_scope,
                        other.action_label,
                        seq.format_display_for_os()
                    ));
                badges.insert(a.key.clone(), badge);
            }
        }
        badges
    }

    #[allow(clippy::too_many_arguments)]
    fn make_keybind_capture_row(
        &self,
        draft_key: KeybindDraftKey,
        label: String,
        description: Option<String>,
        default_vec: &[String],
        effective_vec: &[String],
        collision_badge: Option<SettingsBadgeSpec>,
        reset_msg: ShellSettingsMessage,
    ) -> SettingsControlSpec<ShellSettingsMessage> {
        let deduped_default = deduplicate_keybind_sequences(default_vec);
        let deduped_effective = deduplicate_keybind_sequences(effective_vec);
        let display_effective: Vec<String> = deduped_effective
            .iter()
            .map(|s| scry_core::format_keybind_for_os(s))
            .collect();
        let effective_csv = display_effective.join(", ");
        let staged_draft = self.keybind_drafts.get(&draft_key).cloned();
        let has_dirty_draft = staged_draft
            .as_ref()
            .is_some_and(|d| d != &effective_csv);
        let shown_csv = staged_draft.unwrap_or_else(|| effective_csv.clone());
        let is_modified = deduped_effective != deduped_default;
        let is_invalid = parse_keybind_sequence_csv(&shown_csv).is_err();

        let active_rec = self
            .recording_keybind
            .as_ref()
            .filter(|r| r.target == draft_key);
        let is_recording = active_rec.is_some();
        let has_steps = active_rec.is_some_and(|r| !r.steps.is_empty());
        let recording_prompt = match active_rec {
            Some(rec) if !rec.steps.is_empty() => format!(
                "{} (Enter to save, Esc to cancel)",
                KeybindSequence {
                    steps: rec.steps.clone()
                }
                .format_display_for_os()
            ),
            _ => "Press keys… (Esc to cancel)".to_string(),
        };

        let target_for_change = draft_key.clone();
        let on_csv_submit =
            (!is_invalid).then(|| ShellSettingsMessage::CommitKeybindDraft(draft_key.clone()));
        let on_csv_blur = Some(ShellSettingsMessage::BlurKeybindDraft(draft_key.clone()));
        let on_csv_cancel = Some(ShellSettingsMessage::CancelKeybindDraft(draft_key.clone()));

        SettingsControlSpec::KeybindCaptureRow {
            label,
            description,
            sequences: display_effective,
            is_modified,
            is_recording,
            recording_prompt,
            collision_badge,
            csv_value: shown_csv,
            has_dirty_draft,
            is_invalid,
            on_csv_change: Some(Arc::new(move |raw_csv| {
                ShellSettingsMessage::UpdateKeybindDraft {
                    target: target_for_change.clone(),
                    raw_csv,
                }
            })),
            on_csv_submit,
            on_csv_blur,
            on_csv_cancel,
            on_start_record: ShellSettingsMessage::StartRecordingKeybind(draft_key),
            on_commit_record: has_steps.then_some(ShellSettingsMessage::CommitRecordingKeybind),
            on_cancel_record: ShellSettingsMessage::CancelRecordingKeybind,
            on_reset: is_modified.then_some(reset_msg),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn keybind_row_matches_filters(
        &self,
        filter_lower: &str,
        modified_only: bool,
        draft_key: &KeybindDraftKey,
        action_id: &str,
        label: &str,
        category_title: &str,
        scope_title: &str,
        default_vec: &[String],
        effective_vec: &[String],
    ) -> bool {
        let deduped_default = deduplicate_keybind_sequences(default_vec);
        let deduped_effective = deduplicate_keybind_sequences(effective_vec);
        let is_modified = deduped_effective != deduped_default;
        let effective_csv = deduped_effective.join(", ");
        let display_effective_csv = deduped_effective
            .iter()
            .map(|s| scry_core::format_keybind_for_os(s))
            .collect::<Vec<_>>()
            .join(", ");
        let shown_csv = self
            .keybind_drafts
            .get(draft_key)
            .cloned()
            .unwrap_or_else(|| display_effective_csv.clone());
        let has_dirty_draft = shown_csv != display_effective_csv;
        let is_recording = self
            .recording_keybind
            .as_ref()
            .is_some_and(|r| &r.target == draft_key);

        if modified_only && !is_modified && !has_dirty_draft && !is_recording {
            return false;
        }

        if !filter_lower.is_empty() {
            let matches_query = action_id.to_lowercase().contains(filter_lower)
                || label.to_lowercase().contains(filter_lower)
                || category_title.to_lowercase().contains(filter_lower)
                || scope_title.to_lowercase().contains(filter_lower)
                || effective_csv.to_lowercase().contains(filter_lower)
                || display_effective_csv.to_lowercase().contains(filter_lower)
                || shown_csv.to_lowercase().contains(filter_lower);
            if !matches_query {
                return false;
            }
        }

        true
    }

    pub(super) fn build_keybindings_spec(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        self.build_keybindings_spec_inner(plugins, false)
    }

    pub(super) fn build_keybindings_spec_for_search(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        self.build_keybindings_spec_inner(plugins, true)
    }

    fn build_keybindings_spec_inner(
        &self,
        plugins: &[PluginSettingsSummary],
        ignore_local_filters: bool,
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::new();
        let filter_lower = if ignore_local_filters {
            String::new()
        } else {
            self.keybind_filter_query.trim().to_lowercase()
        };
        let modified_only = !ignore_local_filters && self.keybind_modified_only;
        let is_filtering = !filter_lower.is_empty() || modified_only;
        let defaults = default_shell_keybinds();
        let overlap_badges = self.collect_cross_scope_overlap_badges(plugins);

        let visible_plugins: Vec<&PluginSettingsSummary> = plugins
            .iter()
            .filter(|p| (self.profile.is_standalone || p.enabled) && !p.keybind_specs.is_empty())
            .collect();

        let eff_scope = if ignore_local_filters {
            KeybindScopeFilter::All
        } else {
            match &self.keybind_scope_filter {
                KeybindScopeFilter::Plugin(pid)
                    if !visible_plugins.iter().any(|p| &p.plugin_id == pid) =>
                {
                    KeybindScopeFilter::All
                }
                other => other.clone(),
            }
        };

        // 0. Search, Modified Only & Scope Filter Header Card
        let mut scope_options = vec![
            SettingsChoiceOption::new(
                "kb_scope_all",
                "All",
                eff_scope == KeybindScopeFilter::All,
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::All),
            ),
            SettingsChoiceOption::new(
                "kb_scope_shared",
                "Shared Stream & Composer",
                eff_scope == KeybindScopeFilter::Shared,
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::Shared),
            ),
            SettingsChoiceOption::new(
                "kb_scope_shell",
                "Shell",
                eff_scope == KeybindScopeFilter::Shell,
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::Shell),
            ),
        ];
        for plug in &visible_plugins {
            scope_options.push(SettingsChoiceOption::new(
                format!("kb_scope_plugin_{}", plug.plugin_id),
                plug.plugin_name.clone(),
                eff_scope == KeybindScopeFilter::Plugin(plug.plugin_id.clone()),
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::Plugin(
                    plug.plugin_id.clone(),
                )),
            ));
        }

        let mut header_controls = vec![
            SettingsControlSpec::TextInput {
                label: "Filter Shortcuts".to_string(),
                description: Some(
                    "Filter actions by name, category, or bound chord sequence.".to_string(),
                ),
                value: self.keybind_filter_query.clone(),
                placeholder: "Filter by action or chord…".to_string(),
                is_password: false,
                input_width: Some(260.0),
                on_input: Arc::new(ShellSettingsMessage::SetKeybindSearchQuery),
                on_submit: None,
                trailing_button: None,
                reset: Some(if !self.keybind_filter_query.is_empty() {
                    SettingsButtonSpec::chip(
                        "Clear",
                        ShellSettingsMessage::SetKeybindSearchQuery(String::new()),
                    )
                } else {
                    SettingsButtonSpec::disabled_chip("Clear")
                }),
            },
            SettingsControlSpec::toggle_with_id(
                "scry_settings_keybind_modified_only",
                "Modified Only",
                Some("Show only shortcuts customized away from factory defaults.".to_string()),
                self.keybind_modified_only,
                ShellSettingsMessage::ToggleKeybindModifiedOnly,
            ),
            SettingsControlSpec::SegmentedChoices {
                label: None,
                description: None,
                options: scope_options,
                trailing_badges: Vec::new(),
                reset: None,
            },
        ];

        let reset_all_buttons =
            if matches!(self.pending_reset, Some(PendingSettingsReset::AllKeybindings)) {
                vec![
                    SettingsButtonSpec::danger(
                        "Confirm Reset All Keybindings",
                        ShellSettingsMessage::ConfirmPendingReset,
                    ),
                    SettingsButtonSpec::secondary(
                        "Cancel",
                        ShellSettingsMessage::CancelPendingReset,
                    ),
                ]
            } else {
                vec![SettingsButtonSpec::secondary(
                    "Reset All Keybindings",
                    ShellSettingsMessage::RequestResetAllKeybindings,
                )]
            };
        header_controls.push(SettingsControlSpec::ButtonRow {
            label: None,
            description: None,
            buttons: reset_all_buttons,
        });

        // 1. Shared Stream & Composer Card (ALWAYS shown when scope is All or Shared, including standalone scry-chan!)
        let mut scope_cards = Vec::new();
        if matches!(eff_scope, KeybindScopeFilter::All | KeybindScopeFilter::Shared) {
            let stream_specs = default_stream_keybind_specs();
            let has_stream_overrides = !self.settings.stream_keybinds.is_empty();
            let mut stream_categories: Vec<String> = Vec::new();
            for spec in &stream_specs {
                let cat = normalize_keybind_category_title(
                    spec.category.as_deref().unwrap_or("Stream Navigation"),
                );
                if !stream_categories.contains(&cat) {
                    stream_categories.push(cat);
                }
            }

            let mut stream_controls = Vec::new();
            for cat in &stream_categories {
                let mut cat_rows = Vec::new();
                for spec in &stream_specs {
                    let spec_cat = normalize_keybind_category_title(
                        spec.category.as_deref().unwrap_or("Stream Navigation"),
                    );
                    if &spec_cat != cat {
                        continue;
                    }
                    let effective_seqs = self
                        .settings
                        .stream_keybinds
                        .get(&spec.action_id)
                        .unwrap_or(&spec.default_sequences);
                    let draft_key = KeybindDraftKey::Stream(spec.action_id.clone());
                    if !self.keybind_row_matches_filters(
                        &filter_lower,
                        modified_only,
                        &draft_key,
                        &spec.action_id,
                        &spec.label,
                        &spec_cat,
                        "Shared Stream & Composer",
                        &spec.default_sequences,
                        effective_seqs,
                    ) {
                        continue;
                    }
                    let badge = overlap_badges.get(&draft_key).cloned();
                    cat_rows.push(self.make_keybind_capture_row(
                        draft_key,
                        spec.label.clone(),
                        Some(spec.action_id.clone()),
                        &spec.default_sequences,
                        effective_seqs,
                        badge,
                        ShellSettingsMessage::ResetStreamKeybind(spec.action_id.clone()),
                    ));
                }
                if !cat_rows.is_empty() {
                    stream_controls.push(SettingsControlSpec::section_header(cat.clone()));
                    stream_controls.extend(cat_rows);
                }
            }

            if !stream_controls.is_empty() || !is_filtering {
                let mut stream_card =
                    SettingsCardSpec::new("Shared Stream & Composer", stream_controls)
                        .with_subtitle("Shared across Unified Feed and participating plugins");
                if has_stream_overrides {
                    stream_card = stream_card.with_reset(
                        "Reset Section",
                        ShellSettingsMessage::ResetAllStreamKeybinds,
                    );
                }
                scope_cards.push(stream_card);
            }
        }

        // 2. Shell Card (38 ShellCommands grouped into 4 Title-Case categories)
        if matches!(eff_scope, KeybindScopeFilter::All | KeybindScopeFilter::Shell) {
            let has_shell_overrides = !self.settings.shell_keybinds.is_empty();
            const SHELL_CATEGORIES: &[&str] = &[
                "Navigation & History",
                "Tabs & Windows",
                "Tree Structure",
                "Search & Appearance",
            ];
            let mut shell_controls = Vec::new();
            for &cat in SHELL_CATEGORIES {
                let mut cat_rows = Vec::new();
                for &cmd in ShellCommand::ALL {
                    if shell_command_category(cmd) != cat {
                        continue;
                    }
                    let act_name = cmd.action_name();
                    let desc = cmd.description();
                    let default_vec = defaults.get(act_name).cloned().unwrap_or_default();
                    let effective_vec = self
                        .settings
                        .shell_keybinds
                        .get(act_name)
                        .cloned()
                        .unwrap_or_else(|| default_vec.clone());
                    let draft_key = KeybindDraftKey::Shell(act_name.to_string());
                    if !self.keybind_row_matches_filters(
                        &filter_lower,
                        modified_only,
                        &draft_key,
                        act_name,
                        desc,
                        cat,
                        "Shell",
                        &default_vec,
                        &effective_vec,
                    ) {
                        continue;
                    }
                    let badge = overlap_badges.get(&draft_key).cloned();
                    cat_rows.push(self.make_keybind_capture_row(
                        draft_key,
                        desc.to_string(),
                        Some(act_name.to_string()),
                        &default_vec,
                        &effective_vec,
                        badge,
                        ShellSettingsMessage::ResetShellKeybind(act_name.to_string()),
                    ));
                }
                if !cat_rows.is_empty() {
                    shell_controls.push(SettingsControlSpec::section_header(cat));
                    shell_controls.extend(cat_rows);
                }
            }

            if !shell_controls.is_empty() || !is_filtering {
                let mut shell_card = SettingsCardSpec::new("Shell", shell_controls)
                    .with_subtitle("Global window, tab tree, history, and search shortcuts");
                if has_shell_overrides {
                    shell_card = shell_card.with_reset(
                        "Reset Section",
                        ShellSettingsMessage::ResetAllShellKeybinds,
                    );
                }
                scope_cards.push(shell_card);
            }
        }

        // 3. Per-Plugin Keybind Cards
        for plug in &visible_plugins {
            let show_plug = match &eff_scope {
                KeybindScopeFilter::All => true,
                KeybindScopeFilter::Plugin(pid) => pid == &plug.plugin_id,
                _ => false,
            };
            if !show_plug {
                continue;
            }
            let plug_overrides = self.settings.plugin_keybinds.get(&plug.plugin_id);
            let has_plug_overrides = plug_overrides.is_some_and(|m| !m.is_empty());

            let mut category_order: Vec<String> = Vec::new();
            for spec in &plug.keybind_specs {
                let cat = normalize_keybind_category_title(
                    spec.category
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("General"),
                );
                if !category_order.contains(&cat) {
                    category_order.push(cat);
                }
            }

            let mut plug_controls = Vec::new();
            for cat in &category_order {
                let mut cat_rows = Vec::new();
                for spec in &plug.keybind_specs {
                    let spec_cat = normalize_keybind_category_title(
                        spec.category
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("General"),
                    );
                    if &spec_cat != cat {
                        continue;
                    }
                    let effective_seqs = plug_overrides
                        .and_then(|m| m.get(&spec.action_id))
                        .unwrap_or(&spec.default_sequences);
                    let draft_key = KeybindDraftKey::Plugin {
                        plugin_id: plug.plugin_id.clone(),
                        action_id: spec.action_id.clone(),
                    };
                    if !self.keybind_row_matches_filters(
                        &filter_lower,
                        modified_only,
                        &draft_key,
                        &spec.action_id,
                        &spec.label,
                        &spec_cat,
                        &plug.plugin_name,
                        &spec.default_sequences,
                        effective_seqs,
                    ) {
                        continue;
                    }
                    let badge = overlap_badges.get(&draft_key).cloned();
                    cat_rows.push(self.make_keybind_capture_row(
                        draft_key,
                        spec.label.clone(),
                        Some(spec.action_id.clone()),
                        &spec.default_sequences,
                        effective_seqs,
                        badge,
                        ShellSettingsMessage::ResetPluginKeybind {
                            plugin_id: plug.plugin_id.clone(),
                            action_id: spec.action_id.clone(),
                        },
                    ));
                }
                if !cat_rows.is_empty() {
                    plug_controls.push(SettingsControlSpec::section_header(cat.clone()));
                    plug_controls.extend(cat_rows);
                }
            }

            if !plug_controls.is_empty() || !is_filtering {
                let mut plug_card = SettingsCardSpec::new(&plug.plugin_name, plug_controls);
                if has_plug_overrides {
                    plug_card = plug_card.with_reset(
                        "Reset Section",
                        ShellSettingsMessage::ResetAllPluginKeybinds(plug.plugin_id.clone()),
                    );
                }
                scope_cards.push(plug_card);
            }
        }

        if scope_cards.is_empty() && is_filtering {
            header_controls.push(SettingsControlSpec::InfoCallout {
                id: None,
                text: "No shortcuts match the current filter.".to_string(),
                tone: SettingsTone::Muted,
                trailing_button: None,
            });
        }

        if !ignore_local_filters {
            cards.push(
                SettingsCardSpec::new("Keyboard Shortcuts", header_controls).with_subtitle(
                    "Type chord names directly (Enter or unfocus to save) or click Record to capture live key sequences.",
                ),
            );
        }
        cards.extend(scope_cards);

        SettingsSectionSpec::new(cards)
    }

}

fn normalize_keybind_category_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "General".to_string();
    }
    let has_alpha = trimmed.chars().any(|c| c.is_ascii_alphabetic());
    let is_all_caps =
        has_alpha && !trimmed.chars().any(|c| c.is_ascii_lowercase());
    if !is_all_caps {
        return trimmed.to_string();
    }
    const PRESERVED_ACRONYMS: &[&str] = &["UI", "URL", "ID", "API", "QR"];
    const LOWER_WORDS: &[&str] = &["AND", "OR", "IN", "ON", "TO", "OF", "FOR", "BY"];
    trimmed
        .split_whitespace()
        .enumerate()
        .map(|(idx, word)| {
            if word == "&" {
                return "&".to_string();
            }
            if PRESERVED_ACRONYMS.contains(&word) {
                return word.to_string();
            }
            if idx > 0 && LOWER_WORDS.contains(&word) {
                return word.to_ascii_lowercase();
            }
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    format!(
                        "{}{}",
                        first.to_ascii_uppercase(),
                        chars.as_str().to_ascii_lowercase()
                    )
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

