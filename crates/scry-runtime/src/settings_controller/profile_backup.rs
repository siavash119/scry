use std::path::{Path, PathBuf};

use scry_core::{PluginKeybindSpec, SettingsBundle, ShellSettings};

use crate::route::SettingsStatus;
use crate::settings_spec::{
    SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsControlSpec,
    SettingsPathRowData, SettingsSectionSpec, SettingsTone,
};

use super::{
    PendingSettingsReset, PickerAction, SettingsBackupStatus, SettingsController, SettingsEvent,
    SettingsEventInner, SettingsIoFuture, SettingsOutcome, SettingsPluginHost,
    ShellSettingsMessage,
};

/// Which profile storage location is being inspected or relocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePathKind {
    ConfigDir,
    DataDir,
    SessionFile,
}


/// Summary of a registered plugin's metadata, settings sections, and keybind specs.
#[derive(Debug, Clone)]
pub struct PluginSettingsSummary {
    pub plugin_id: String,
    pub plugin_name: String,
    pub short_name: String,
    pub description: String,
    pub enabled: bool,
    pub sections: Vec<(String, String)>,
    pub keybind_specs: Vec<PluginKeybindSpec>,
}


impl SettingsController {
    pub(super) fn sync_profile_drafts(&mut self, update_backup_default: bool) {
        self.profile_config_dir_draft = self.profile.config_dir.to_string_lossy().into_owned();
        self.profile_data_dir_draft = self.profile.data_dir.to_string_lossy().into_owned();
        self.profile_session_file_draft = self
            .profile
            .session_file_path()
            .to_string_lossy()
            .into_owned();
        if update_backup_default {
            self.backup_path_draft = self
                .profile
                .default_settings_backup_path()
                .to_string_lossy()
                .into_owned();
        }
        self.screenshots_dir_draft = self
            .profile
            .effective_screenshots_dir(&self.settings)
            .to_string_lossy()
            .into_owned();
        self.saved_media_dir_draft = self
            .profile
            .effective_saved_media_dir(&self.settings)
            .to_string_lossy()
            .into_owned();
    }

    pub fn backup_path_draft(&self) -> &str {
        &self.backup_path_draft
    }

    fn resolved_backup_path(&self) -> PathBuf {
        let trimmed = self.backup_path_draft.trim();
        if trimmed.is_empty() {
            self.profile.default_settings_backup_path()
        } else {
            PathBuf::from(trimmed)
        }
    }


    pub fn profile_path_draft(&self, kind: ProfilePathKind) -> &str {
        match kind {
            ProfilePathKind::ConfigDir => &self.profile_config_dir_draft,
            ProfilePathKind::DataDir => &self.profile_data_dir_draft,
            ProfilePathKind::SessionFile => &self.profile_session_file_draft,
        }
    }


    pub fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) -> SettingsOutcome {
        self.settings.set_plugin_enabled(plugin_id, enabled);
        self.persist_shell_settings();
        let mut out = SettingsOutcome::none();
        out.activate_current_tab = enabled;
        out
    }

    pub fn move_plugin_priority(
        &mut self,
        plugin_id: &str,
        up: bool,
        host: &impl SettingsPluginHost,
    ) {
        let reg_ids = host.registered_ids();
        self.settings.move_plugin_priority(&reg_ids, plugin_id, up);
        self.persist_shell_settings();
    }

    pub fn set_backup_path_draft(&mut self, draft: impl Into<String>) {
        self.backup_path_draft = draft.into();
    }

    pub fn reset_backup_path(&mut self) {
        self.backup_path_draft = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .into_owned();
    }

    pub fn open_backup_folder(&mut self) {
        let dir = self
            .resolved_backup_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.profile.config_dir.clone());
        self.open_folder(dir);
    }

    fn export_bundle(&self, host: &impl SettingsPluginHost) -> SettingsBundle {
        let plugins = host.export_all_plugin_settings();
        SettingsBundle::new(self.settings.for_portable_export(), plugins)
    }

    pub fn import_bundle(
        &mut self,
        source_label: &Path,
        bundle: SettingsBundle,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let mut writer = |path: &Path, json: &str| self.io.write_text_file(path, json);
        let applied_count = match host.import_all_plugin_settings_with_writer(
            &bundle.plugins,
            &self.profile,
            &self.settings,
            &mut writer,
        ) {
            Ok(n) => n,
            Err(err) => {
                self.status = Some(SettingsBackupStatus::Error(err));
                return SettingsOutcome::none();
            }
        };

        let prev_cfg = self.settings.custom_config_dir.clone();
        let prev_data = self.settings.custom_data_dir.clone();
        let prev_sess = self.settings.custom_session_file.clone();
        self.settings = bundle.shell.normalized();
        if self.settings.custom_config_dir.is_none() {
            self.settings.custom_config_dir = prev_cfg;
        }
        if self.settings.custom_data_dir.is_none() {
            self.settings.custom_data_dir = prev_data;
        }
        if self.settings.custom_session_file.is_none() {
            self.settings.custom_session_file = prev_sess;
        }
        self.profile.apply_shell_path_overrides(&self.settings);
        let prev_backup = self.backup_path_draft.clone();
        self.clear_all_drafts();
        if !prev_backup.trim().is_empty() {
            self.backup_path_draft = prev_backup;
        }
        self.refresh_cached_colors();
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
        host.sync_shell_settings(&self.settings);
        self.persist_shell_settings();
        self.status = Some(SettingsBackupStatus::Success(format!(
            "Imported Browser Shell settings and {} plugin profile(s) from {}",
            applied_count,
            source_label.display()
        )));

        let mut out = SettingsOutcome::none().with_rebind(true);
        out.activate_current_tab = true;
        out
    }

    pub fn export_to_path(
        &mut self,
        path: &Path,
        host: &impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let bundle = self.export_bundle(host);
        match self.io.export_bundle(path.to_path_buf(), bundle) {
            SettingsIoFuture::Immediate(res) => {
                self.finish_export(res);
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => SettingsOutcome::none().with_async_task(Box::pin(
                async move { SettingsEvent(SettingsEventInner::ExportCompleted(fut.await)) },
            )),
        }
    }

    pub fn import_from_path(
        &mut self,
        path: &Path,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match self.io.import_bundle(path.to_path_buf()) {
            SettingsIoFuture::Immediate(Ok((p, bundle))) => self.import_bundle(&p, bundle, host),
            SettingsIoFuture::Immediate(Err(err)) => {
                self.status = Some(SettingsBackupStatus::Error(err));
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => SettingsOutcome::none().with_async_task(Box::pin(
                async move {
                    SettingsEvent(SettingsEventInner::ImportCompleted(
                        fut.await.map(Box::new),
                    ))
                },
            )),
        }
    }

    pub fn export_to_draft_path(&mut self, host: &impl SettingsPluginHost) -> SettingsOutcome {
        let target = self.resolved_backup_path();
        if self.backup_path_draft.trim().is_empty() {
            self.backup_path_draft = target.to_string_lossy().into_owned();
        }
        self.export_to_path(&target, host)
    }

    pub fn import_from_draft_path(
        &mut self,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let target = self.resolved_backup_path();
        if self.backup_path_draft.trim().is_empty() {
            self.backup_path_draft = target.to_string_lossy().into_owned();
        }
        self.import_from_path(&target, host)
    }

    pub(super) fn finish_export(&mut self, res: Result<PathBuf, String>) {
        match res {
            Ok(path) => {
                self.status = Some(SettingsBackupStatus::Success(format!(
                    "Exported all settings to {}",
                    path.display()
                )));
            }
            Err(err) => {
                self.status = Some(SettingsBackupStatus::Error(err));
            }
        }
    }

    pub fn reset_all(&mut self, host: &mut impl SettingsPluginHost) -> SettingsOutcome {
        let prev_default_backup = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .into_owned();
        let was_default_backup = self.backup_path_draft.trim() == prev_default_backup;
        let preserved_backup = self.backup_path_draft.clone();

        self.settings = ShellSettings::default();
        self.profile.apply_shell_path_overrides(&self.settings);
        self.clear_all_drafts();
        if !was_default_backup && !preserved_backup.trim().is_empty() {
            self.backup_path_draft = preserved_backup;
        }
        self.refresh_cached_colors();
        {
            let mut writer = |path: &Path, json: &str| self.io.write_text_file(path, json);
            host.reset_all_plugin_settings_with_writer(
                &self.profile,
                &self.settings,
                &mut writer,
            );
        }
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
        host.sync_shell_settings(&self.settings);
        self.persist_shell_settings();
        self.status = Some(SettingsBackupStatus::Success(
            "Reset all Browser Shell and plugin settings to factory defaults.".to_string(),
        ));

        let mut out = SettingsOutcome::none().with_rebind(false);
        out.activate_current_tab = true;
        out.save_session = true;
        out
    }

    pub fn reset_plugin(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        self.settings.plugin_keybinds.remove(plugin_id);
        self.settings.plugin_themes.remove(plugin_id);
        self.refresh_cached_colors();
        {
            let mut writer = |path: &Path, json: &str| self.io.write_text_file(path, json);
            let _ = host.reset_plugin_settings_with_writer(
                plugin_id,
                &self.profile,
                &self.settings,
                &mut writer,
            );
        }
        host.sync_shell_settings(&self.settings);
        self.clear_plugin_drafts(plugin_id);
        host.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
        self.pending_reset = None;
        self.status = Some(SettingsBackupStatus::Success(format!(
            "Reset {plugin_name} settings, keybindings, and theme override to factory defaults."
        )));

        let mut out = SettingsOutcome::none().with_rebind(false);
        out.activate_current_tab = true;
        out
    }

    pub fn set_profile_path_draft(&mut self, kind: ProfilePathKind, draft: impl Into<String>) {
        let val = draft.into();
        match kind {
            ProfilePathKind::ConfigDir => self.profile_config_dir_draft = val,
            ProfilePathKind::DataDir => self.profile_data_dir_draft = val,
            ProfilePathKind::SessionFile => self.profile_session_file_draft = val,
        }
    }

    pub fn save_profile_path_draft(&mut self, kind: ProfilePathKind) -> SettingsOutcome {
        let raw = self.profile_path_draft(kind).trim().to_string();
        if raw.is_empty() {
            let label = match kind {
                ProfilePathKind::ConfigDir => "Config Directory",
                ProfilePathKind::DataDir => "Data Directory",
                ProfilePathKind::SessionFile => "Session File",
            };
            self.status = Some(SettingsStatus::Error(format!(
                "{label} cannot be empty (use Reset to restore default)."
            )));
            return SettingsOutcome::none();
        }
        self.relocate_profile_path(kind, Some(PathBuf::from(raw)))
    }

    pub fn open_profile_folder(&mut self, kind: ProfilePathKind) {
        let dir = match kind {
            ProfilePathKind::ConfigDir => self.profile.config_dir.clone(),
            ProfilePathKind::DataDir => self.profile.data_dir.clone(),
            ProfilePathKind::SessionFile => self
                .profile
                .session_file_path()
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.profile.data_dir.clone()),
        };
        self.open_folder(dir);
    }

    pub fn relocate_profile_path(
        &mut self,
        kind: ProfilePathKind,
        new_path: Option<PathBuf>,
    ) -> SettingsOutcome {
        match kind {
            ProfilePathKind::ConfigDir => {
                let prev_default_backup = self
                    .profile
                    .default_settings_backup_path()
                    .to_string_lossy()
                    .into_owned();
                let was_default_backup = self.backup_path_draft.trim() == prev_default_backup;
                self.settings.custom_config_dir = new_path
                    .filter(|p| !p.as_os_str().is_empty() && p != &self.profile.default_config_dir);
                self.profile.apply_shell_path_overrides(&self.settings);
                self.sync_profile_drafts(was_default_backup);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(format!(
                    "Saved Config Directory: {}",
                    self.profile.config_dir.display()
                )));
                SettingsOutcome::none().with_rebind(true)
            }
            ProfilePathKind::DataDir => {
                self.settings.custom_data_dir = new_path
                    .filter(|p| !p.as_os_str().is_empty() && p != &self.profile.default_data_dir);
                self.profile.apply_shell_path_overrides(&self.settings);
                self.sync_profile_drafts(false);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(format!(
                    "Saved Data Directory: {}",
                    self.profile.data_dir.display()
                )));
                let mut out = SettingsOutcome::none().with_rebind(true);
                out.save_session = true;
                out
            }
            ProfilePathKind::SessionFile => {
                let default_sess = self.profile.default_session_file_path();
                self.settings.custom_session_file =
                    new_path.filter(|p| !p.as_os_str().is_empty() && p != &default_sess);
                self.profile.apply_shell_path_overrides(&self.settings);
                self.sync_profile_drafts(false);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(format!(
                    "Saved Session File: {}",
                    self.profile.session_file_path().display()
                )));
                let mut out = SettingsOutcome::none();
                out.save_session = true;
                out
            }
        }
    }

    fn browse_profile_path(&mut self, kind: ProfilePathKind) -> SettingsOutcome {
        let raw = self.profile_path_draft(kind).trim();
        let start = if raw.is_empty() {
            match kind {
                ProfilePathKind::ConfigDir => self.profile.config_dir.clone(),
                ProfilePathKind::DataDir => self.profile.data_dir.clone(),
                ProfilePathKind::SessionFile => self.profile.session_file_path(),
            }
        } else {
            PathBuf::from(raw)
        };
        match self.io.pick_profile_path(kind, start) {
            PickerAction::Immediate(Some(path)) => self.relocate_profile_path(kind, Some(path)),
            PickerAction::Immediate(None) => SettingsOutcome::none(),
            PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
        }
    }

    pub(super) fn handle_profile_backup_message(
        &mut self,
        msg: ShellSettingsMessage,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match msg {
            ShellSettingsMessage::TogglePluginEnabled { plugin_id, enabled } => {
                self.set_plugin_enabled(&plugin_id, enabled)
            }
            ShellSettingsMessage::MovePluginPriority { plugin_id, up } => {
                self.move_plugin_priority(&plugin_id, up, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BackupPathChanged(val) => {
                self.set_backup_path_draft(val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BrowseSettingsBackupFile => {
                let default_path = self.resolved_backup_path();
                match self.io.pick_backup_file(default_path) {
                    PickerAction::Immediate(Some(path)) => {
                        self.backup_path_draft = path.to_string_lossy().into_owned();
                        SettingsOutcome::none()
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::OpenBackupFolder => {
                self.open_backup_folder();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetSettingsBackupPath => {
                self.reset_backup_path();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BrowseExportSettingsFile => {
                let default_path = self.resolved_backup_path();
                match self.io.pick_export_file(default_path) {
                    PickerAction::Immediate(Some(path)) => {
                        self.backup_path_draft = path.to_string_lossy().into_owned();
                        self.export_to_path(&path, host)
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::BrowseImportSettingsFile => {
                let default_path = self.resolved_backup_path();
                match self.io.pick_import_file(default_path) {
                    PickerAction::Immediate(Some(path)) => {
                        self.backup_path_draft = path.to_string_lossy().into_owned();
                        self.import_from_path(&path, host)
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::ExportAllSettings => self.export_to_draft_path(host),
            ShellSettingsMessage::ImportAllSettings => self.import_from_draft_path(host),
            ShellSettingsMessage::ProfileConfigDirChanged(val) => {
                self.set_profile_path_draft(ProfilePathKind::ConfigDir, val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveProfileConfigDir => {
                self.save_profile_path_draft(ProfilePathKind::ConfigDir)
            }
            ShellSettingsMessage::BrowseProfileConfigDir => {
                self.browse_profile_path(ProfilePathKind::ConfigDir)
            }
            ShellSettingsMessage::OpenProfileConfigFolder => {
                self.open_profile_folder(ProfilePathKind::ConfigDir);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetProfileConfigDir => {
                self.relocate_profile_path(ProfilePathKind::ConfigDir, None)
            }
            ShellSettingsMessage::ProfileDataDirChanged(val) => {
                self.set_profile_path_draft(ProfilePathKind::DataDir, val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveProfileDataDir => {
                self.save_profile_path_draft(ProfilePathKind::DataDir)
            }
            ShellSettingsMessage::BrowseProfileDataDir => {
                self.browse_profile_path(ProfilePathKind::DataDir)
            }
            ShellSettingsMessage::OpenProfileDataFolder => {
                self.open_profile_folder(ProfilePathKind::DataDir);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetProfileDataDir => {
                self.relocate_profile_path(ProfilePathKind::DataDir, None)
            }
            ShellSettingsMessage::ProfileSessionFileChanged(val) => {
                self.set_profile_path_draft(ProfilePathKind::SessionFile, val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveProfileSessionFile => {
                self.save_profile_path_draft(ProfilePathKind::SessionFile)
            }
            ShellSettingsMessage::BrowseProfileSessionFile => {
                self.browse_profile_path(ProfilePathKind::SessionFile)
            }
            ShellSettingsMessage::OpenProfileSessionFolder => {
                self.open_profile_folder(ProfilePathKind::SessionFile);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetProfileSessionFile => {
                self.relocate_profile_path(ProfilePathKind::SessionFile, None)
            }
            ShellSettingsMessage::RequestResetPluginSettings {
                plugin_id,
                plugin_name,
            } => {
                self.request_reset(PendingSettingsReset::PluginSettings {
                    plugin_id,
                    plugin_name,
                });
                SettingsOutcome::none()
            }
            ShellSettingsMessage::RequestResetAllSettings => {
                self.request_reset(PendingSettingsReset::AllSettings);
                SettingsOutcome::none()
            }
            _ => SettingsOutcome::none(),
        }
    }

    pub(super) fn build_plugins_spec(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::with_capacity(plugins.len() + 1);
        cards.push(
            SettingsCardSpec::new(
                "Installed Plugins & URL Routing Priority",
                vec![SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "Enabled plugins are queried from top to bottom when routing URLs. Disabling a plugin preserves its open tabs non-destructively as dormant tabs.".to_string(),
                    tone: SettingsTone::Info,
                    trailing_button: None,
                }],
            ),
        );

        for (idx, plug) in plugins.iter().enumerate() {
            let status_badge = if plug.enabled { "Enabled" } else { "Disabled" };
            let tone = if plug.enabled {
                SettingsTone::Success
            } else {
                SettingsTone::Muted
            };
            let mut action_btns = Vec::new();
            if idx > 0 {
                action_btns.push(SettingsButtonSpec::secondary(
                    "↑",
                    ShellSettingsMessage::MovePluginPriority {
                        plugin_id: plug.plugin_id.clone(),
                        up: true,
                    },
                ));
            }
            if idx + 1 < plugins.len() {
                action_btns.push(SettingsButtonSpec::secondary(
                    "↓",
                    ShellSettingsMessage::MovePluginPriority {
                        plugin_id: plug.plugin_id.clone(),
                        up: false,
                    },
                ));
            }
            if plug.enabled
                && let Some((sid, _)) = plug.sections.first()
            {
                action_btns.push(SettingsButtonSpec::secondary(
                    "Configure",
                    ShellSettingsMessage::SelectSection(format!("{}:{sid}", plug.plugin_id)),
                ));
            }
            action_btns.push(SettingsButtonSpec::secondary(
                if plug.enabled { "Disable" } else { "Enable" },
                ShellSettingsMessage::TogglePluginEnabled {
                    plugin_id: plug.plugin_id.clone(),
                    enabled: !plug.enabled,
                },
            ));

            let current_theme = self
                .settings
                .plugin_themes
                .get(&plug.plugin_id)
                .map(|o| o.theme.as_str());
            let theme_opts =
                self.build_plugin_theme_override_options(&plug.plugin_id, current_theme);
            let theme_reset = current_theme.is_some().then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    ShellSettingsMessage::SetPluginThemeOverride {
                        plugin_id: plug.plugin_id.clone(),
                        theme: None,
                    },
                )
            });

            cards.push(
                SettingsCardSpec::new(
                    format!("#{} {}", idx + 1, plug.plugin_name),
                    vec![
                        SettingsControlSpec::StatusBadges {
                            badges: vec![SettingsBadgeSpec::new(
                                format!("({}) — {status_badge}", plug.plugin_id),
                                tone,
                            )],
                        },
                        SettingsControlSpec::ButtonRow {
                            label: Some("Routing & Status".to_string()),
                            description: None,
                            buttons: action_btns,
                        },
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Theme Override".to_string()),
                            description: Some(
                                "Per-plugin palette preference when viewing tabs owned by this plugin."
                                    .to_string(),
                            ),
                            options: theme_opts,
                            trailing_badges: Vec::new(),
                            reset: theme_reset,
                        },
                    ],
                )
                .with_subtitle(plug.description.clone()),
            );
        }

        SettingsSectionSpec::new(cards)
    }

    pub(super) fn build_backup_spec(&self) -> SettingsSectionSpec<ShellSettingsMessage> {
        let default_backup_str = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .into_owned();
        let show_backup_reset = self.backup_path_draft.trim() != default_backup_str;

        let mut backup_path_data = SettingsPathRowData::new(
            "Settings Bundle Backup File",
            "Path to settings-backup.json...",
            &self.backup_path_draft,
            &default_backup_str,
            ShellSettingsMessage::BackupPathChanged,
        )
        .with_on_browse(ShellSettingsMessage::BrowseSettingsBackupFile)
        .with_open_folder(ShellSettingsMessage::OpenBackupFolder)
        .with_reset(show_backup_reset.then_some(ShellSettingsMessage::ResetSettingsBackupPath));
        backup_path_data.show_active_caption = false;

        let bundle_card = SettingsCardSpec::new(
            "Export & Import Settings Bundle",
            vec![
                SettingsControlSpec::PathRow(backup_path_data),
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: vec![
                        SettingsButtonSpec::secondary(
                            "Export All Settings",
                            ShellSettingsMessage::ExportAllSettings,
                        ),
                        SettingsButtonSpec::secondary(
                            "Export to File…",
                            ShellSettingsMessage::BrowseExportSettingsFile,
                        ),
                        SettingsButtonSpec::secondary(
                            "Import All Settings",
                            ShellSettingsMessage::ImportAllSettings,
                        ),
                        SettingsButtonSpec::secondary(
                            "Import from File…",
                            ShellSettingsMessage::BrowseImportSettingsFile,
                        ),
                    ],
                },
            ],
        )
        .with_subtitle(
            "Saves or restores Browser Shell preferences and every registered plugin's configuration in a single portable JSON file. Authentication cookies, open tab sessions, and downloaded archives are never exported or overwritten.",
        );

        let default_config_str = self.profile.default_config_dir.to_string_lossy().into_owned();
        let default_data_str = self.profile.default_data_dir.to_string_lossy().into_owned();
        let default_session_str = self
            .profile
            .default_session_file_path()
            .to_string_lossy()
            .into_owned();
        let active_config_str = self.profile.config_dir.to_string_lossy().into_owned();
        let active_data_str = self.profile.data_dir.to_string_lossy().into_owned();
        let active_session_str = self
            .profile
            .session_file_path()
            .to_string_lossy()
            .into_owned();

        let is_config_custom = self.profile.config_dir != self.profile.default_config_dir;
        let is_data_custom = self.profile.data_dir != self.profile.default_data_dir;
        let is_session_custom = self.profile.custom_session_file.is_some();

        let show_config_reset =
            is_config_custom || self.profile_config_dir_draft.trim() != default_config_str;
        let show_data_reset =
            is_data_custom || self.profile_data_dir_draft.trim() != default_data_str;
        let show_session_reset =
            is_session_custom || self.profile_session_file_draft.trim() != default_session_str;

        let mut cfg_row = SettingsPathRowData::new(
            "Config Directory",
            "Path to config directory...",
            &self.profile_config_dir_draft,
            &active_config_str,
            ShellSettingsMessage::ProfileConfigDirChanged,
        )
        .with_save(ShellSettingsMessage::SaveProfileConfigDir)
        .with_on_browse(ShellSettingsMessage::BrowseProfileConfigDir)
        .with_open_folder(ShellSettingsMessage::OpenProfileConfigFolder)
        .with_reset(show_config_reset.then_some(ShellSettingsMessage::ResetProfileConfigDir));
        cfg_row.show_active_caption = is_config_custom;

        let mut data_row = SettingsPathRowData::new(
            "Data Directory",
            "Path to data directory...",
            &self.profile_data_dir_draft,
            &active_data_str,
            ShellSettingsMessage::ProfileDataDirChanged,
        )
        .with_save(ShellSettingsMessage::SaveProfileDataDir)
        .with_on_browse(ShellSettingsMessage::BrowseProfileDataDir)
        .with_open_folder(ShellSettingsMessage::OpenProfileDataFolder)
        .with_reset(show_data_reset.then_some(ShellSettingsMessage::ResetProfileDataDir));
        data_row.show_active_caption = is_data_custom;

        let mut sess_row = SettingsPathRowData::new(
            "Session File",
            "Path to tab_tree_session.json...",
            &self.profile_session_file_draft,
            &active_session_str,
            ShellSettingsMessage::ProfileSessionFileChanged,
        )
        .with_save(ShellSettingsMessage::SaveProfileSessionFile)
        .with_on_browse(ShellSettingsMessage::BrowseProfileSessionFile)
        .with_open_folder(ShellSettingsMessage::OpenProfileSessionFolder)
        .with_reset(show_session_reset.then_some(ShellSettingsMessage::ResetProfileSessionFile));
        sess_row.show_active_caption = is_session_custom;

        let profile_paths_card = SettingsCardSpec::new(
            "Active Profile Paths",
            vec![
                SettingsControlSpec::PathRow(cfg_row),
                SettingsControlSpec::PathRow(data_row),
                SettingsControlSpec::PathRow(sess_row),
            ],
        )
        .with_subtitle(
            "Configure where Browser Shell preferences, plugin data, and Tree Style Tab sessions are stored for this profile.",
        );

        let is_confirming_all =
            matches!(self.pending_reset, Some(PendingSettingsReset::AllSettings));
        let reset_controls = if is_confirming_all {
            vec![
                SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "Confirm resetting all Browser Shell and plugin settings to factory defaults?"
                        .to_string(),
                    tone: SettingsTone::Danger,
                    trailing_button: None,
                },
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: vec![
                        SettingsButtonSpec::danger(
                            "Confirm Reset All",
                            ShellSettingsMessage::ConfirmPendingReset,
                        ),
                        SettingsButtonSpec::secondary(
                            "Cancel",
                            ShellSettingsMessage::CancelPendingReset,
                        ),
                    ],
                },
            ]
        } else {
            vec![SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![SettingsButtonSpec::danger(
                    "Reset All Settings to Default",
                    ShellSettingsMessage::RequestResetAllSettings,
                )],
            }]
        };
        let reset_card = SettingsCardSpec::new("Reset All Settings to Default", reset_controls)
            .with_subtitle(
                "Restores factory defaults across Browser Shell themes, keybindings, plugin routing, profile paths, and all registered plugin settings immediately. Cookies, open tabs, and local archives are preserved.",
            );

        SettingsSectionSpec::new(vec![bundle_card, profile_paths_card, reset_card])
    }
}
