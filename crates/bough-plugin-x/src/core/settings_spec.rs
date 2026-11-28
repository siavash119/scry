use bough_core::CardWidthMode;
use bough_runtime::{
    PluginSettingsSection, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
    SettingsControlSpec, SettingsSectionSpec, SettingsTone,
};

use crate::model::filter::{XFilterAction, XFilterKind};
use crate::model::post::ConversationDisplayMode;
use crate::model::settings::{
    DEFAULT_AUTO_REFRESH_INTERVAL_SECS, DEFAULT_EXTERNAL_PLAYER_COMMAND, DEFAULT_YT_DLP_COMMAND,
    XExternalPlaybackMode,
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
                label: "Reading & Streams".to_string(),
            },
            PluginSettingsSection {
                id: "session".to_string(),
                label: "Session & Auth".to_string(),
            },
            PluginSettingsSection {
                id: "storage".to_string(),
                label: "Storage & Archiving".to_string(),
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
                        list_controls.push(SettingsControlSpec::toggle(
                            row_lbl,
                            None,
                            rule.enabled,
                            move |en| XMessage::ToggleFilterRuleEnabled {
                                index: idx,
                                enabled: en,
                            },
                        ));
                        list_controls.push(SettingsControlSpec::ButtonRow {
                            label: None,
                            description: None,
                            buttons: vec![SettingsButtonSpec::danger(
                                format!("Remove #{}", idx + 1),
                                XMessage::RemoveFilterRule(idx),
                            )],
                        });
                    }
                    list_controls.push(SettingsControlSpec::ButtonRow {
                        label: Some("Bulk Actions".to_string()),
                        description: None,
                        buttons: vec![SettingsButtonSpec::secondary(
                            "Clear All Filter Rules",
                            XMessage::ClearFilterRules,
                        )],
                    });
                }

                SettingsSectionSpec::new(vec![
                    SettingsCardSpec::new("Add Local XFilterRule", add_controls),
                    SettingsCardSpec::new(
                        format!(
                            "Configured XFilterRules ({})",
                            self.settings.filter_rules.len()
                        ),
                        list_controls,
                    ),
                ])
            }
            "storage" => {
                let stats = self
                    .store
                    .as_ref()
                    .and_then(|s| s.stats().ok())
                    .unwrap_or_default();
                let summary_text = format!(
                    "PinnedArchive: {} thread(s), {} post(s) · RollingCache: {} thread(s), {} post(s) ({:.1} MiB media). Private tabs never touch SQLite or disk.",
                    stats.pinned_threads,
                    stats.pinned_posts,
                    stats.rolling_threads,
                    stats.rolling_posts,
                    (stats.rolling_media_bytes as f64) / (1024.0 * 1024.0),
                );
                let card = SettingsCardSpec::new(
                    "Two-Tier Persistence & Media Retention",
                    vec![
                        SettingsControlSpec::InfoCallout {
                            id: None,
                            text: summary_text,
                            tone: SettingsTone::Info,
                            trailing_button: None,
                        },
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Retention Policy".to_string()),
                            description: Some(
                                "Choose bounded RollingCache + PinnedArchive, permanent ArchiveEverything (preserving remotely deleted posts), or RAM-first PinnedOnly."
                                    .to_string(),
                            ),
                            options: vec![
                                SettingsChoiceOption::new(
                                    "rolling_with_pinned",
                                    "Rolling + Pinned",
                                    self.settings.retention_policy
                                        == RetentionPolicy::RollingWithPinned,
                                    XMessage::SetRetentionPolicy(
                                        RetentionPolicy::RollingWithPinned,
                                    ),
                                ),
                                SettingsChoiceOption::new(
                                    "archive_everything",
                                    "Archive Everything",
                                    self.settings.retention_policy
                                        == RetentionPolicy::ArchiveEverything,
                                    XMessage::SetRetentionPolicy(
                                        RetentionPolicy::ArchiveEverything,
                                    ),
                                ),
                                SettingsChoiceOption::new(
                                    "pinned_only",
                                    "Pinned Only",
                                    self.settings.retention_policy == RetentionPolicy::PinnedOnly,
                                    XMessage::SetRetentionPolicy(RetentionPolicy::PinnedOnly),
                                ),
                            ],
                            trailing_badges: Vec::new(),
                            reset: None,
                        },
                        SettingsControlSpec::toggle(
                            "Auto-Pin Opened Conversation Threads",
                            Some(
                                "Automatically promote every opened normal-tab ConversationThread into eviction-exempt PinnedArchive."
                                    .to_string(),
                            ),
                            self.settings.auto_pin_threads,
                            XMessage::ToggleAutoPinThreads,
                        ),
                        SettingsControlSpec::simple_stepper(
                            "Rolling Cache Max Age",
                            Some(
                                "Evict unpinned RollingCache rows and thumbnails older than this window."
                                    .to_string(),
                            ),
                            format!("{} days", self.settings.rolling_max_age_days),
                            Some(XMessage::StepRollingMaxAgeDays(-5)),
                            Some(XMessage::StepRollingMaxAgeDays(5)),
                            (self.settings.rolling_max_age_days != DEFAULT_ROLLING_MAX_AGE_DAYS)
                                .then_some(XMessage::ResetRollingMaxAgeDays),
                        ),
                        SettingsControlSpec::simple_stepper(
                            "Rolling Cache Disk Budget",
                            Some(
                                "Maximum disk budget for unpinned RollingCache items before oldest-first pruning."
                                    .to_string(),
                            ),
                            format!("{} MiB", self.settings.rolling_max_size_mib),
                            Some(XMessage::StepRollingMaxSizeMib(-256)),
                            Some(XMessage::StepRollingMaxSizeMib(256)),
                            (self.settings.rolling_max_size_mib != DEFAULT_ROLLING_MAX_SIZE_MIB)
                                .then_some(XMessage::ResetRollingMaxSizeMib),
                        ),
                        SettingsControlSpec::ButtonRow {
                            label: Some("Maintenance".to_string()),
                            description: Some(
                                "Immediately prune expired or over-budget unpinned RollingCache items."
                                    .to_string(),
                            ),
                            buttons: vec![SettingsButtonSpec::secondary(
                                "Prune Rolling Cache Now",
                                XMessage::SettingsPruneRollingCacheNow,
                            )],
                        },
                    ],
                );
                SettingsSectionSpec::new(vec![card])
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
                            description: None,
                            options: vec![
                                SettingsChoiceOption::new(
                                    "tight",
                                    "Tight",
                                    self.settings.card_width_mode == CardWidthMode::Tight,
                                    XMessage::SetCardWidthMode(CardWidthMode::Tight),
                                ),
                                SettingsChoiceOption::new(
                                    "fixed",
                                    "Fixed",
                                    self.settings.card_width_mode == CardWidthMode::Fixed,
                                    XMessage::SetCardWidthMode(CardWidthMode::Fixed),
                                ),
                                SettingsChoiceOption::new(
                                    "expand",
                                    "Expand",
                                    self.settings.card_width_mode == CardWidthMode::Expand,
                                    XMessage::SetCardWidthMode(CardWidthMode::Expand),
                                ),
                            ],
                            trailing_badges: Vec::new(),
                            reset: None,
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
                        SettingsControlSpec::text_input(
                            "Default Trend Location",
                            Some(format!(
                                "City, country, or numeric WOEID used when opening Trends (currently WOEID {}). Never mutates server-side X settings.",
                                self.settings.default_trend_woeid
                            )),
                            self.settings.default_trend_location_label.clone(),
                            "Worldwide",
                            XMessage::SetDefaultTrendLocationInput,
                        ),
                        SettingsControlSpec::simple_stepper(
                            "Background Auto-Refresh Interval",
                            Some(
                                "Polling interval for tabs with opt-in 🔄 Auto enabled (uses RequestPriority::Background and skips polls when remaining <= 5)."
                                    .to_string(),
                            ),
                            format!("{}s", self.settings.auto_refresh_interval_secs),
                            Some(XMessage::StepAutoRefreshIntervalSecs(-15)),
                            Some(XMessage::StepAutoRefreshIntervalSecs(15)),
                            (self.settings.auto_refresh_interval_secs
                                != DEFAULT_AUTO_REFRESH_INTERVAL_SECS)
                                .then_some(XMessage::ResetAutoRefreshIntervalSecs),
                        ),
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
                if self.settings.external_playback_mode
                    == XExternalPlaybackMode::DownloadArchiveThenPlay
                {
                    player_controls.push(SettingsControlSpec::TextInput {
                        label: "yt-dlp Command".to_string(),
                        description: Some(
                            "Executable invoked to download & mux full X video+audio into the local archive before opening in your native media player (falls back to direct MP4 fetch if unavailable)."
                                .to_string(),
                        ),
                        value: self.settings.yt_dlp_command.clone(),
                        placeholder: DEFAULT_YT_DLP_COMMAND.to_string(),
                        is_password: false,
                        input_width: None,
                        on_input: std::sync::Arc::new(XMessage::SetYtDlpCommand),
                        on_submit: None,
                        trailing_button: None,
                        reset: (self.settings.yt_dlp_command != DEFAULT_YT_DLP_COMMAND).then(
                            || SettingsButtonSpec::secondary("Reset", XMessage::ResetYtDlpCommand),
                        ),
                    });
                } else {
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
                player_controls.push(SettingsControlSpec::TextInput {
                    label: "Native Media Player Override (Optional)".to_string(),
                    description: Some(
                        "Leave empty to use your OS default native media player, or set a custom player command (e.g. mpv or vlc)."
                            .to_string(),
                    ),
                    value: self.settings.external_player_command.clone(),
                    placeholder: "OS Default Media Player".to_string(),
                    is_password: false,
                    input_width: None,
                    on_input: std::sync::Arc::new(XMessage::SetExternalPlayerCommand),
                    on_submit: None,
                    trailing_button: None,
                    reset: (self.settings.external_player_command
                        != DEFAULT_EXTERNAL_PLAYER_COMMAND)
                        .then(|| {
                            SettingsButtonSpec::secondary(
                                "Reset",
                                XMessage::ResetExternalPlayerCommand,
                            )
                        }),
                });
                let player_card =
                    SettingsCardSpec::new("External Video & Media Playback", player_controls);
                SettingsSectionSpec::new(vec![card, player_card])
            }
        }
    }
}
