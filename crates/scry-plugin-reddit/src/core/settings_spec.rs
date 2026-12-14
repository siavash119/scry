//! Declarative 4-section settings schema for `RedditPlugin`:
//! 1. `"reading"` — Reading
//! 2. `"session"` — Session & Auth
//! 3. `"storage"` — Archiving & Storage
//! 4. `"filters"` — Filters

use std::sync::Arc;

use scry_core::{CardWidthMode, ListingViewMode};
use scry_runtime::{
    ArchiveSettingsCardConfig, PluginSettingsSection, SettingsBadgeSpec, SettingsButtonSpec,
    SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec, SettingsPathRowData,
    SettingsSectionSpec, SettingsTone, build_archive_settings_card, format_bytes_human,
};

use crate::model::route::{RedditCommentSort, RedditListingSort};
use crate::model::settings::{
    DEFAULT_MAX_COMMENT_INDENT_DEPTH, DEFAULT_REDDIT_MAX_CARD_WIDTH_PX,
    DEFAULT_REDDIT_USER_AGENT, RedditThreadViewMode, format_reddit_filter_rules_text,
};

use super::{RedditCore, RedditMessage};

pub fn reddit_settings_sections() -> Vec<PluginSettingsSection> {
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

impl RedditCore {
    pub fn build_settings_section_spec(
        &self,
        section_id: &str,
    ) -> SettingsSectionSpec<RedditMessage> {
        match section_id {
            "storage" => self.build_storage_settings_spec(),
            "session" => self.build_session_settings_spec(),
            "filters" => self.build_filters_settings_spec(),
            _ => self.build_reading_settings_spec(),
        }
    }

    fn build_reading_settings_spec(&self) -> SettingsSectionSpec<RedditMessage> {
        let s = &self.settings;

        let sub_sort_opts: Vec<SettingsChoiceOption<RedditMessage>> = RedditListingSort::ALL
            .into_iter()
            .map(|sort| {
                SettingsChoiceOption::new(
                    format!("reddit_sub_sort_{}", sort.slug()),
                    sort.label(),
                    s.default_subreddit_sort == sort,
                    RedditMessage::SetDefaultSubredditSort(sort),
                )
            })
            .collect();

        let comment_sort_opts: Vec<SettingsChoiceOption<RedditMessage>> = RedditCommentSort::ALL
            .into_iter()
            .map(|sort| {
                SettingsChoiceOption::new(
                    format!("reddit_comment_sort_{}", sort.slug()),
                    sort.label(),
                    s.default_comment_sort == sort,
                    RedditMessage::SetDefaultCommentSort(sort),
                )
            })
            .collect();

        let width_opts: Vec<SettingsChoiceOption<RedditMessage>> = [
            (CardWidthMode::Tight, "Tight (Hug Content)"),
            (CardWidthMode::Fixed, "Fixed Width"),
            (CardWidthMode::Expand, "Expand (Full Width)"),
        ]
        .into_iter()
        .map(|(mode, label)| {
            SettingsChoiceOption::new(
                format!("reddit_card_width_{label}"),
                label,
                s.card_width_mode == mode,
                RedditMessage::SetCardWidthMode(mode),
            )
        })
        .collect();

        let stale_label = if s.auto_refresh_stale_pages_mins == 0 {
            "Off (Manual)".to_string()
        } else {
            format!("{} min", s.auto_refresh_stale_pages_mins)
        };

        let thread_mode_opts: Vec<SettingsChoiceOption<RedditMessage>> = RedditThreadViewMode::ALL
            .into_iter()
            .map(|mode| {
                SettingsChoiceOption::new(
                    format!("reddit_thread_mode_{}", mode.short_label()),
                    mode.label(),
                    s.thread_view_mode == mode,
                    RedditMessage::SetDefaultThreadViewMode(mode),
                )
            })
            .collect();

        let listing_mode_opts = vec![
            SettingsChoiceOption::new(
                "reddit_listing_mode_stream",
                "Stream",
                s.default_listing_view_mode == ListingViewMode::Stream,
                RedditMessage::SetDefaultListingViewMode(ListingViewMode::Stream),
            ),
            SettingsChoiceOption::new(
                "reddit_listing_mode_catalog",
                "Catalog Grid",
                s.default_listing_view_mode == ListingViewMode::Catalog,
                RedditMessage::SetDefaultListingViewMode(ListingViewMode::Catalog),
            ),
        ];

        let reading_card = SettingsCardSpec::new(
            "Reading & Comment Trees",
            vec![
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Thread View Mode".to_string()),
                    description: Some(
                        "Display Reddit threads as a nested reply tree (Threaded) or a Chan-style chronological stream (Flat). Toggle per tab with `v`."
                            .to_string(),
                    ),
                    options: thread_mode_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Listing Layout".to_string()),
                    description: Some(
                        "Display subreddits, user profiles, and search results as a vertical Stream or multi-column Catalog Grid (can also be toggled per tab from the toolbar)."
                            .to_string(),
                    ),
                    options: listing_mode_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Subreddit Sort".to_string()),
                    description: Some(
                        "Initial sort order when opening a subreddit without an explicit sort."
                            .to_string(),
                    ),
                    options: sub_sort_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Default Comment Sort".to_string()),
                    description: Some(
                        "Default sort order requested for Reddit comment threads.".to_string(),
                    ),
                    options: comment_sort_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::Stepper {
                    label: "Max Comment Indent Depth".to_string(),
                    description: Some(
                        "Caps visual nesting indentation so deep reply chains remain readable."
                            .to_string(),
                    ),
                    value_display: format!("{} levels", s.max_comment_indent_depth),
                    inline_input: None,
                    decrement_label: "−".to_string(),
                    on_decrement: (s.max_comment_indent_depth > 1)
                        .then_some(RedditMessage::StepMaxCommentIndentDepth(-1)),
                    increment_label: "+".to_string(),
                    on_increment: (s.max_comment_indent_depth < 16)
                        .then_some(RedditMessage::StepMaxCommentIndentDepth(1)),
                    extra_chips: Vec::new(),
                    reset: (s.max_comment_indent_depth != DEFAULT_MAX_COMMENT_INDENT_DEPTH)
                        .then(|| {
                            SettingsButtonSpec::chip(
                                "Reset",
                                RedditMessage::SetMaxCommentIndentDepth(
                                    DEFAULT_MAX_COMMENT_INDENT_DEPTH,
                                ),
                            )
                        }),
                },
                SettingsControlSpec::Stepper {
                    label: "Auto-Refresh Stale Listings/Threads".to_string(),
                    description: Some(
                        "Automatically refresh cached Reddit pages older than this many minutes (0 = manual refresh only)."
                            .to_string(),
                    ),
                    value_display: stale_label,
                    inline_input: None,
                    decrement_label: "−5m".to_string(),
                    on_decrement: (s.auto_refresh_stale_pages_mins > 0)
                        .then_some(RedditMessage::StepAutoRefreshStaleMins(-5)),
                    increment_label: "+5m".to_string(),
                    on_increment: Some(RedditMessage::StepAutoRefreshStaleMins(5)),
                    extra_chips: Vec::new(),
                    reset: (s.auto_refresh_stale_pages_mins != 0).then(|| {
                        SettingsButtonSpec::chip(
                            "Reset",
                            RedditMessage::SetAutoRefreshStaleMins(0),
                        )
                    }),
                },
            ],
        );

        let display_card = SettingsCardSpec::new(
            "Media & Card Layout",
            vec![
                SettingsControlSpec::Toggle {
                    id: Some("reddit_blur_nsfw".to_string()),
                    label: "Blur NSFW Media".to_string(),
                    description: Some(
                        "Blur over-18 submission images and video posters until clicked."
                            .to_string(),
                    ),
                    value: s.blur_nsfw_media,
                    enabled: true,
                    on_toggle: Arc::new(RedditMessage::ToggleBlurNsfw),
                },
                SettingsControlSpec::Toggle {
                    id: Some("reddit_blur_spoiler".to_string()),
                    label: "Blur Spoiler Media".to_string(),
                    description: Some(
                        "Blur spoiler-tagged submission media until clicked.".to_string(),
                    ),
                    value: s.blur_spoiler_media,
                    enabled: true,
                    on_toggle: Arc::new(RedditMessage::ToggleBlurSpoiler),
                },
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Card Width Mode".to_string()),
                    description: Some(
                        "Tight shrinks cards horizontally to fit content up to max width; Fixed forces exact width; Expand stretches to full stream width."
                            .to_string(),
                    ),
                    options: width_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::Stepper {
                    label: "Card Max / Fixed Width".to_string(),
                    description: Some(
                        "Width in px for Tight max width or Fixed width (0 = unlimited / expand, or >= 240px with no upper limit)."
                            .to_string(),
                    ),
                    value_display: if s.max_card_width_px == 0 {
                        "Unlimited".to_string()
                    } else {
                        format!("{} px", s.max_card_width_px)
                    },
                    inline_input: Some(
                        scry_runtime::SettingsInlineInput::new(
                            self.max_card_width_draft.clone(),
                            DEFAULT_REDDIT_MAX_CARD_WIDTH_PX.to_string(),
                            68.0,
                            RedditMessage::SetMaxCardWidthInput,
                        )
                        .with_submit(RedditMessage::CommitMaxCardWidthInput),
                    ),
                    decrement_label: "−40px".to_string(),
                    on_decrement: Some(RedditMessage::StepMaxCardWidthPx(-40)),
                    increment_label: "+40px".to_string(),
                    on_increment: Some(RedditMessage::StepMaxCardWidthPx(40)),
                    extra_chips: vec![SettingsButtonSpec::chip(
                        "0 (No Cap)",
                        RedditMessage::SetMaxCardWidthPx(0),
                    )],
                    reset: (s.max_card_width_px != DEFAULT_REDDIT_MAX_CARD_WIDTH_PX).then(|| {
                        SettingsButtonSpec::chip(
                            "Reset",
                            RedditMessage::SetMaxCardWidthPx(DEFAULT_REDDIT_MAX_CARD_WIDTH_PX),
                        )
                    }),
                },
            ],
        );

        SettingsSectionSpec::new(vec![reading_card, display_card])
    }

    fn build_storage_settings_spec(&self) -> SettingsSectionSpec<RedditMessage> {
        let s = &self.settings;
        let stats = self.cached_store_stats;
        let inherit = s.archive_override.inherit_global;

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
                id: Some("reddit_rolling_prune_callout".to_string()),
                text: format!(
                    "Rolling media directory: {}",
                    self.store.rolling_media_dir().display()
                ),
                tone: SettingsTone::Muted,
                trailing_button: Some(SettingsButtonSpec::chip(
                    "Prune Rolling Cache",
                    RedditMessage::PruneRollingCache,
                )),
            },
            SettingsControlSpec::PathRow(SettingsPathRowData {
                label: "Reddit Data Directory".to_string(),
                description: Some(
                    "Location of reddit_store.sqlite and archived media files.".to_string(),
                ),
                draft_value: self.store.root_dir().to_string_lossy().into_owned(),
                active_value: self.store.root_dir().to_string_lossy().into_owned(),
                show_active_caption: false,
                always_enable_save: false,
                placeholder: "Default plugin data directory".to_string(),
                on_input: Arc::new(RedditMessage::SetCustomDataDirText),
                on_save: None,
                on_browse: None,
                browse_dialog: (!self.is_sandboxed).then(|| {
                    scry_runtime::FileDialogRequest::pick_directory(
                        "Select Reddit Data Directory",
                        Some(self.store.root_dir().to_path_buf()),
                        |picked| {
                            RedditMessage::SetCustomDataDirText(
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
                    .map(|_| RedditMessage::ResetCustomDataDir),
            }),
        ];

        let archive_card = build_archive_settings_card(ArchiveSettingsCardConfig {
            card_id: "reddit_archive_settings".to_string(),
            id_prefix: "reddit".to_string(),
            title: "Archiving & Rolling Cache".to_string(),
            subtitle: "Configure how browsed Reddit listings and threads are retained locally and whether full media is persisted on archive.".to_string(),
            inherit_toggle: Some((inherit, self.global_archive)),
            active_settings: s.archive_override.settings,
            max_age_draft: self.archive_drafts.max_age_days.clone(),
            max_size_draft: self.archive_drafts.max_size_mib.clone(),
            on_action: Arc::new(RedditMessage::ArchiveSettings),
            header_reset: None,
            extra_controls,
            rolling_dir_path_row: None,
        });

        SettingsSectionSpec::new(vec![archive_card])
    }

    fn build_session_settings_spec(&self) -> SettingsSectionSpec<RedditMessage> {
        let s = &self.settings;
        let cookie_count = self.cookies.read(|store| {
            store
                .origins
                .get("reddit.com")
                .map_or(0, |jar| jar.cookies.len())
        });

        let net_card = SettingsCardSpec::new(
            "Session & Network Pacing",
            vec![
                SettingsControlSpec::StatusBadges {
                    badges: vec![if cookie_count > 0 {
                        SettingsBadgeSpec::new(
                            format!("reddit.com session: {cookie_count} cookie(s) imported"),
                            SettingsTone::Success,
                        )
                    } else {
                        SettingsBadgeSpec::muted(
                            "Public anonymous .json mode (import cookies in Session & Privacy for private/NSFW feeds)",
                        )
                    }],
                },
                SettingsControlSpec::TextInput {
                    label: "User-Agent".to_string(),
                    description: Some(
                        "Descriptive User-Agent sent on Reddit .json requests.".to_string(),
                    ),
                    value: s.user_agent.clone(),
                    placeholder: DEFAULT_REDDIT_USER_AGENT.to_string(),
                    is_password: false,
                    input_width: Some(280.0),
                    on_input: Arc::new(RedditMessage::SetUserAgent),
                    on_submit: None,
                    trailing_button: None,
                    reset: (s.user_agent != DEFAULT_REDDIT_USER_AGENT).then(|| {
                        SettingsButtonSpec::chip(
                            "Reset",
                            RedditMessage::SetUserAgent(DEFAULT_REDDIT_USER_AGENT.to_string()),
                        )
                    }),
                },
                SettingsControlSpec::Stepper {
                    label: "Request Pacing Interval".to_string(),
                    description: Some(
                        "Minimum interval between Reddit API requests to avoid HTTP 429."
                            .to_string(),
                    ),
                    value_display: format!("{} ms", s.request_interval_ms),
                    inline_input: None,
                    decrement_label: "−200ms".to_string(),
                    on_decrement: (s.request_interval_ms > 200)
                        .then_some(RedditMessage::StepRequestIntervalMs(-200)),
                    increment_label: "+200ms".to_string(),
                    on_increment: Some(RedditMessage::StepRequestIntervalMs(200)),
                    extra_chips: Vec::new(),
                    reset: (s.request_interval_ms != 1200)
                        .then(|| SettingsButtonSpec::chip("Reset", RedditMessage::SetRequestIntervalMs(1200))),
                },
                SettingsControlSpec::Toggle {
                    id: Some("reddit_enforce_rate_limits".to_string()),
                    label: "Enforce Rate Limits".to_string(),
                    description: Some(
                        "Pace requests via EndpointRateLimiter and honor Retry-After backoff."
                            .to_string(),
                    ),
                    value: s.enforce_rate_limits,
                    enabled: true,
                    on_toggle: Arc::new(RedditMessage::ToggleEnforceRateLimits),
                },
            ],
        );

        SettingsSectionSpec::new(vec![net_card])
    }

    fn build_filters_settings_spec(&self) -> SettingsSectionSpec<RedditMessage> {
        let rules_text = format_reddit_filter_rules_text(&self.settings.filter_rules);
        let filter_card = SettingsCardSpec::new(
            "Submission & Comment Filters",
            vec![
                SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "One rule per line: literal or /regex/i, optional ;stub or ;hide suffix. Prefix with # to disable a rule. Matches titles, bodies, subreddits, authors, domains, and flairs."
                        .to_string(),
                    tone: SettingsTone::Muted,
                    trailing_button: None,
                },
                SettingsControlSpec::TextArea {
                    id: "reddit_filter_rules_text".to_string(),
                    label: Some("Filter Rules".to_string()),
                    description: None,
                    summary_badge: Some(format!("{} rule(s)", self.settings.filter_rules.len())),
                    value: rules_text,
                    placeholder: "e.g. /megathread/i;stub\npromoted;hide".to_string(),
                    min_height: 140.0,
                    on_change: Arc::new(RedditMessage::SetFilterRulesText),
                    header_reset: (!self.settings.filter_rules.is_empty()).then(|| {
                        SettingsButtonSpec::chip(
                            "Clear",
                            RedditMessage::SetFilterRulesText(String::new()),
                        )
                    }),
                    footer_caption: None,
                },
            ],
        );
        SettingsSectionSpec::new(vec![filter_card])
    }
}
