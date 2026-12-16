//! Declarative 4-section settings schema for `HnPlugin`:
//! 1. `"reading"` — Reading
//! 2. `"filters"` — Filters
//! 3. `"storage"` — Archiving & Retention
//! 4. `"appearance"` — Appearance (note: Shell injects `PluginThemeOverride` automatically; we also provide a dedicated section for clarity)

use std::sync::Arc;

use scry_core::ListingViewMode;
use scry_plugin_sdk::{
    ArchiveSettingsCardConfig, PluginSettingsSection, SettingsBadgeSpec, SettingsButtonSpec,
    SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec, SettingsPathRowData,
    SettingsSectionSpec, SettingsTone, build_archive_settings_card, format_bytes_human,
};

use crate::model::route::HnThreadSort;
use crate::model::settings::{
    DEFAULT_MAX_COMMENT_INDENT_DEPTH, HnThreadViewMode, format_hn_filter_rules_text,
};

use super::{HnCore, HnMessage};

pub fn hn_settings_sections() -> Vec<PluginSettingsSection> {
    vec![
        PluginSettingsSection {
            id: "reading".to_string(),
            label: "Reading".to_string(),
        },
        PluginSettingsSection {
            id: "filters".to_string(),
            label: "Filters".to_string(),
        },
        PluginSettingsSection {
            id: "storage".to_string(),
            label: "Archiving & Retention".to_string(),
        },
        PluginSettingsSection {
            id: "appearance".to_string(),
            label: "Appearance".to_string(),
        },
    ]
}

impl HnCore {
    pub fn build_settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<HnMessage> {
        match section_id {
            "filters" => self.build_filters_settings_spec(),
            "storage" => self.build_storage_settings_spec(),
            "appearance" => self.build_appearance_settings_spec(),
            _ => self.build_reading_settings_spec(),
        }
    }

    fn build_reading_settings_spec(&self) -> SettingsSectionSpec<HnMessage> {
        let s = &self.settings;

        let listing_mode_opts = vec![
            SettingsChoiceOption::new(
                "hn_listing_mode_stream",
                "Stream",
                s.default_listing_view_mode == ListingViewMode::Stream,
                HnMessage::SetDefaultListingViewMode(ListingViewMode::Stream),
            ),
            SettingsChoiceOption::new(
                "hn_listing_mode_catalog",
                "Catalog Grid",
                s.default_listing_view_mode == ListingViewMode::Catalog,
                HnMessage::SetDefaultListingViewMode(ListingViewMode::Catalog),
            ),
        ];

        let thread_mode_opts: Vec<SettingsChoiceOption<HnMessage>> = HnThreadViewMode::ALL
            .into_iter()
            .map(|mode| {
                SettingsChoiceOption::new(
                    format!("hn_thread_mode_{}", mode.short_label()),
                    mode.label(),
                    s.thread_view_mode == mode,
                    HnMessage::SetDefaultThreadViewMode(mode),
                )
            })
            .collect();

        let thread_sort_opts: Vec<SettingsChoiceOption<HnMessage>> = HnThreadSort::ALL
            .into_iter()
            .map(|sort| {
                SettingsChoiceOption::new(
                    format!("hn_thread_sort_{}", sort.slug()),
                    sort.label(),
                    s.default_thread_sort == sort,
                    HnMessage::SetDefaultThreadSort(sort),
                )
            })
            .collect();

        let refresh_label = if s.auto_refresh_interval_mins == 0 {
            "Off (Manual)".to_string()
        } else {
            format!("{} min", s.auto_refresh_interval_mins)
        };

        let reading_card = SettingsCardSpec::new(
            "Reading & Comment Trees",
            vec![
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Listing Layout".to_string()),
                    description: Some(
                        "Display Hacker News feeds, user profiles, and search results as a vertical Stream or multi-column Catalog Grid."
                            .to_string(),
                    ),
                    options: listing_mode_opts,
                    trailing_badges: Vec::new(),
                    reset: (s.default_listing_view_mode != ListingViewMode::Stream).then(|| {
                        SettingsButtonSpec::chip(
                            "Reset",
                            HnMessage::SetDefaultListingViewMode(ListingViewMode::Stream),
                        )
                    }),
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Thread View Mode".to_string()),
                    description: Some(
                        "Display Hacker News discussions as a chronological Flat stream or indented Threaded reply tree."
                            .to_string(),
                    ),
                    options: thread_mode_opts,
                    trailing_badges: Vec::new(),
                    reset: (s.thread_view_mode != HnThreadViewMode::Flat).then(|| {
                        SettingsButtonSpec::chip(
                            "Reset",
                            HnMessage::SetDefaultThreadViewMode(HnThreadViewMode::Flat),
                        )
                    }),
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Thread Sort".to_string()),
                    description: Some(
                        "Initial sort order for comments when opening a discussion thread."
                            .to_string(),
                    ),
                    options: thread_sort_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::Toggle {
                    id: Some("hn_hide_dead_comments".to_string()),
                    label: "Hide [dead] & [flagged] Comments".to_string(),
                    description: Some(
                        "Omit dead, flagged, and deleted comments from thread views by default."
                            .to_string(),
                    ),
                    value: s.hide_dead_comments,
                    enabled: true,
                    on_toggle: Arc::new(HnMessage::ToggleHideDeadComments),
                },
                SettingsControlSpec::Stepper {
                    label: "Max Comment Indent Depth".to_string(),
                    description: Some(
                        "Caps visual nesting indentation in Threaded mode so deep chains stay readable."
                            .to_string(),
                    ),
                    value_display: format!("{} levels", s.max_comment_indent_depth),
                    inline_input: None,
                    decrement_label: "−".to_string(),
                    on_decrement: (s.max_comment_indent_depth > 1)
                        .then_some(HnMessage::StepMaxCommentIndentDepth(-1)),
                    increment_label: "+".to_string(),
                    on_increment: (s.max_comment_indent_depth < 16)
                        .then_some(HnMessage::StepMaxCommentIndentDepth(1)),
                    extra_chips: Vec::new(),
                    reset: (s.max_comment_indent_depth != DEFAULT_MAX_COMMENT_INDENT_DEPTH).then(
                        || {
                            SettingsButtonSpec::chip(
                                "Reset",
                                HnMessage::SetMaxCommentIndentDepth(
                                    DEFAULT_MAX_COMMENT_INDENT_DEPTH,
                                ),
                            )
                        },
                    ),
                },
                SettingsControlSpec::Stepper {
                    label: "Auto-Refresh Interval".to_string(),
                    description: Some(
                        "Automatically refresh cached Hacker News pages older than this many minutes (0 = manual only)."
                            .to_string(),
                    ),
                    value_display: refresh_label,
                    inline_input: None,
                    decrement_label: "−5m".to_string(),
                    on_decrement: (s.auto_refresh_interval_mins > 0)
                        .then_some(HnMessage::StepAutoRefreshMins(-5)),
                    increment_label: "+5m".to_string(),
                    on_increment: Some(HnMessage::StepAutoRefreshMins(5)),
                    extra_chips: Vec::new(),
                    reset: (s.auto_refresh_interval_mins != 0)
                        .then(|| SettingsButtonSpec::chip("Reset", HnMessage::SetAutoRefreshMins(0))),
                },
            ],
        );

        let layout_controls = scry_plugin_sdk::build_card_layout_controls(
            &scry_plugin_sdk::CardLayoutSettingsCardConfig {
                id_prefix: "hn".to_string(),
                title: "Card & Catalog Layout".to_string(),
                subtitle: String::new(),
                inherit_toggle: Some((s.card_layout.inherit_global, self.global_card_layout)),
                active_settings: s.effective_card_layout(self.global_card_layout),
                max_width_draft: self.max_card_width_draft.clone(),
                show_gallery_layout: true,
                on_action: Arc::new(HnMessage::CardLayoutSettings),
            },
        );
        let layout_card = SettingsCardSpec::new("Card & Catalog Layout", layout_controls);

        SettingsSectionSpec::new(vec![reading_card, layout_card])
    }

    fn build_filters_settings_spec(&self) -> SettingsSectionSpec<HnMessage> {
        let draft = self
            .filter_rules_draft
            .clone()
            .unwrap_or_else(|| format_hn_filter_rules_text(&self.settings.filter_rules));

        let card = SettingsCardSpec::new(
            "Content Filters",
            vec![
                SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "One rule per line matching title, domain, author, or comment body. Prefix with `hide:` to hide completely (default collapses to a clickable stub). Supports `/regex/i` or case-insensitive substrings."
                        .to_string(),
                    tone: SettingsTone::Muted,
                    trailing_button: None,
                },
                SettingsControlSpec::TextArea {
                    id: "hn_filter_rules_editor".to_string(),
                    label: Some("Story & Comment Filter Rules".to_string()),
                    description: None,
                    summary_badge: Some(format!("{} rule(s)", self.settings.filter_rules.len())),
                    value: draft,
                    placeholder: "e.g.\nhide:crypto\n/show hn:.*ai/i".to_string(),
                    min_height: 140.0,
                    on_change: Arc::new(HnMessage::SetFilterRulesText),
                    header_reset: (!self.settings.filter_rules.is_empty()).then(|| {
                        SettingsButtonSpec::chip(
                            "Clear",
                            HnMessage::SetFilterRulesText(String::new()),
                        )
                    }),
                    footer_caption: None,
                },
            ],
        );

        SettingsSectionSpec::new(vec![card])
    }

    fn build_storage_settings_spec(&self) -> SettingsSectionSpec<HnMessage> {
        let s = &self.settings;
        let stats = self.cached_store_stats;
        let inherit = s.archive_override.inherit_global;

        let extra_controls = vec![
            SettingsControlSpec::StatusBadges {
                badges: vec![
                    SettingsBadgeSpec::muted(format!(
                        "Rolling feeds: {}",
                        stats.rolling_listings
                    )),
                    SettingsBadgeSpec::muted(format!(
                        "Rolling threads: {}",
                        stats.rolling_threads
                    )),
                    SettingsBadgeSpec::muted(format!(
                        "Rolling size: {}",
                        format_bytes_human(stats.rolling_bytes)
                    )),
                    SettingsBadgeSpec::new(
                        format!("Archived threads: {}", stats.archived_threads),
                        SettingsTone::Success,
                    ),
                ],
            },
            SettingsControlSpec::InfoCallout {
                id: Some("hn_clear_rolling_callout".to_string()),
                text: format!("SQLite database: {}", self.store.db_path().display()),
                tone: SettingsTone::Muted,
                trailing_button: Some(SettingsButtonSpec::chip(
                    "Clear Rolling Cache",
                    HnMessage::ClearRollingCache,
                )),
            },
            SettingsControlSpec::PathRow(SettingsPathRowData {
                label: "Hacker News Data Directory".to_string(),
                description: Some(
                    "Location of hn_store.sqlite and saved thread screenshots.".to_string(),
                ),
                draft_value: self.store.root_dir().to_string_lossy().into_owned(),
                active_value: self.store.root_dir().to_string_lossy().into_owned(),
                show_active_caption: false,
                always_enable_save: false,
                placeholder: "Default plugin data directory".to_string(),
                on_input: Arc::new(HnMessage::SetCustomDataDirText),
                on_save: None,
                on_browse: None,
                browse_dialog: (!self.is_sandboxed).then(|| {
                    scry_plugin_sdk::FileDialogRequest::pick_directory(
                        "Select Hacker News Data Directory",
                        Some(self.store.root_dir().to_path_buf()),
                        |picked| {
                            HnMessage::SetCustomDataDirText(
                                picked
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                            )
                        },
                    )
                }),
                on_open_folder: None,
                on_reset: s
                    .custom_data_dir
                    .as_ref()
                    .map(|_| HnMessage::ResetCustomDataDir),
            }),
        ];

        let active_arch = s.effective_archive_settings(self.global_archive_settings);
        let archive_card = build_archive_settings_card(ArchiveSettingsCardConfig {
            card_id: "hn_archive_settings".to_string(),
            id_prefix: "hn".to_string(),
            title: "Archiving & Retention".to_string(),
            subtitle:
                "Manage hn_store.sqlite rolling cache limits and eviction-exempt ThreadArchive retention."
                    .to_string(),
            inherit_toggle: Some((inherit, self.global_archive_settings)),
            active_settings: active_arch,
            max_age_draft: active_arch.rolling_max_age_days.to_string(),
            max_size_draft: active_arch.rolling_max_size_mib.to_string(),
            on_action: Arc::new(HnMessage::ArchiveSettings),
            header_reset: None,
            extra_controls,
            rolling_dir_path_row: None,
        });

        SettingsSectionSpec::new(vec![archive_card])
    }

    fn build_appearance_settings_spec(&self) -> SettingsSectionSpec<HnMessage> {
        let info_card = SettingsCardSpec::new(
            "Hacker News Appearance",
            vec![SettingsControlSpec::InfoCallout {
                id: Some("hn_appearance_note".to_string()),
                text: "Per-plugin theme and accent colors are managed in the shell Appearance panel; card width and Catalog Grid overrides live under Reading."
                    .to_string(),
                tone: SettingsTone::Muted,
                trailing_button: None,
            }],
        );
        SettingsSectionSpec::new(vec![info_card])
    }
}
