//! Deep shared declarative **Archiving & Rolling Cache** settings card, action enum, and pure
//! reducers reused across Global Settings (`SettingsController`), `ChanPlugin`, `XPlugin`,
//! `RedditPlugin`, and `RssPlugin`.

use std::sync::Arc;

use scry_core::{
    ArchiveSettings, DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB,
    PluginArchiveOverride, RetentionPolicy,
};

use crate::settings_spec::{
    SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec,
    SettingsInlineInput, SettingsPathRowData, SettingsTone,
};

pub const MAX_ROLLING_AGE_DAYS: u32 = 36_500;
pub const MAX_ROLLING_SIZE_MIB: u32 = 1_048_576;

/// Clamps a parsed rolling-cache max-age value in days (`0` = unlimited).
pub fn clamp_rolling_age_days(days: u32) -> u32 {
    days.min(MAX_ROLLING_AGE_DAYS)
}

/// Clamps a parsed rolling-cache disk budget in MiB (`0` = unlimited).
pub fn clamp_rolling_size_mib(mib: u32) -> u32 {
    mib.min(MAX_ROLLING_SIZE_MIB)
}

/// Steps rolling max age days by `delta`, clamping to `[0, MAX_ROLLING_AGE_DAYS]`.
pub fn step_rolling_age_days(current: u32, delta: i32) -> u32 {
    (i64::from(current) + i64::from(delta)).clamp(0, i64::from(MAX_ROLLING_AGE_DAYS)) as u32
}

/// Steps rolling max size MiB by `delta`, clamping to `[0, MAX_ROLLING_SIZE_MIB]`.
pub fn step_rolling_size_mib(current: u32, delta: i32) -> u32 {
    (i64::from(current) + i64::from(delta)).clamp(0, i64::from(MAX_ROLLING_SIZE_MIB)) as u32
}

/// Formats a concise one-line summary of an [`ArchiveSettings`] snapshot (used in inherited
/// callouts across plugins).
pub fn format_archive_settings_summary(settings: ArchiveSettings) -> String {
    let age = if settings.rolling_max_age_days == 0 {
        "Unlimited".to_string()
    } else {
        format!("{} days", settings.rolling_max_age_days)
    };
    let size = if settings.rolling_max_size_mib == 0 {
        "Unlimited".to_string()
    } else {
        format!("{} MiB", settings.rolling_max_size_mib)
    };
    let media = if settings.archive_full_media_by_default {
        "Full media on archive"
    } else {
        "Metadata + thumbnails on archive"
    };
    format!(
        "Inheriting Global: {} · Rolling cache: {} / {} · {}",
        settings.retention_policy.label(),
        age,
        size,
        media,
    )
}

/// Live text drafts for the two numeric rolling-cache steppers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveSettingsDrafts {
    pub max_age_days: String,
    pub max_size_mib: String,
}

impl ArchiveSettingsDrafts {
    pub fn from_settings(settings: ArchiveSettings) -> Self {
        Self {
            max_age_days: settings.rolling_max_age_days.to_string(),
            max_size_mib: settings.rolling_max_size_mib.to_string(),
        }
    }

    pub fn sync_from(&mut self, settings: ArchiveSettings) {
        self.max_age_days = settings.rolling_max_age_days.to_string();
        self.max_size_mib = settings.rolling_max_size_mib.to_string();
    }

    /// Filters non-digits, updates the age draft, and returns `Some(clamped_days)` when valid.
    pub fn update_age_draft(&mut self, raw: &str) -> Option<u32> {
        let digits: String = raw.chars().filter(char::is_ascii_digit).take(5).collect();
        self.max_age_days = digits.clone();
        digits.parse::<u32>().ok().map(clamp_rolling_age_days)
    }

    /// Filters non-digits, updates the size draft, and returns `Some(clamped_mib)` when valid.
    pub fn update_size_draft(&mut self, raw: &str) -> Option<u32> {
        let digits: String = raw.chars().filter(char::is_ascii_digit).take(7).collect();
        self.max_size_mib = digits.clone();
        digits.parse::<u32>().ok().map(clamp_rolling_size_mib)
    }
}

/// Unified typed action emitted by [`build_archive_settings_card`] for both global
/// [`ArchiveSettings`] and per-plugin [`PluginArchiveOverride`] controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveSettingsAction {
    SetInheritGlobal(bool),
    SetRetentionPolicy(RetentionPolicy),
    StepMaxAgeDays(i32),
    InputMaxAgeDays(String),
    CommitMaxAgeDays,
    StepMaxSizeMib(i32),
    InputMaxSizeMib(String),
    CommitMaxSizeMib,
    ToggleFullMedia(bool),
    ResetDefaults,
}

/// Applies an [`ArchiveSettingsAction`] to global [`ArchiveSettings`] and its live numeric
/// [`ArchiveSettingsDrafts`]. Returns `true` if persisted settings changed and should be saved.
pub fn apply_global_archive_settings_action(
    settings: &mut ArchiveSettings,
    drafts: &mut ArchiveSettingsDrafts,
    action: ArchiveSettingsAction,
) -> bool {
    match action {
        ArchiveSettingsAction::SetInheritGlobal(_) => false,
        ArchiveSettingsAction::SetRetentionPolicy(policy) => {
            if settings.retention_policy == policy {
                return false;
            }
            settings.retention_policy = policy;
            true
        }
        ArchiveSettingsAction::StepMaxAgeDays(delta) => {
            let next = step_rolling_age_days(settings.rolling_max_age_days, delta);
            let changed = settings.rolling_max_age_days != next;
            settings.rolling_max_age_days = next;
            drafts.max_age_days = next.to_string();
            changed
        }
        ArchiveSettingsAction::InputMaxAgeDays(raw) => {
            if let Some(clamped) = drafts.update_age_draft(&raw) {
                let changed = settings.rolling_max_age_days != clamped;
                settings.rolling_max_age_days = clamped;
                return changed;
            }
            false
        }
        ArchiveSettingsAction::CommitMaxAgeDays => {
            if let Ok(parsed) = drafts.max_age_days.trim().parse::<u32>() {
                let clamped = clamp_rolling_age_days(parsed);
                let changed = settings.rolling_max_age_days != clamped;
                settings.rolling_max_age_days = clamped;
                drafts.max_age_days = clamped.to_string();
                changed
            } else {
                drafts.max_age_days = settings.rolling_max_age_days.to_string();
                false
            }
        }
        ArchiveSettingsAction::StepMaxSizeMib(delta) => {
            let next = step_rolling_size_mib(settings.rolling_max_size_mib, delta);
            let changed = settings.rolling_max_size_mib != next;
            settings.rolling_max_size_mib = next;
            drafts.max_size_mib = next.to_string();
            changed
        }
        ArchiveSettingsAction::InputMaxSizeMib(raw) => {
            if let Some(clamped) = drafts.update_size_draft(&raw) {
                let changed = settings.rolling_max_size_mib != clamped;
                settings.rolling_max_size_mib = clamped;
                return changed;
            }
            false
        }
        ArchiveSettingsAction::CommitMaxSizeMib => {
            if let Ok(parsed) = drafts.max_size_mib.trim().parse::<u32>() {
                let clamped = clamp_rolling_size_mib(parsed);
                let changed = settings.rolling_max_size_mib != clamped;
                settings.rolling_max_size_mib = clamped;
                drafts.max_size_mib = clamped.to_string();
                changed
            } else {
                drafts.max_size_mib = settings.rolling_max_size_mib.to_string();
                false
            }
        }
        ArchiveSettingsAction::ToggleFullMedia(enabled) => {
            if settings.archive_full_media_by_default == enabled {
                return false;
            }
            settings.archive_full_media_by_default = enabled;
            true
        }
        ArchiveSettingsAction::ResetDefaults => {
            let defaults = ArchiveSettings::default();
            let changed = *settings != defaults;
            *settings = defaults;
            drafts.sync_from(*settings);
            changed
        }
    }
}

/// Applies an [`ArchiveSettingsAction`] to a per-plugin [`PluginArchiveOverride`] and its live
/// numeric [`ArchiveSettingsDrafts`]. Returns `true` if persisted settings changed and should be
/// saved.
pub fn apply_plugin_archive_override_action(
    override_cfg: &mut PluginArchiveOverride,
    drafts: &mut ArchiveSettingsDrafts,
    global_settings: ArchiveSettings,
    action: ArchiveSettingsAction,
) -> bool {
    match action {
        ArchiveSettingsAction::SetInheritGlobal(inherit) => {
            let was_inherited = override_cfg.inherit_global;
            override_cfg.inherit_global = inherit;
            if was_inherited && !inherit {
                override_cfg.settings = global_settings;
            }
            drafts.sync_from(override_cfg.settings);
            was_inherited != inherit
        }
        ArchiveSettingsAction::ResetDefaults => {
            let defaults = PluginArchiveOverride::default();
            let changed = *override_cfg != defaults;
            *override_cfg = defaults;
            drafts.sync_from(override_cfg.settings);
            changed
        }
        other => {
            let was_inherited = override_cfg.inherit_global;
            let mut candidate_settings = if was_inherited {
                global_settings
            } else {
                override_cfg.settings
            };
            let is_input_or_commit = matches!(
                other,
                ArchiveSettingsAction::InputMaxAgeDays(_)
                    | ArchiveSettingsAction::CommitMaxAgeDays
                    | ArchiveSettingsAction::InputMaxSizeMib(_)
                    | ArchiveSettingsAction::CommitMaxSizeMib
            );
            let settings_changed =
                apply_global_archive_settings_action(&mut candidate_settings, drafts, other);
            if was_inherited && is_input_or_commit && !settings_changed {
                return false;
            }
            override_cfg.inherit_global = false;
            override_cfg.settings = candidate_settings;
            was_inherited || settings_changed
        }
    }
}

/// Configuration for [`build_archive_settings_card`].
pub struct ArchiveSettingsCardConfig<M> {
    pub card_id: String,
    pub id_prefix: String,
    pub title: String,
    pub subtitle: String,
    /// `Some((inherit_global, global_settings))` for plugins; `None` for Global Settings.
    pub inherit_toggle: Option<(bool, ArchiveSettings)>,
    /// Active settings shown in the controls (either `ShellSettings::archive` or plugin's custom override).
    pub active_settings: ArchiveSettings,
    pub max_age_draft: String,
    pub max_size_draft: String,
    pub on_action: Arc<dyn Fn(ArchiveSettingsAction) -> M + Send + Sync>,
    pub header_reset: Option<(String, M)>,
    /// Optional trailing controls appended to the card (e.g., Global Rolling Cache PathRow & Clear button,
    /// or plugin-specific storage stats callout).
    pub extra_controls: Vec<SettingsControlSpec<M>>,
    /// Optional global `rolling_cache_dir_override` path row placed before `extra_controls`.
    pub rolling_dir_path_row: Option<SettingsPathRowData<M>>,
}

/// Builds the canonical **Archiving & Rolling Cache** declarative [`SettingsCardSpec`].
pub fn build_archive_settings_card<M: Clone + 'static>(
    cfg: ArchiveSettingsCardConfig<M>,
) -> SettingsCardSpec<M> {
    let mut controls = Vec::new();
    let defaults = ArchiveSettings::default();
    let mut is_inherited = false;
    let on_action = cfg.on_action;

    if let Some((inherit_global, global_settings)) = cfg.inherit_toggle {
        is_inherited = inherit_global;
        let emit_inherit = Arc::clone(&on_action);
        controls.push(SettingsControlSpec::Toggle {
            id: Some(format!("{}_inherit_global_archive", cfg.id_prefix)),
            label: "Inherit Global Archiving & Rolling Cache".to_string(),
            description: Some(
                "Use the global default RetentionPolicy, RollingCache budget, and FullMediaArchive preference from Session & Privacy."
                    .to_string(),
            ),
            value: inherit_global,
            enabled: true,
            on_toggle: Arc::new(move |v| emit_inherit(ArchiveSettingsAction::SetInheritGlobal(v))),
        });
        if inherit_global {
            controls.push(SettingsControlSpec::InfoCallout {
                id: Some(format!("{}_inherited_archive_summary", cfg.id_prefix)),
                text: format_archive_settings_summary(global_settings),
                tone: SettingsTone::Muted,
                trailing_button: None,
            });
        }
    }

    if !is_inherited {
        controls.push(SettingsControlSpec::SegmentedChoices {
            label: Some("Retention Policy".to_string()),
            description: Some(
                "Rolling Cache + Archived keeps browsed threads in RollingCache and makes archiving manual; Archive Everything archives every visited thread; Archived Only keeps unarchived browsing in RAM."
                    .to_string(),
            ),
            options: RetentionPolicy::ALL
                .into_iter()
                .map(|p| {
                    SettingsChoiceOption::new(
                        format!("{}_retention_{p:?}", cfg.id_prefix),
                        p.label(),
                        cfg.active_settings.retention_policy == p,
                        on_action(ArchiveSettingsAction::SetRetentionPolicy(p)),
                    )
                })
                .collect(),
            trailing_badges: Vec::new(),
            reset: (cfg.active_settings.retention_policy != defaults.retention_policy).then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    on_action(ArchiveSettingsAction::SetRetentionPolicy(
                        defaults.retention_policy,
                    )),
                )
            }),
        });

        let age_val = cfg.active_settings.rolling_max_age_days;
        let age_display = if age_val == 0 {
            "Unlimited".to_string()
        } else {
            format!("{age_val} d")
        };
        let emit_age_input = Arc::clone(&on_action);
        controls.push(SettingsControlSpec::Stepper {
            label: "Rolling Cache Max Age (days)".to_string(),
            description: Some(
                "Evict unarchived rolling-cache entries older than this many days (0 = unlimited)."
                    .to_string(),
            ),
            value_display: age_display,
            inline_input: Some(SettingsInlineInput {
                value: cfg.max_age_draft,
                placeholder: DEFAULT_ROLLING_MAX_AGE_DAYS.to_string(),
                width_px: 72.0,
                on_input: Arc::new(move |raw| {
                    emit_age_input(ArchiveSettingsAction::InputMaxAgeDays(raw))
                }),
                on_submit: Some(on_action(ArchiveSettingsAction::CommitMaxAgeDays)),
            }),
            decrement_label: "-7d".to_string(),
            on_decrement: (age_val > 0)
                .then(|| on_action(ArchiveSettingsAction::StepMaxAgeDays(-7))),
            increment_label: "+7d".to_string(),
            on_increment: (age_val < MAX_ROLLING_AGE_DAYS)
                .then(|| on_action(ArchiveSettingsAction::StepMaxAgeDays(7))),
            extra_chips: vec![SettingsButtonSpec::chip(
                "Unlimited",
                on_action(ArchiveSettingsAction::StepMaxAgeDays(-(age_val as i32))),
            )],
            reset: (age_val != DEFAULT_ROLLING_MAX_AGE_DAYS).then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    on_action(ArchiveSettingsAction::StepMaxAgeDays(
                        DEFAULT_ROLLING_MAX_AGE_DAYS as i32 - age_val as i32,
                    )),
                )
            }),
        });

        let size_val = cfg.active_settings.rolling_max_size_mib;
        let size_display = if size_val == 0 {
            "Unlimited".to_string()
        } else {
            format!("{size_val} MiB")
        };
        let emit_size_input = Arc::clone(&on_action);
        controls.push(SettingsControlSpec::Stepper {
            label: "Rolling Cache Max Size (MiB)".to_string(),
            description: Some(
                "Evict oldest unarchived rolling-cache entries once disk usage exceeds this budget (0 = unlimited)."
                    .to_string(),
            ),
            value_display: size_display,
            inline_input: Some(SettingsInlineInput {
                value: cfg.max_size_draft,
                placeholder: DEFAULT_ROLLING_MAX_SIZE_MIB.to_string(),
                width_px: 82.0,
                on_input: Arc::new(move |raw| {
                    emit_size_input(ArchiveSettingsAction::InputMaxSizeMib(raw))
                }),
                on_submit: Some(on_action(ArchiveSettingsAction::CommitMaxSizeMib)),
            }),
            decrement_label: "-256".to_string(),
            on_decrement: (size_val > 0)
                .then(|| on_action(ArchiveSettingsAction::StepMaxSizeMib(-256))),
            increment_label: "+256".to_string(),
            on_increment: (size_val < MAX_ROLLING_SIZE_MIB)
                .then(|| on_action(ArchiveSettingsAction::StepMaxSizeMib(256))),
            extra_chips: vec![SettingsButtonSpec::chip(
                "Unlimited",
                on_action(ArchiveSettingsAction::StepMaxSizeMib(-(size_val as i32))),
            )],
            reset: (size_val != DEFAULT_ROLLING_MAX_SIZE_MIB).then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    on_action(ArchiveSettingsAction::StepMaxSizeMib(
                        DEFAULT_ROLLING_MAX_SIZE_MIB as i32 - size_val as i32,
                    )),
                )
            }),
        });

        let emit_full_media = Arc::clone(&on_action);
        controls.push(SettingsControlSpec::Toggle {
            id: Some(format!("{}_archive_full_media", cfg.id_prefix)),
            label: "Download Full Media on Archive".to_string(),
            description: Some(
                "When enabled, 1-click Archive also downloads all original full-resolution media into a FullMediaArchive. You can always trigger full media on demand from the thread toolbar or keybinding."
                    .to_string(),
            ),
            value: cfg.active_settings.archive_full_media_by_default,
            enabled: true,
            on_toggle: Arc::new(move |v| emit_full_media(ArchiveSettingsAction::ToggleFullMedia(v))),
        });
    }

    if let Some(path_row) = cfg.rolling_dir_path_row {
        controls.push(SettingsControlSpec::PathRow(path_row));
    }
    controls.extend(cfg.extra_controls);

    let mut card = SettingsCardSpec::new(cfg.title, controls)
        .with_id(cfg.card_id)
        .with_subtitle(cfg.subtitle);
    if let Some((label, msg)) = cfg.header_reset {
        card = card.with_reset(label, msg);
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_and_steppers_clamp_and_format_consistently() {
        assert_eq!(step_rolling_age_days(3, -7), 0);
        assert_eq!(step_rolling_age_days(MAX_ROLLING_AGE_DAYS, 7), MAX_ROLLING_AGE_DAYS);
        assert_eq!(step_rolling_size_mib(100, -256), 0);

        let mut d = ArchiveSettingsDrafts::from_settings(ArchiveSettings::default());
        assert_eq!(d.max_age_days, "30");
        assert_eq!(d.max_size_mib, "2048");
        assert_eq!(d.update_age_draft("999999"), Some(MAX_ROLLING_AGE_DAYS));
        assert_eq!(d.update_size_draft("abc512xyz"), Some(512));

        let summary = format_archive_settings_summary(ArchiveSettings::default());
        assert!(summary.contains("Rolling Cache + Archived"));
        assert!(summary.contains("30 days"));
        assert!(summary.contains("2048 MiB"));
    }

    #[test]
    fn global_archive_settings_reducer_clamps_commits_and_reverts_invalid_drafts() {
        let mut settings = ArchiveSettings::default();
        let mut drafts = ArchiveSettingsDrafts::from_settings(settings);

        assert!(!apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::SetInheritGlobal(false),
        ));
        assert!(apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::SetRetentionPolicy(RetentionPolicy::ArchiveEverything),
        ));
        assert_eq!(settings.retention_policy, RetentionPolicy::ArchiveEverything);

        assert!(apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::InputMaxAgeDays("99999".to_string()),
        ));
        assert_eq!(settings.rolling_max_age_days, MAX_ROLLING_AGE_DAYS);
        assert_eq!(drafts.max_age_days, "99999");

        // Commit normalizes clamped draft text.
        assert!(!apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::CommitMaxAgeDays,
        ));
        assert_eq!(drafts.max_age_days, MAX_ROLLING_AGE_DAYS.to_string());

        // Empty input leaves setting intact, and commit reverts draft text.
        assert!(!apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::InputMaxAgeDays(String::new()),
        ));
        assert_eq!(drafts.max_age_days, "");
        assert!(!apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::CommitMaxAgeDays,
        ));
        assert_eq!(drafts.max_age_days, MAX_ROLLING_AGE_DAYS.to_string());

        assert!(apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::StepMaxSizeMib(-256),
        ));
        assert_eq!(settings.rolling_max_size_mib, 2048 - 256);
        assert_eq!(drafts.max_size_mib, "1792");

        assert!(apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::ToggleFullMedia(true),
        ));
        assert!(settings.archive_full_media_by_default);

        assert!(apply_global_archive_settings_action(
            &mut settings,
            &mut drafts,
            ArchiveSettingsAction::ResetDefaults,
        ));
        assert_eq!(settings, ArchiveSettings::default());
        assert_eq!(drafts.max_age_days, DEFAULT_ROLLING_MAX_AGE_DAYS.to_string());
        assert_eq!(drafts.max_size_mib, DEFAULT_ROLLING_MAX_SIZE_MIB.to_string());
    }

    #[test]
    fn plugin_archive_override_reducer_seeds_from_global_and_resets() {
        let global = ArchiveSettings {
            retention_policy: RetentionPolicy::ArchivedOnly,
            rolling_max_age_days: 14,
            rolling_max_size_mib: 512,
            archive_full_media_by_default: true,
        };
        let mut override_cfg = PluginArchiveOverride::default();
        let mut drafts = ArchiveSettingsDrafts::from_settings(override_cfg.settings);

        assert!(apply_plugin_archive_override_action(
            &mut override_cfg,
            &mut drafts,
            global,
            ArchiveSettingsAction::SetInheritGlobal(false),
        ));
        assert!(!override_cfg.inherit_global);
        assert_eq!(override_cfg.settings, global);
        assert_eq!(drafts.max_age_days, "14");
        assert_eq!(drafts.max_size_mib, "512");

        assert!(apply_plugin_archive_override_action(
            &mut override_cfg,
            &mut drafts,
            global,
            ArchiveSettingsAction::StepMaxAgeDays(7),
        ));
        assert_eq!(override_cfg.settings.rolling_max_age_days, 21);

        assert!(apply_plugin_archive_override_action(
            &mut override_cfg,
            &mut drafts,
            global,
            ArchiveSettingsAction::ResetDefaults,
        ));
        assert_eq!(override_cfg, PluginArchiveOverride::default());
        assert!(override_cfg.inherit_global);

        // Invalid/empty draft input while inherited must not clear inherit_global.
        assert!(!apply_plugin_archive_override_action(
            &mut override_cfg,
            &mut drafts,
            global,
            ArchiveSettingsAction::InputMaxAgeDays(String::new()),
        ));
        assert!(override_cfg.inherit_global);
        assert!(!apply_plugin_archive_override_action(
            &mut override_cfg,
            &mut drafts,
            global,
            ArchiveSettingsAction::CommitMaxAgeDays,
        ));
        assert!(override_cfg.inherit_global);

        // Direct mutation while inherited seeds untouched fields from global_settings.
        assert!(apply_plugin_archive_override_action(
            &mut override_cfg,
            &mut drafts,
            global,
            ArchiveSettingsAction::ToggleFullMedia(false),
        ));
        assert!(!override_cfg.inherit_global);
        assert_eq!(
            override_cfg.settings.retention_policy,
            RetentionPolicy::ArchivedOnly
        );
        assert_eq!(override_cfg.settings.rolling_max_age_days, 14);
        assert_eq!(override_cfg.settings.rolling_max_size_mib, 512);
        assert!(!override_cfg.settings.archive_full_media_by_default);
    }
}
