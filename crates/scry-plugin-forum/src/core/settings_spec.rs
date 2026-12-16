//! Declarative 5-section settings schema for `ForumPlugin`:
//! 1. `"sites"` — Sites (built-in presets + custom XenForo 2.x CRUD)
//! 2. `"reading"` — Reading & Card Layout
//! 3. `"filters"` — Filters
//! 4. `"storage"` — Archiving & Retention
//! 5. `"appearance"` — Appearance

use std::sync::Arc;

use scry_core::ListingViewMode;
use scry_plugin_sdk::{
    ArchiveSettingsCardConfig, CardLayoutSettingsCardConfig, PluginSettingsSection,
    SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
    SettingsControlSpec, SettingsPathRowData, SettingsSectionSpec, SettingsTone,
    build_archive_settings_card, build_card_layout_controls, format_bytes_human,
};

use crate::model::settings::format_forum_filter_rules_text;

use super::{ForumCore, ForumMessage};

pub fn forum_settings_sections() -> Vec<PluginSettingsSection> {
    vec![
        PluginSettingsSection {
            id: "sites".to_string(),
            label: "Sites".to_string(),
        },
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

impl ForumCore {
    pub fn build_settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<ForumMessage> {
        match section_id {
            "reading" => self.build_reading_settings_spec(),
            "filters" => self.build_filters_settings_spec(),
            "storage" => self.build_storage_settings_spec(),
            "appearance" => self.build_appearance_settings_spec(),
            _ => self.build_sites_settings_spec(),
        }
    }

    fn build_sites_settings_spec(&self) -> SettingsSectionSpec<ForumMessage> {
        let mut site_controls = Vec::new();
        for site in &self.settings.site_registry.sites {
            let sid = site.site_id.clone();
            let status_txt = format!(
                "{} ({}) — {} [{}]",
                site.name,
                site.engine.label(),
                site.base_url,
                if site.enabled { "Enabled" } else { "Disabled" }
            );
            site_controls.push(SettingsControlSpec::InfoCallout {
                id: Some(format!("forum_site_row_{}", site.site_id)),
                text: status_txt,
                tone: if site.enabled {
                    SettingsTone::Success
                } else {
                    SettingsTone::Muted
                },
                trailing_button: Some(SettingsButtonSpec::chip(
                    if site.enabled { "Disable" } else { "Enable" },
                    ForumMessage::ToggleSiteEnabled(sid.clone()),
                )),
            });
            if !site.is_builtin {
                site_controls.push(SettingsControlSpec::ButtonRow {
                    label: Some(format!("Custom Site: {}", site.name)),
                    description: Some("Delete this custom site from the registry.".to_string()),
                    buttons: vec![SettingsButtonSpec::chip(
                        "Remove",
                        ForumMessage::RemoveCustomSite(sid),
                    )],
                });
            }
        }

        let sites_card = SettingsCardSpec::new("Registered Forum Sites", site_controls);

        let add_card = SettingsCardSpec::new(
            "Add Custom XenForo 2.x Site",
            vec![
                SettingsControlSpec::TextInput {
                    label: "Site Name".to_string(),
                    description: Some("Display name shown in tab titles and settings.".to_string()),
                    value: self.new_site_name.clone(),
                    placeholder: "e.g. My Audio Forum".to_string(),
                    is_password: false,
                    input_width: Some(280.0),
                    on_input: Arc::new(ForumMessage::SetNewSiteName),
                    on_submit: None,
                    trailing_button: None,
                    reset: None,
                },
                SettingsControlSpec::TextInput {
                    label: "Base URL".to_string(),
                    description: Some(
                        "Canonical root URL (including subpath like /community if applicable)."
                            .to_string(),
                    ),
                    value: self.new_site_url.clone(),
                    placeholder: "https://example.com/community".to_string(),
                    is_password: false,
                    input_width: Some(340.0),
                    on_input: Arc::new(ForumMessage::SetNewSiteUrl),
                    on_submit: Some(ForumMessage::AddCustomSite),
                    trailing_button: Some(SettingsButtonSpec::chip(
                        "Add Forum Site",
                        ForumMessage::AddCustomSite,
                    )),
                    reset: None,
                },
                SettingsControlSpec::TextInput {
                    label: "Cookie Prefix".to_string(),
                    description: self.site_form_status.clone().or_else(|| {
                        Some("XenForo cookie prefix (defaults to xf_).".to_string())
                    }),
                    value: self.new_site_cookie_prefix.clone(),
                    placeholder: "xf_".to_string(),
                    is_password: false,
                    input_width: Some(140.0),
                    on_input: Arc::new(ForumMessage::SetNewSiteCookiePrefix),
                    on_submit: None,
                    trailing_button: None,
                    reset: None,
                },
            ],
        );

        SettingsSectionSpec::new(vec![sites_card, add_card])
    }

    fn build_reading_settings_spec(&self) -> SettingsSectionSpec<ForumMessage> {
        let s = &self.settings;

        let listing_opts = vec![
            SettingsChoiceOption::new(
                "forum_listing_stream",
                "Stream",
                s.default_listing_view_mode == ListingViewMode::Stream,
                ForumMessage::SetDefaultListingViewMode(ListingViewMode::Stream),
            ),
            SettingsChoiceOption::new(
                "forum_listing_catalog",
                "Catalog Grid",
                s.default_listing_view_mode == ListingViewMode::Catalog,
                ForumMessage::SetDefaultListingViewMode(ListingViewMode::Catalog),
            ),
        ];

        let reading_card = SettingsCardSpec::new(
            "Forum Reading",
            vec![
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Listing Layout".to_string()),
                    description: Some(
                        "Display Subforum and What's New listings as a vertical Stream or Catalog Grid."
                            .to_string(),
                    ),
                    options: listing_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::Stepper {
                    label: "Max Nested Reply Depth".to_string(),
                    description: Some(
                        "Maximum visual indentation levels for recursive quote-backlink replies."
                            .to_string(),
                    ),
                    value_display: format!("{} levels", s.max_nested_indent_depth),
                    inline_input: None,
                    decrement_label: "−".to_string(),
                    on_decrement: (s.max_nested_indent_depth > 1).then_some(
                        ForumMessage::SetMaxNestedIndentDepth(s.max_nested_indent_depth - 1),
                    ),
                    increment_label: "+".to_string(),
                    on_increment: (s.max_nested_indent_depth < 12).then_some(
                        ForumMessage::SetMaxNestedIndentDepth(s.max_nested_indent_depth + 1),
                    ),
                    extra_chips: Vec::new(),
                    reset: (s.max_nested_indent_depth != 6).then(|| {
                        SettingsButtonSpec::chip("Reset", ForumMessage::SetMaxNestedIndentDepth(6))
                    }),
                },
                SettingsControlSpec::Stepper {
                    label: "Archive All Pages Cap".to_string(),
                    description: Some(
                        "Maximum pages fetched sequentially when clicking Archive All Pages."
                            .to_string(),
                    ),
                    value_display: format!("{} pages", s.max_archive_all_pages),
                    inline_input: None,
                    decrement_label: "−5".to_string(),
                    on_decrement: (s.max_archive_all_pages > 5).then_some(
                        ForumMessage::SetMaxArchiveAllPages(
                            s.max_archive_all_pages.saturating_sub(5).max(5),
                        ),
                    ),
                    increment_label: "+5".to_string(),
                    on_increment: (s.max_archive_all_pages < 200).then_some(
                        ForumMessage::SetMaxArchiveAllPages((s.max_archive_all_pages + 5).min(200)),
                    ),
                    extra_chips: Vec::new(),
                    reset: (s.max_archive_all_pages != 50).then(|| {
                        SettingsButtonSpec::chip("Reset", ForumMessage::SetMaxArchiveAllPages(50))
                    }),
                },
                SettingsControlSpec::Stepper {
                    label: "Auto-Refresh Interval".to_string(),
                    description: Some(
                        "Periodic refresh interval for active forum tabs (0 = disabled)."
                            .to_string(),
                    ),
                    value_display: if s.auto_refresh_secs == 0 {
                        "Off".to_string()
                    } else {
                        format!("{}s", s.auto_refresh_secs)
                    },
                    inline_input: None,
                    decrement_label: "−30s".to_string(),
                    on_decrement: (s.auto_refresh_secs > 0).then_some(
                        ForumMessage::SetAutoRefreshSecs(s.auto_refresh_secs.saturating_sub(30)),
                    ),
                    increment_label: "+30s".to_string(),
                    on_increment: (s.auto_refresh_secs < 3600).then_some(
                        ForumMessage::SetAutoRefreshSecs(
                            s.auto_refresh_secs.saturating_add(30).min(3600),
                        ),
                    ),
                    extra_chips: Vec::new(),
                    reset: (s.auto_refresh_secs != 0).then(|| {
                        SettingsButtonSpec::chip("Off", ForumMessage::SetAutoRefreshSecs(0))
                    }),
                },
            ],
        );

        let effective_layout = s.effective_card_layout(self.global_card_layout);
        let layout_controls = build_card_layout_controls(&CardLayoutSettingsCardConfig {
            id_prefix: "forum".to_string(),
            title: "Card & Catalog Layout".to_string(),
            subtitle: String::new(),
            inherit_toggle: Some((s.card_layout_override.inherit_global, self.global_card_layout)),
            active_settings: effective_layout,
            max_width_draft: self.max_card_width_draft.clone(),
            show_gallery_layout: true,
            on_action: Arc::new(ForumMessage::CardLayoutAction),
        });
        let layout_card = SettingsCardSpec::new("Forum Card & Catalog Layout", layout_controls);

        SettingsSectionSpec::new(vec![reading_card, layout_card])
    }

    fn build_filters_settings_spec(&self) -> SettingsSectionSpec<ForumMessage> {
        let text = format_forum_filter_rules_text(&self.settings.filter_rules);
        let card = SettingsCardSpec::new(
            "Client-Side Forum Filters",
            vec![
                SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "One rule per line matching thread title, prefix, author, or post body. Prefix with `hide:` to hide completely (default collapses to a clickable stub). Supports `/regex/i` or case-insensitive substrings."
                        .to_string(),
                    tone: SettingsTone::Muted,
                    trailing_button: None,
                },
                SettingsControlSpec::TextArea {
                    id: "forum_filter_rules".to_string(),
                    label: Some("Filter Rules".to_string()),
                    description: None,
                    summary_badge: Some(format!("{} rule(s)", self.settings.filter_rules.len())),
                    value: text,
                    placeholder: "hide: /sponsored/i\noff-topic".to_string(),
                    min_height: 120.0,
                    on_change: Arc::new(ForumMessage::SetFilterRulesText),
                    header_reset: (!self.settings.filter_rules.is_empty()).then(|| {
                        SettingsButtonSpec::chip(
                            "Clear",
                            ForumMessage::SetFilterRulesText(String::new()),
                        )
                    }),
                    footer_caption: None,
                },
            ],
        );
        SettingsSectionSpec::new(vec![card])
    }

    fn build_storage_settings_spec(&self) -> SettingsSectionSpec<ForumMessage> {
        let stats = &self.cached_store_stats;
        let db_path = self.effective_data_dir().join("forum_store.sqlite");
        let active_arch = self.effective_archive_settings();
        let inherit = self.settings.archive_override.inherit_global;
        let current_dir = self
            .settings
            .custom_data_dir
            .clone()
            .unwrap_or_else(|| self.data_dir.to_string_lossy().into_owned());

        let extra_controls = vec![
            SettingsControlSpec::StatusBadges {
                badges: vec![
                    SettingsBadgeSpec::muted(format!(
                        "Rolling listings: {}",
                        stats.rolling_listings
                    )),
                    SettingsBadgeSpec::muted(format!(
                        "Rolling threads: {}",
                        stats.rolling_threads
                    )),
                    SettingsBadgeSpec::muted(format!(
                        "DB size: {}",
                        format_bytes_human(stats.db_bytes)
                    )),
                    SettingsBadgeSpec::new(
                        format!("Archived threads: {}", stats.archived_threads),
                        SettingsTone::Success,
                    ),
                ],
            },
            SettingsControlSpec::InfoCallout {
                id: Some("forum_clear_rolling_callout".to_string()),
                text: format!("SQLite database: {}", db_path.display()),
                tone: SettingsTone::Muted,
                trailing_button: Some(SettingsButtonSpec::chip(
                    "Clear Rolling Cache",
                    ForumMessage::ClearRollingCache,
                )),
            },
            SettingsControlSpec::PathRow(SettingsPathRowData {
                label: "Forum Data Directory".to_string(),
                description: Some(
                    "Location of forum_store.sqlite and saved thread screenshots.".to_string(),
                ),
                draft_value: current_dir.clone(),
                active_value: current_dir,
                show_active_caption: false,
                always_enable_save: false,
                placeholder: "Default plugin data directory".to_string(),
                on_input: Arc::new(ForumMessage::SetCustomDataDir),
                on_save: None,
                on_browse: None,
                browse_dialog: (!self.is_sandboxed).then(|| {
                    scry_plugin_sdk::FileDialogRequest::pick_directory(
                        "Select Forum Data Directory",
                        Some(self.data_dir.clone()),
                        |picked| {
                            ForumMessage::SetCustomDataDir(
                                picked
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                            )
                        },
                    )
                }),
                on_open_folder: None,
                on_reset: self
                    .settings
                    .custom_data_dir
                    .is_some()
                    .then(|| ForumMessage::SetCustomDataDir(String::new())),
            }),
        ];

        let archive_card = build_archive_settings_card(ArchiveSettingsCardConfig {
            card_id: "forum_archive_settings".to_string(),
            id_prefix: "forum".to_string(),
            title: "Archiving & Retention".to_string(),
            subtitle: "Manage forum_store.sqlite rolling cache limits and eviction-exempt ThreadArchive retention."
                .to_string(),
            inherit_toggle: Some((inherit, self.global_archive_settings)),
            active_settings: active_arch,
            max_age_draft: self.archive_drafts.max_age_days.clone(),
            max_size_draft: self.archive_drafts.max_size_mib.clone(),
            on_action: Arc::new(ForumMessage::ArchiveSettingsAction),
            header_reset: None,
            extra_controls,
            rolling_dir_path_row: None,
        });

        SettingsSectionSpec::new(vec![archive_card])
    }

    fn build_appearance_settings_spec(&self) -> SettingsSectionSpec<ForumMessage> {
        let card = SettingsCardSpec::new(
            "Forum Appearance",
            vec![SettingsControlSpec::InfoCallout {
                id: None,
                text: "ForumPlugin inherits global Appearance theme and typography settings unless overridden above."
                    .to_string(),
                tone: SettingsTone::Muted,
                trailing_button: None,
            }],
        );
        SettingsSectionSpec::new(vec![card])
    }
}
