//! Declarative 2-section settings schema for `RssPlugin`:
//! 1. `"general"` — General (storage directory, unread-only default, card width mode, OPML import/export)
//! 2. `"archiving"` — Archiving & Rolling Cache (shared `build_archive_settings_card`)

use std::sync::Arc;

use scry_core::CardWidthMode;
use scry_runtime::{
    ArchiveSettingsCardConfig, FileDialogRequest, PluginSettingsSection, SettingsBadgeSpec,
    SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec,
    SettingsInlineInput, SettingsPathRowData, SettingsSectionSpec, SettingsTone,
    build_archive_settings_card,
};

use crate::model::{DEFAULT_RSS_AUTO_REFRESH_MINUTES, DEFAULT_RSS_MAX_CARD_WIDTH_PX};

use super::{RssCore, RssMessage};

pub fn rss_settings_sections() -> Vec<PluginSettingsSection> {
    vec![
        PluginSettingsSection {
            id: "general".to_string(),
            label: "General".to_string(),
        },
        PluginSettingsSection {
            id: "archiving".to_string(),
            label: "Archiving".to_string(),
        },
    ]
}

impl RssCore {
    pub fn build_settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<RssMessage> {
        match section_id {
            "archiving" => self.build_archiving_settings_spec(),
            _ => self.build_general_settings_spec(),
        }
    }

    fn build_general_settings_spec(&self) -> SettingsSectionSpec<RssMessage> {
        let s = &self.settings;

        let width_opts: Vec<SettingsChoiceOption<RssMessage>> = [
            (CardWidthMode::Tight, "Tight (Hug Content)"),
            (CardWidthMode::Fixed, "Fixed Width"),
            (CardWidthMode::Expand, "Expand (Full Width)"),
        ]
        .into_iter()
        .map(|(mode, label)| {
            SettingsChoiceOption::new(
                format!("rss_card_width_{label}"),
                label,
                s.card_width_mode == mode,
                RssMessage::SetCardWidthMode(mode),
            )
        })
        .collect();

        let refresh_label = if s.auto_refresh_minutes == 0 {
            "Off (Manual)".to_string()
        } else {
            format!("{} min", s.auto_refresh_minutes)
        };

        let reading_card = SettingsCardSpec::new(
            "Reading & Subscriptions",
            vec![
                SettingsControlSpec::Toggle {
                    id: Some("rss_show_unread_only_default".to_string()),
                    label: "Show Unread Only by Default".to_string(),
                    description: Some(
                        "Hide already-read articles when opening a feed or subscriptions tab."
                            .to_string(),
                    ),
                    value: s.show_unread_only_default,
                    enabled: true,
                    on_toggle: Arc::new(RssMessage::ToggleShowUnreadOnlyDefault),
                },
                SettingsControlSpec::Stepper {
                    label: "Auto-Refresh Interval".to_string(),
                    description: Some(
                        "Automatically refresh stale feeds older than this many minutes (0 = manual only)."
                            .to_string(),
                    ),
                    value_display: refresh_label,
                    inline_input: None,
                    decrement_label: "−5m".to_string(),
                    on_decrement: (s.auto_refresh_minutes > 0)
                        .then_some(RssMessage::StepAutoRefreshMinutes(-5)),
                    increment_label: "+5m".to_string(),
                    on_increment: Some(RssMessage::StepAutoRefreshMinutes(5)),
                    extra_chips: Vec::new(),
                    reset: (s.auto_refresh_minutes != DEFAULT_RSS_AUTO_REFRESH_MINUTES).then(
                        || {
                            SettingsButtonSpec::chip(
                                "Reset",
                                RssMessage::SetAutoRefreshMinutes(DEFAULT_RSS_AUTO_REFRESH_MINUTES),
                            )
                        },
                    ),
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Card Width Mode".to_string()),
                    description: Some(
                        "Tight shrinks cards horizontally up to max width; Fixed forces exact width; Expand stretches full width."
                            .to_string(),
                    ),
                    options: width_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::Stepper {
                    label: "Card Max / Fixed Width".to_string(),
                    description: Some(
                        "Width in px for Tight max width or Fixed width (0 = unlimited, or >= 240px)."
                            .to_string(),
                    ),
                    value_display: if s.max_card_width == 0 {
                        "Unlimited".to_string()
                    } else {
                        format!("{} px", s.max_card_width)
                    },
                    inline_input: Some(
                        SettingsInlineInput::new(
                            self.max_card_width_draft.clone(),
                            DEFAULT_RSS_MAX_CARD_WIDTH_PX.to_string(),
                            68.0,
                            RssMessage::SetMaxCardWidthInput,
                        )
                        .with_submit(RssMessage::CommitMaxCardWidthInput),
                    ),
                    decrement_label: "−40px".to_string(),
                    on_decrement: Some(RssMessage::StepMaxCardWidth(-40)),
                    increment_label: "+40px".to_string(),
                    on_increment: Some(RssMessage::StepMaxCardWidth(40)),
                    extra_chips: vec![SettingsButtonSpec::chip(
                        "0 (No Cap)",
                        RssMessage::SetMaxCardWidth(0),
                    )],
                    reset: (s.max_card_width != DEFAULT_RSS_MAX_CARD_WIDTH_PX).then(|| {
                        SettingsButtonSpec::chip(
                            "Reset",
                            RssMessage::SetMaxCardWidth(DEFAULT_RSS_MAX_CARD_WIDTH_PX),
                        )
                    }),
                },
            ],
        );

        let storage_and_opml_card = SettingsCardSpec::new(
            "Storage & OPML",
            vec![
                SettingsControlSpec::PathRow(SettingsPathRowData {
                    label: "RSS Storage Directory".to_string(),
                    description: Some(
                        "Location of rss_store.sqlite and archived feed media.".to_string(),
                    ),
                    draft_value: self.store.root_dir().to_string_lossy().into_owned(),
                    active_value: self.store.root_dir().to_string_lossy().into_owned(),
                    show_active_caption: false,
                    always_enable_save: false,
                    placeholder: "Default plugin data directory".to_string(),
                    on_input: Arc::new(RssMessage::SetStorageDirText),
                    on_save: None,
                    on_browse: None,
                    browse_dialog: (!self.is_sandboxed).then(|| {
                        FileDialogRequest::pick_directory(
                            "Select RSS Storage Directory",
                            Some(self.store.root_dir().to_path_buf()),
                            |picked| {
                                RssMessage::SetStorageDirText(
                                    picked
                                        .map(|p| p.to_string_lossy().into_owned())
                                        .unwrap_or_default(),
                                )
                            },
                        )
                    }),
                    on_open_folder: None,
                    on_reset: s
                        .storage_directory
                        .as_ref()
                        .map(|_| RssMessage::ResetStorageDir),
                }),
                SettingsControlSpec::ButtonRow {
                    label: Some("OPML Import / Export".to_string()),
                    description: Some(
                        "Import subscriptions from an OPML 1.0/2.0 file or export your current subscriptions."
                            .to_string(),
                    ),
                    buttons: vec![
                        SettingsButtonSpec::primary(
                            "Import OPML…",
                            RssMessage::RequestImportOpmlDialog,
                        ),
                        SettingsButtonSpec::secondary(
                            "Export OPML…",
                            RssMessage::RequestExportOpmlDialog,
                        ),
                    ],
                },
            ],
        );

        SettingsSectionSpec::new(vec![reading_card, storage_and_opml_card])
    }

    fn build_archiving_settings_spec(&self) -> SettingsSectionSpec<RssMessage> {
        let s = &self.settings;
        let stats = self.cached_store_stats;
        let inherit = s.archive_override.inherit_global;

        let extra_controls = vec![
            SettingsControlSpec::StatusBadges {
                badges: vec![
                    SettingsBadgeSpec::muted(format!("Subscriptions: {}", stats.subscriptions)),
                    SettingsBadgeSpec::muted(format!("Rolling feeds: {}", stats.rolling_feeds)),
                    SettingsBadgeSpec::new(
                        format!("Archived feeds: {}", stats.archived_feeds),
                        SettingsTone::Success,
                    ),
                    SettingsBadgeSpec::muted(format!(
                        "Entries: {} ({} unread)",
                        stats.total_entries, stats.unread_entries
                    )),
                ],
            },
            SettingsControlSpec::InfoCallout {
                id: Some("rss_rolling_prune_callout".to_string()),
                text: format!("RSS database: {}", self.store.db_path().display()),
                tone: SettingsTone::Muted,
                trailing_button: Some(SettingsButtonSpec::chip(
                    "Prune Rolling Cache",
                    RssMessage::PruneRollingCache,
                )),
            },
        ];

        let archive_card = build_archive_settings_card(ArchiveSettingsCardConfig {
            card_id: "rss_archive_settings".to_string(),
            id_prefix: "rss".to_string(),
            title: "Archiving & Rolling Cache".to_string(),
            subtitle: "Configure how browsed RSS feeds are retained locally and whether lead media is persisted on archive.".to_string(),
            inherit_toggle: Some((
                inherit,
                self.global_archive,
                Arc::new(RssMessage::ToggleInheritGlobalArchive),
            )),
            active_settings: s.archive_override.settings,
            max_age_draft: self.archive_drafts.max_age_days.clone(),
            max_size_draft: self.archive_drafts.max_size_mib.clone(),
            on_set_policy: Arc::new(RssMessage::SetRetentionPolicy),
            on_step_age: Arc::new(RssMessage::StepRollingMaxAgeDays),
            on_input_age: Arc::new(RssMessage::SetRollingMaxAgeDaysInput),
            on_commit_age: Some(RssMessage::CommitRollingMaxAgeDaysInput),
            on_step_size: Arc::new(RssMessage::StepRollingMaxSizeMib),
            on_input_size: Arc::new(RssMessage::SetRollingMaxSizeMibInput),
            on_commit_size: Some(RssMessage::CommitRollingMaxSizeMibInput),
            on_toggle_full_media: Arc::new(RssMessage::ToggleArchiveDownloadMedia),
            header_reset: None,
            extra_controls,
            rolling_dir_path_row: None,
        });

        SettingsSectionSpec::new(vec![archive_card])
    }
}
