//! Deep shared declarative **Archiving & Rolling Cache** settings card and draft/stepper helpers
//! reused across Global Settings (`SettingsController`), `ChanPlugin`, `XPlugin`, and `RedditPlugin`.

use std::sync::Arc;

use scry_core::{
    ArchiveSettings, DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB, RetentionPolicy,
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

pub type InheritToggleSpec<M> = (
    bool,
    ArchiveSettings,
    Arc<dyn Fn(bool) -> M + Send + Sync>,
);

/// Configuration for [`build_archive_settings_card`].
pub struct ArchiveSettingsCardConfig<M> {
    pub card_id: String,
    pub id_prefix: String,
    pub title: String,
    pub subtitle: String,
    /// `Some((inherit_global, global_settings, on_toggle_inherit))` for plugins; `None` for Global Settings.
    pub inherit_toggle: Option<InheritToggleSpec<M>>,
    /// Active settings shown in the controls (either `ShellSettings::archive` or plugin's custom override).
    pub active_settings: ArchiveSettings,
    pub max_age_draft: String,
    pub max_size_draft: String,
    pub on_set_policy: Arc<dyn Fn(RetentionPolicy) -> M + Send + Sync>,
    pub on_step_age: Arc<dyn Fn(i32) -> M + Send + Sync>,
    pub on_input_age: Arc<dyn Fn(String) -> M + Send + Sync>,
    pub on_commit_age: Option<M>,
    pub on_step_size: Arc<dyn Fn(i32) -> M + Send + Sync>,
    pub on_input_size: Arc<dyn Fn(String) -> M + Send + Sync>,
    pub on_commit_size: Option<M>,
    pub on_toggle_full_media: Arc<dyn Fn(bool) -> M + Send + Sync>,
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

    if let Some((inherit_global, global_settings, on_toggle_inherit)) = cfg.inherit_toggle {
        is_inherited = inherit_global;
        controls.push(SettingsControlSpec::Toggle {
            id: Some(format!("{}_inherit_global_archive", cfg.id_prefix)),
            label: "Inherit Global Archiving & Rolling Cache".to_string(),
            description: Some(
                "Use the global default RetentionPolicy, RollingCache budget, and FullMediaArchive preference from Session & Privacy."
                    .to_string(),
            ),
            value: inherit_global,
            enabled: true,
            on_toggle: on_toggle_inherit,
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
                        (cfg.on_set_policy)(p),
                    )
                })
                .collect(),
            trailing_badges: Vec::new(),
            reset: (cfg.active_settings.retention_policy != defaults.retention_policy).then(|| {
                SettingsButtonSpec::chip("Reset", (cfg.on_set_policy)(defaults.retention_policy))
            }),
        });

        let age_val = cfg.active_settings.rolling_max_age_days;
        let age_display = if age_val == 0 {
            "Unlimited".to_string()
        } else {
            format!("{age_val} d")
        };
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
                on_input: cfg.on_input_age,
                on_submit: cfg.on_commit_age,
            }),
            decrement_label: "-7d".to_string(),
            on_decrement: (age_val > 0).then(|| (cfg.on_step_age)(-7)),
            increment_label: "+7d".to_string(),
            on_increment: (age_val < MAX_ROLLING_AGE_DAYS).then(|| (cfg.on_step_age)(7)),
            extra_chips: vec![SettingsButtonSpec::chip(
                "Unlimited",
                (cfg.on_step_age)(-(age_val as i32)),
            )],
            reset: (age_val != DEFAULT_ROLLING_MAX_AGE_DAYS).then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    (cfg.on_step_age)(DEFAULT_ROLLING_MAX_AGE_DAYS as i32 - age_val as i32),
                )
            }),
        });

        let size_val = cfg.active_settings.rolling_max_size_mib;
        let size_display = if size_val == 0 {
            "Unlimited".to_string()
        } else {
            format!("{size_val} MiB")
        };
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
                on_input: cfg.on_input_size,
                on_submit: cfg.on_commit_size,
            }),
            decrement_label: "-256".to_string(),
            on_decrement: (size_val > 0).then(|| (cfg.on_step_size)(-256)),
            increment_label: "+256".to_string(),
            on_increment: (size_val < MAX_ROLLING_SIZE_MIB).then(|| (cfg.on_step_size)(256)),
            extra_chips: vec![SettingsButtonSpec::chip(
                "Unlimited",
                (cfg.on_step_size)(-(size_val as i32)),
            )],
            reset: (size_val != DEFAULT_ROLLING_MAX_SIZE_MIB).then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    (cfg.on_step_size)(DEFAULT_ROLLING_MAX_SIZE_MIB as i32 - size_val as i32),
                )
            }),
        });

        controls.push(SettingsControlSpec::Toggle {
            id: Some(format!("{}_archive_full_media", cfg.id_prefix)),
            label: "Download Full Media on Archive".to_string(),
            description: Some(
                "When enabled, 1-click Archive also downloads all original full-resolution media into a FullMediaArchive. You can always trigger full media on demand from the thread toolbar or keybinding."
                    .to_string(),
            ),
            value: cfg.active_settings.archive_full_media_by_default,
            enabled: true,
            on_toggle: cfg.on_toggle_full_media,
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
}
