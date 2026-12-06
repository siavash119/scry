use std::sync::Arc;

use scry_core::CardWidthMode;
use scry_runtime::{
    FileDialogRequest, PluginSettingsSection, SettingsButtonSpec, SettingsCardSpec,
    SettingsChoiceOption, SettingsControlSpec, SettingsInlineInput, SettingsPathRowData,
    SettingsSectionSpec, SettingsTone,
};

use crate::model::filter::{XFilterAction, XFilterKind};
use crate::model::post::ConversationDisplayMode;
use crate::model::settings::{
    DEFAULT_AUTO_REFRESH_INTERVAL_SECS, DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS,
    DEFAULT_X_MEDIA_FILENAME_TEMPLATE, DEFAULT_X_THREAD_FOLDER_TEMPLATE,
    MAX_AUTO_REFRESH_STALE_PAGES_MINS, XArchiveNamingConfig, XExternalPlaybackMode,
};
use crate::model::store::{
    DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB, RetentionPolicy,
};

use super::{XCore, XMessage};

impl XCore {
    pub(crate) fn build_settings_sections(&self) -> Vec<PluginSettingsSection> {
        vec![
            PluginSettingsSection {
                id: "reading".to_string(),
                label: "Reading".to_string(),
            },
            PluginSettingsSection {
                id: "session".to_string(),
                label: "Session & Auth".to_string(),
            },
            PluginSettingsSection {
                id: "storage".to_string(),
                label: "Archiving & Storage".to_string(),
            },
            PluginSettingsSection {
                id: "filters".to_string(),
                label: "Filters".to_string(),
            },
        ]
    }

    pub(crate) fn build_settings_section_spec(
        &self,
        section_id: &str,
    ) -> SettingsSectionSpec<XMessage> {
        match section_id {
            "filters" => {
                let placeholder = match self.filter_draft_kind {
                    XFilterKind::Keyword => "e.g. giveaway",
                    XFilterKind::Regex => "e.g. (?i)episode\\s+\\d+\\s+spoiler",
                    XFilterKind::Hashtag => "e.g. #ad",
                    XFilterKind::Handle => "e.g. @noisy_bot",
                };
                let mut add_controls = vec![
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Rule Match Kind".to_string()),
                        description: Some(
                            "Match case-insensitive keywords, Rust regular expressions, #hashtags, or @handles locally."
                                .to_string(),
                        ),
                        options: [
                            XFilterKind::Keyword,
                            XFilterKind::Regex,
                            XFilterKind::Hashtag,
                            XFilterKind::Handle,
                        ]
                        .into_iter()
                        .map(|k| {
                            SettingsChoiceOption::new(
                                format!("kind_{k:?}").to_ascii_lowercase(),
                                k.label(),
                                self.filter_draft_kind == k,
                                XMessage::SetFilterDraftKind(k),
                            )
                        })
                        .collect(),
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Match Action".to_string()),
                        description: Some(
                            "Hide matching XCards completely or collapse them into a 1-line stub expandable on activation."
                                .to_string(),
                        ),
                        options: [XFilterAction::Hide, XFilterAction::CollapseStub]
                            .into_iter()
                            .map(|a| {
                                SettingsChoiceOption::new(
                                    format!("action_{a:?}").to_ascii_lowercase(),
                                    a.label(),
                                    self.filter_draft_action == a,
                                    XMessage::SetFilterDraftAction(a),
                                )
                            })
                            .collect(),
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::TextInput {
                        label: "Pattern".to_string(),
                        description: None,
                        value: self.filter_draft_pattern.clone(),
                        placeholder: placeholder.to_string(),
                        is_password: false,
                        input_width: None,
                        on_input: std::sync::Arc::new(XMessage::SetFilterDraftPattern),
                        on_submit: Some(XMessage::AddDraftFilterRule),
                        trailing_button: Some(SettingsButtonSpec::primary(
                            "Add Rule",
                            XMessage::AddDraftFilterRule,
                        )),
                        reset: None,
                    },
                ];
                if let Some(ref err_txt) = self.filter_draft_error {
                    add_controls.push(SettingsControlSpec::InfoCallout {
                        id: None,
                        text: err_txt.clone(),
                        tone: SettingsTone::Danger,
                        trailing_button: None,
                    });
                }
                add_controls.push(SettingsControlSpec::toggle(
                    "Blur Sensitive Media Thumbnails",
                    Some("Blur thumbnails flagged possibly_sensitive until clicked.".to_string()),
                    self.settings.blur_sensitive_media,
                    XMessage::ToggleBlurSensitive,
                ));

                let mut list_controls: Vec<SettingsControlSpec<XMessage>> = Vec::new();
                if self.settings.filter_rules.is_empty() {
                    list_controls.push(SettingsControlSpec::InfoCallout {
                        id: None,
                        text: "No local XFilterRules configured yet.".to_string(),
                        tone: SettingsTone::Muted,
                        trailing_button: None,
                    });
                } else {
                    for (idx, rule) in self.settings.filter_rules.iter().enumerate() {
                        let row_lbl = format!("{} · {}", rule.summary_label(), rule.action.label());
                        list_controls.push(SettingsControlSpec::SegmentedChoices {
                            label: Some(row_lbl),
                            description: None,
                            options: vec![SettingsChoiceOption::new(
                                format!("x_filter_rule_{idx}"),
                                if rule.enabled { "Enabled" } else { "Paused" },
                                rule.enabled,
                                XMessage::ToggleFilterRuleEnabled {
                                    index: idx,
                                    enabled: !rule.enabled,
                                },
                            )],
                            trailing_badges: Vec::new(),
                            reset: Some(SettingsButtonSpec::chip(
                                "✕ Remove",
                                XMessage::RemoveFilterRule(idx),
                            )),
                        });
                    }
                }
                list_controls.push(SettingsControlSpec::section_header(
                    "Rule Syntax (Bulk Edit / Copy-Paste)",
                ));
                list_controls.push(SettingsControlSpec::TextArea {
                    id: "x_filter_rules_text".to_string(),
                    label: None,
                    description: Some(
                        "One rule per line: /pattern/i; stub, #hashtag; hide, @handle; stub, keyword; hide, or # disabled: ... (# comments ignored)."
                            .to_string(),
                    ),
                    summary_badge: None,
                    value: self.filter_rules_text_draft.clone(),
                    placeholder:
                        "# Example rules:\n/episode\\s+\\d+\\s+spoiler/i; stub\n#ad; stub\n@noisy_bot; hide\ngiveaway; hide"
                            .to_string(),
                    min_height: 120.0,
                    on_change: std::sync::Arc::new(XMessage::SetFilterRulesText),
                    header_reset: None,
                    footer_caption: None,
                });
                if let Some(ref text_err) = self.filter_rules_text_error {
                    list_controls.push(SettingsControlSpec::InfoCallout {
                        id: None,
                        text: text_err.clone(),
                        tone: SettingsTone::Danger,
                        trailing_button: None,
                    });
                }

                let mut rules_card = SettingsCardSpec::new(
                    format!("Filter Rules ({})", self.settings.filter_rules.len()),
                    list_controls,
                );
                if !self.settings.filter_rules.is_empty() {
                    rules_card = rules_card.with_reset("Clear Rules", XMessage::ClearFilterRules);
                }

                SettingsSectionSpec::new(vec![
                    SettingsCardSpec::new("Add Filter Rule", add_controls),
                    rules_card,
                ])
            }
            "storage" => {
                let eff_arch = self.effective_archive_settings();
                let stats = self
                    .store
                    .as_ref()
                    .and_then(|s| s.stats().ok())
                    .unwrap_or_default();
                let summary_text = format!(
                    "ThreadArchive: {} thread(s), {} post(s) · RollingCache: {} thread(s), {} post(s) ({:.1} MiB media). Private tabs never touch SQLite or disk.",
                    stats.pinned_threads,
                    stats.pinned_posts,
                    stats.rolling_threads,
                    stats.rolling_posts,
                    (stats.rolling_media_bytes as f64) / (1024.0 * 1024.0),
                );
                let mut retention_controls = vec![
                    SettingsControlSpec::InfoCallout {
                        id: None,
                        text: summary_text,
                        tone: SettingsTone::Info,
                        trailing_button: None,
                    },
                    SettingsControlSpec::toggle(
                        "Inherit Global Archiving & Cache",
                        Some(
                            "Use the global Archiving & Cache policy from Settings → Archiving & Cache, or disable to configure X-specific overrides."
                                .to_string(),
                        ),
                        self.settings.archive_override.inherit_global,
                        XMessage::ToggleArchiveInheritGlobal,
                    ),
                ];
                if self.settings.archive_override.inherit_global {
                    let age_str = if eff_arch.rolling_max_age_days == 0 {
                        "Unlimited".to_string()
                    } else {
                        format!("{}d", eff_arch.rolling_max_age_days)
                    };
                    let size_str = if eff_arch.rolling_max_size_mib == 0 {
                        "Unlimited".to_string()
                    } else {
                        format!("{} MiB", eff_arch.rolling_max_size_mib)
                    };
                    let full_str = if eff_arch.archive_full_media_by_default {
                        "On"
                    } else {
                        "Off"
                    };
                    retention_controls.push(SettingsControlSpec::InfoCallout {
                        id: Some("x_archive_inherited_summary".to_string()),
                        text: format!(
                            "Inheriting Global: {} · Rolling Cache: {} / {} · Full Media on Archive: {}",
                            eff_arch.retention_policy.label(),
                            age_str,
                            size_str,
                            full_str,
                        ),
                        tone: SettingsTone::Muted,
                        trailing_button: None,
                    });
                } else {
                    let custom = self.settings.archive_override.settings;
                    retention_controls.push(SettingsControlSpec::SegmentedChoices {
                        label: Some("Retention Policy".to_string()),
                        description: Some(
                            "Choose bounded RollingCache + ThreadArchive, permanent ArchiveEverything (preserving remotely deleted posts), or RAM-first ArchivedOnly."
                                .to_string(),
                        ),
                        options: RetentionPolicy::ALL
                            .into_iter()
                            .map(|p| {
                                SettingsChoiceOption::new(
                                    format!("x_retention_{p:?}").to_ascii_lowercase(),
                                    p.label(),
                                    custom.retention_policy == p,
                                    XMessage::SetRetentionPolicy(p),
                                )
                            })
                            .collect(),
                        trailing_badges: Vec::new(),
                        reset: None,
                    });
                    retention_controls.push(SettingsControlSpec::Stepper {
                        label: "Rolling Cache Max Age".to_string(),
                        description: Some(
                            "Evict unarchived RollingCache rows and thumbnails older than this window (0 = unlimited, 1 – 3650 days)."
                                .to_string(),
                        ),
                        value_display: if custom.rolling_max_age_days == 0 {
                            "Unlimited".to_string()
                        } else {
                            format!("{} days", custom.rolling_max_age_days)
                        },
                        inline_input: Some(
                            SettingsInlineInput::new(
                                self.rolling_max_age_days_draft.clone(),
                                DEFAULT_ROLLING_MAX_AGE_DAYS.to_string(),
                                56.0,
                                XMessage::SetRollingMaxAgeDaysInput,
                            )
                            .with_submit(XMessage::CommitRollingMaxAgeDaysInput),
                        ),
                        decrement_label: "−5d".to_string(),
                        on_decrement: (custom.rolling_max_age_days > 0)
                            .then_some(XMessage::StepRollingMaxAgeDays(-5)),
                        increment_label: "+5d".to_string(),
                        on_increment: (custom.rolling_max_age_days < 3650)
                            .then_some(XMessage::StepRollingMaxAgeDays(5)),
                        extra_chips: Vec::new(),
                        reset: Some(SettingsButtonSpec::reset_chip_if(
                            custom.rolling_max_age_days != DEFAULT_ROLLING_MAX_AGE_DAYS,
                            XMessage::ResetRollingMaxAgeDays,
                        )),
                    });
                    retention_controls.push(SettingsControlSpec::Stepper {
                        label: "Rolling Cache Disk Budget".to_string(),
                        description: Some(
                            "Maximum disk budget for unarchived RollingCache items before oldest-first pruning (0 = unlimited, 64 – 65536 MiB)."
                                .to_string(),
                        ),
                        value_display: if custom.rolling_max_size_mib == 0 {
                            "Unlimited".to_string()
                        } else {
                            format!("{} MiB", custom.rolling_max_size_mib)
                        },
                        inline_input: Some(
                            SettingsInlineInput::new(
                                self.rolling_max_size_mib_draft.clone(),
                                DEFAULT_ROLLING_MAX_SIZE_MIB.to_string(),
                                64.0,
                                XMessage::SetRollingMaxSizeMibInput,
                            )
                            .with_submit(XMessage::CommitRollingMaxSizeMibInput),
                        ),
                        decrement_label: "−256 MiB".to_string(),
                        on_decrement: (custom.rolling_max_size_mib > 0)
                            .then_some(XMessage::StepRollingMaxSizeMib(-256)),
                        increment_label: "+256 MiB".to_string(),
                        on_increment: (custom.rolling_max_size_mib < 65_536)
                            .then_some(XMessage::StepRollingMaxSizeMib(256)),
                        extra_chips: Vec::new(),
                        reset: Some(SettingsButtonSpec::reset_chip_if(
                            custom.rolling_max_size_mib != DEFAULT_ROLLING_MAX_SIZE_MIB,
                            XMessage::ResetRollingMaxSizeMib,
                        )),
                    });
                    retention_controls.push(SettingsControlSpec::toggle(
                        "Download Full Media on Archive",
                        Some(
                            "When enabled, clicking Archive also downloads full-resolution original images and videos into a FullMediaArchive."
                                .to_string(),
                        ),
                        custom.archive_full_media_by_default,
                        XMessage::ToggleArchiveFullMediaByDefault,
                    ));
                }
                retention_controls.push(SettingsControlSpec::ButtonRow {
                    label: Some("Maintenance".to_string()),
                    description: Some(
                        "Immediately prune expired or over-budget unarchived RollingCache items."
                            .to_string(),
                    ),
                    buttons: vec![SettingsButtonSpec::secondary(
                        "Prune Rolling Cache Now",
                        XMessage::SettingsPruneRollingCacheNow,
                    )],
                });
                let card = SettingsCardSpec::new(
                    "Two-Tier Persistence & Media Retention",
                    retention_controls,
                );

                let eff_pinned_dir = self.effective_pinned_archive_dir();
                let eff_pinned_str = eff_pinned_dir.to_string_lossy().into_owned();
                let default_pinned_str = self
                    .default_pinned_archive_dir()
                    .to_string_lossy()
                    .into_owned();
                let pinned_row = SettingsPathRowData::new(
                    "Pinned Archive Directory",
                    default_pinned_str,
                    &self.pinned_archive_dir_draft,
                    eff_pinned_str,
                    XMessage::SetPinnedArchiveDirDraft,
                )
                .with_description(
                    "Permanent root for pinned threads, thread.json snapshots, archived media, and RelativeToArchive screenshots.",
                )
                .with_browse_dialog(FileDialogRequest::pick_directory(
                    "Select Pinned Archive Directory",
                    (!eff_pinned_dir.as_os_str().is_empty()).then_some(eff_pinned_dir),
                    XMessage::PinnedArchiveDirPicked,
                ))
                .with_on_browse(XMessage::BrowsePinnedArchiveDir)
                .with_save(XMessage::SavePinnedArchiveDir)
                .with_open_folder(XMessage::OpenPinnedArchiveFolder)
                .with_reset(
                    self.settings
                        .pinned_archive_dir
                        .is_some()
                        .then_some(XMessage::ResetPinnedArchiveDir),
                );

                let eff_rolling_dir = self.effective_rolling_cache_dir();
                let eff_rolling_str = eff_rolling_dir.to_string_lossy().into_owned();
                let default_rolling_str = self
                    .default_rolling_cache_dir()
                    .to_string_lossy()
                    .into_owned();
                let rolling_row = SettingsPathRowData::new(
                    "Rolling Cache Directory",
                    default_rolling_str,
                    &self.rolling_cache_dir_draft,
                    eff_rolling_str,
                    XMessage::SetRollingCacheDirDraft,
                )
                .with_description(
                    "Bounded cache directory for unpinned RollingCache SQLite rows and thumbnails (e.g. fast NVMe or /tmp).",
                )
                .with_browse_dialog(FileDialogRequest::pick_directory(
                    "Select Rolling Cache Directory",
                    (!eff_rolling_dir.as_os_str().is_empty()).then_some(eff_rolling_dir),
                    XMessage::RollingCacheDirPicked,
                ))
                .with_on_browse(XMessage::BrowseRollingCacheDir)
                .with_save(XMessage::SaveRollingCacheDir)
                .with_open_folder(XMessage::OpenRollingCacheFolder)
                .with_reset(
                    self.settings
                        .rolling_cache_dir
                        .is_some()
                        .then_some(XMessage::ResetRollingCacheDir),
                );

                let dirs_card = SettingsCardSpec::new(
                    "Storage & Cache Directories",
                    vec![
                        SettingsControlSpec::PathRow(pinned_row),
                        SettingsControlSpec::PathRow(rolling_row),
                    ],
                )
                .with_subtitle(
                    "Physically separate permanent PinnedArchive storage from bounded RollingCache scratch files.",
                );

                let tpl_draft_norm = self.archive_naming_draft.clone().normalized();
                let tpl_dirty = tpl_draft_norm != self.settings.archive_naming;
                let tpl_modified = self.settings.archive_naming != XArchiveNamingConfig::default()
                    || tpl_dirty;
                let preview_text = format!("Preview: {}", tpl_draft_norm.preview_sample());

                let mut templates_card = SettingsCardSpec::new(
                    "Archive Naming Templates",
                    vec![
                        SettingsControlSpec::TextInput {
                            label: "Pinned Thread Folder Template".to_string(),
                            description: Some(
                                "Supports {handle}, {author}, {YYYY}, {MM}, {DD}, {YYYY-MM}, {thread}, and {title}."
                                    .to_string(),
                            ),
                            value: self.archive_naming_draft.thread_folder_template.clone(),
                            placeholder: DEFAULT_X_THREAD_FOLDER_TEMPLATE.to_string(),
                            is_password: false,
                            input_width: Some(320.0),
                            on_input: Arc::new(XMessage::SetThreadFolderTemplateDraft),
                            on_submit: Some(XMessage::SaveArchiveNamingTemplates),
                            trailing_button: None,
                            reset: None,
                        },
                        SettingsControlSpec::TextInput {
                            label: "Archived Media Filename Template".to_string(),
                            description: Some(
                                "Supports {post}, {index}, {media_id}, {handle}, and {orig} (extension appended automatically)."
                                    .to_string(),
                            ),
                            value: self.archive_naming_draft.media_filename_template.clone(),
                            placeholder: DEFAULT_X_MEDIA_FILENAME_TEMPLATE.to_string(),
                            is_password: false,
                            input_width: Some(320.0),
                            on_input: Arc::new(XMessage::SetMediaFilenameTemplateDraft),
                            on_submit: Some(XMessage::SaveArchiveNamingTemplates),
                            trailing_button: None,
                            reset: None,
                        },
                        SettingsControlSpec::InfoCallout {
                            id: Some("x_archive_templates_preview".to_string()),
                            text: preview_text,
                            tone: SettingsTone::Info,
                            trailing_button: Some(SettingsButtonSpec::primary_active(
                                "Save Templates",
                                tpl_dirty,
                                XMessage::SaveArchiveNamingTemplates,
                            )),
                        },
                    ],
                )
                .with_subtitle(
                    "Folder hierarchy and media filenames written inside Pinned Archive Directory when archiving threads.",
                );
                if tpl_modified {
                    templates_card = templates_card
                        .with_reset("Reset Templates", XMessage::ResetArchiveNamingTemplates);
                }

                SettingsSectionSpec::new(vec![card, dirs_card, templates_card])
            }
            "session" => {
                let has_auth = self.cookie_store.has_authenticated_session(false);
                let twid = self
                    .cookie_store
                    .logged_in_twid(false)
                    .map(|id| format!(" (user #{id})"))
                    .unwrap_or_default();
                let status_text = if has_auth {
                    format!("Active .x.com session loaded{twid}.")
                } else {
                    "No active .x.com session imported; public threads use Guest Syndication + SSR preview.".to_string()
                };
                let card = SettingsCardSpec::new(
                    "Personal X Browser Session",
                    vec![
                        SettingsControlSpec::InfoCallout {
                            id: None,
                            text: status_text,
                            tone: if has_auth {
                                SettingsTone::Success
                            } else {
                                SettingsTone::Info
                            },
                            trailing_button: None,
                        },
                        SettingsControlSpec::ButtonRow {
                            label: Some("Import Browser Cookies".to_string()),
                            description: Some(
                                "Import auth_token, ct0, twid, and kdt from Firefox/Gecko or Linux Chromium."
                                    .to_string(),
                            ),
                            buttons: vec![SettingsButtonSpec::primary(
                                "Import from Browser",
                                XMessage::SettingsImportBrowserCookies,
                            )],
                        },
                        SettingsControlSpec::toggle(
                            "Enforce Endpoint Rate Limits",
                            Some(
                                "Honor server x-rate-limit-remaining windows and Retry-After backoffs."
                                    .to_string(),
                            ),
                            self.settings.enforce_rate_limits,
                            XMessage::ToggleEnforceRateLimits,
                        ),
                    ],
                );
                SettingsSectionSpec::new(vec![card])
            }
            _ => {
                let card = SettingsCardSpec::new(
                    "Conversation & Card Display",
                    vec![
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Default Conversation Layout".to_string()),
                            description: Some(
                                "Choose indented Threaded Tree or Flat Chronological order for opened ConversationThreads."
                                    .to_string(),
                            ),
                            options: vec![
                                SettingsChoiceOption::new(
                                    "threaded",
                                    "Nested (Chan-Style)",
                                    self.settings.default_conversation_mode
                                        == ConversationDisplayMode::ThreadedTree,
                                    XMessage::SetDefaultConversationMode(
                                        ConversationDisplayMode::ThreadedTree,
                                    ),
                                ),
                                SettingsChoiceOption::new(
                                    "flat",
                                    "Flat Chronological",
                                    self.settings.default_conversation_mode
                                        == ConversationDisplayMode::FlatChronological,
                                    XMessage::SetDefaultConversationMode(
                                        ConversationDisplayMode::FlatChronological,
                                    ),
                                ),
                            ],
                            trailing_badges: Vec::new(),
                            reset: None,
                        },
                        SettingsControlSpec::toggle(
                            "Hide Posts Written Before OP (Platform Ads)",
                            Some(
                                "Hide conversation replies whose creation timestamp precedes the OP (which on X are almost always injected platform ads)."
                                    .to_string(),
                            ),
                            self.settings.hide_posts_before_op,
                            XMessage::ToggleHidePostsBeforeOp,
                        ),
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Card Width Mode".to_string()),
                            description: Some(
                                "Tight shrinks cards horizontally to fit content up to max width; Fixed forces exact width; Expand stretches to full stream width."
                                    .to_string(),
                            ),
                            options: vec![
                                SettingsChoiceOption::new(
                                    "tight",
                                    "Tight (Hug Content)",
                                    self.settings.card_width_mode == CardWidthMode::Tight,
                                    XMessage::SetCardWidthMode(CardWidthMode::Tight),
                                ),
                                SettingsChoiceOption::new(
                                    "fixed",
                                    "Fixed Width",
                                    self.settings.card_width_mode == CardWidthMode::Fixed,
                                    XMessage::SetCardWidthMode(CardWidthMode::Fixed),
                                ),
                                SettingsChoiceOption::new(
                                    "expand",
                                    "Expand (Full Width)",
                                    self.settings.card_width_mode == CardWidthMode::Expand,
                                    XMessage::SetCardWidthMode(CardWidthMode::Expand),
                                ),
                            ],
                            trailing_badges: Vec::new(),
                            reset: None,
                        },
                        SettingsControlSpec::Stepper {
                            label: "Card Max / Fixed Width".to_string(),
                            description: Some(
                                "Width in px for Tight max width or Fixed width (0 = unlimited / expand, or >= 240px with no upper limit)."
                                    .to_string(),
                            ),
                            value_display: if self.settings.max_card_width == 0 {
                                "Unlimited".to_string()
                            } else {
                                format!("{} px", self.settings.max_card_width)
                            },
                            inline_input: Some(
                                SettingsInlineInput::new(
                                    self.max_card_width_draft.clone(),
                                    scry_core::DEFAULT_CARD_MAX_WIDTH.to_string(),
                                    68.0,
                                    XMessage::SetMaxCardWidthInput,
                                )
                                .with_submit(XMessage::CommitMaxCardWidthInput),
                            ),
                            decrement_label: "−40px".to_string(),
                            on_decrement: Some(XMessage::StepMaxCardWidth(-40)),
                            increment_label: "+40px".to_string(),
                            on_increment: Some(XMessage::StepMaxCardWidth(40)),
                            extra_chips: vec![SettingsButtonSpec::chip(
                                "0 (No Cap)",
                                XMessage::SetMaxCardWidth(0),
                            )],
                            reset: (self.settings.max_card_width
                                != scry_core::DEFAULT_CARD_MAX_WIDTH)
                                .then(|| {
                                    SettingsButtonSpec::chip(
                                        "Reset",
                                        XMessage::SetMaxCardWidth(
                                            scry_core::DEFAULT_CARD_MAX_WIDTH,
                                        ),
                                    )
                                }),
                        },
                        SettingsControlSpec::toggle(
                            "Blur Sensitive Media Thumbnails",
                            Some(
                                "Blur thumbnails marked possibly_sensitive until explicitly clicked."
                                    .to_string(),
                            ),
                            self.settings.blur_sensitive_media,
                            XMessage::ToggleBlurSensitive,
                        ),
                        SettingsControlSpec::TextInput {
                            label: "Default Trend Location".to_string(),
                            description: Some(format!(
                                "City, country, or numeric WOEID used when opening Trends (resolved: {} · WOEID {}). Press Enter or Apply to match partial names.",
                                self.settings.default_trend_location_label,
                                self.settings.default_trend_woeid
                            )),
                            value: self.default_trend_location_draft.clone(),
                            placeholder: "Worldwide, United States, Tokyo, or WOEID…".to_string(),
                            is_password: false,
                            input_width: Some(220.0),
                            on_input: std::sync::Arc::new(XMessage::SetDefaultTrendLocationInput),
                            on_submit: Some(XMessage::CommitDefaultTrendLocationInput),
                            trailing_button: Some(SettingsButtonSpec::chip(
                                "Apply",
                                XMessage::CommitDefaultTrendLocationInput,
                            )),
                            reset: (self.settings.default_trend_woeid != 1).then(|| {
                                SettingsButtonSpec::chip(
                                    "Reset",
                                    XMessage::ResetDefaultTrendLocation,
                                )
                            }),
                        },
                        SettingsControlSpec::Stepper {
                            label: "Background Auto-Refresh Interval".to_string(),
                            description: Some(
                                "Polling interval for tabs with opt-in 🔄 Auto enabled (15 – 3600s; uses RequestPriority::Background and skips polls when remaining <= 5)."
                                    .to_string(),
                            ),
                            value_display: format!("{}s", self.settings.auto_refresh_interval_secs),
                            inline_input: Some(
                                SettingsInlineInput::new(
                                    self.auto_refresh_interval_secs_draft.clone(),
                                    DEFAULT_AUTO_REFRESH_INTERVAL_SECS.to_string(),
                                    56.0,
                                    XMessage::SetAutoRefreshIntervalSecsInput,
                                )
                                .with_submit(XMessage::CommitAutoRefreshIntervalSecsInput),
                            ),
                            decrement_label: "−15s".to_string(),
                            on_decrement: (self.settings.auto_refresh_interval_secs > 15)
                                .then_some(XMessage::StepAutoRefreshIntervalSecs(-15)),
                            increment_label: "+15s".to_string(),
                            on_increment: (self.settings.auto_refresh_interval_secs < 3600)
                                .then_some(XMessage::StepAutoRefreshIntervalSecs(15)),
                            extra_chips: Vec::new(),
                            reset: Some(SettingsButtonSpec::reset_chip_if(
                                self.settings.auto_refresh_interval_secs
                                    != DEFAULT_AUTO_REFRESH_INTERVAL_SECS,
                                XMessage::ResetAutoRefreshIntervalSecs,
                            )),
                        },
                        SettingsControlSpec::Stepper {
                            label: "Auto-Refresh Stale Pages".to_string(),
                            description: Some(
                                "Automatically refresh cached X timelines and threads on open when older than this many minutes (0 = Off, manual refresh only)."
                                    .to_string(),
                            ),
                            value_display: if self.settings.auto_refresh_stale_pages_mins == 0 {
                                "Off".to_string()
                            } else {
                                format!("{}m", self.settings.auto_refresh_stale_pages_mins)
                            },
                            inline_input: Some(
                                SettingsInlineInput::new(
                                    self.auto_refresh_stale_pages_mins_draft.clone(),
                                    DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS.to_string(),
                                    56.0,
                                    XMessage::SetAutoRefreshStalePagesMinsInput,
                                )
                                .with_submit(XMessage::CommitAutoRefreshStalePagesMinsInput),
                            ),
                            decrement_label: "−5m".to_string(),
                            on_decrement: (self.settings.auto_refresh_stale_pages_mins > 0)
                                .then_some(XMessage::StepAutoRefreshStalePagesMins(-5)),
                            increment_label: "+5m".to_string(),
                            on_increment: (self.settings.auto_refresh_stale_pages_mins
                                < MAX_AUTO_REFRESH_STALE_PAGES_MINS)
                                .then_some(XMessage::StepAutoRefreshStalePagesMins(5)),
                            extra_chips: Vec::new(),
                            reset: Some(SettingsButtonSpec::reset_chip_if(
                                self.settings.auto_refresh_stale_pages_mins
                                    != DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS,
                                XMessage::ResetAutoRefreshStalePagesMins,
                            )),
                        },
                    ],
                );
                let mut player_controls = vec![
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("External Video & Media Action".to_string()),
                        description: Some(
                            "Choose whether opening X videos/GIFs downloads & archives via yt-dlp before launching your native media player, or opens the link directly in your native media player."
                                .to_string(),
                        ),
                        options: vec![
                            SettingsChoiceOption::new(
                                "download_archive_then_play",
                                XExternalPlaybackMode::DownloadArchiveThenPlay.label(),
                                self.settings.external_playback_mode
                                    == XExternalPlaybackMode::DownloadArchiveThenPlay,
                                XMessage::SetExternalPlaybackMode(
                                    XExternalPlaybackMode::DownloadArchiveThenPlay,
                                ),
                            ),
                            SettingsChoiceOption::new(
                                "open_link_in_player",
                                XExternalPlaybackMode::OpenLinkInPlayer.label(),
                                self.settings.external_playback_mode
                                    == XExternalPlaybackMode::OpenLinkInPlayer,
                                XMessage::SetExternalPlaybackMode(
                                    XExternalPlaybackMode::OpenLinkInPlayer,
                                ),
                            ),
                        ],
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                ];
                if self.settings.external_playback_mode == XExternalPlaybackMode::OpenLinkInPlayer
                {
                    player_controls.push(SettingsControlSpec::toggle(
                        "Pass Post Status URL to Native Player",
                        Some(format!(
                            "Pass {}/<user>/status/<id> instead of raw CDN URL when opening links directly in your native player (recommended for mpv + yt-dlp).",
                            self.endpoints.web_origin
                        )),
                        self.settings.prefer_status_url_for_player,
                        XMessage::TogglePreferStatusUrlForPlayer,
                    ));
                }
                player_controls.push(SettingsControlSpec::ButtonRow {
                    label: Some("Player & yt-dlp Executables".to_string()),
                    description: Some(
                        "Configure your global external media player and yt-dlp commands in Shell → Media & Playback."
                            .to_string(),
                    ),
                    buttons: vec![SettingsButtonSpec::secondary(
                        "⚙ Open Media & Playback →",
                        XMessage::OpenMediaPlaybackSettings,
                    )],
                });
                let player_card =
                    SettingsCardSpec::new("External Video & Media Playback", player_controls);
                SettingsSectionSpec::new(vec![card, player_card])
            }
        }
    }
}
