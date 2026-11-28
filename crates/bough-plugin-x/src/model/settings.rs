use bough_core::{CardWidthMode, DEFAULT_CARD_MAX_WIDTH};
use serde::{Deserialize, Serialize};

use super::filter::XFilterRule;
use super::post::ConversationDisplayMode;
use super::store::{
    DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB, RetentionPolicy,
};

pub const DEFAULT_AUTO_REFRESH_INTERVAL_SECS: u32 = 60;
pub const DEFAULT_YT_DLP_COMMAND: &str = "yt-dlp";
pub const DEFAULT_EXTERNAL_PLAYER_COMMAND: &str = "";

/// How `XPlugin` handles opening post videos, GIFs, or posts in the user's native media player (`O` / `▶ Play` / video tile click).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XExternalPlaybackMode {
    /// Download with `yt-dlp` (with HTTP `.mp4` fallback), archive into `XStore` (`orig/` + SQLite `media_assets` on normal tabs, or `0700` `tmpfs` RAM in `PrivateTab`s), then open the local file in the native media player.
    #[default]
    DownloadArchiveThenPlay,
    /// Pass the post or media URL directly to the native media player without downloading/archiving first.
    OpenLinkInPlayer,
}

impl XExternalPlaybackMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::DownloadArchiveThenPlay => "Download & Archive (yt-dlp), then Open",
            Self::OpenLinkInPlayer => "Open Link in Native Player",
        }
    }
}

const fn default_auto_refresh_interval_secs() -> u32 {
    DEFAULT_AUTO_REFRESH_INTERVAL_SECS
}

fn default_yt_dlp_command() -> String {
    DEFAULT_YT_DLP_COMMAND.to_string()
}

fn default_external_player_command() -> String {
    DEFAULT_EXTERNAL_PLAYER_COMMAND.to_string()
}

const fn default_true() -> bool {
    true
}

const fn default_rolling_max_age_days() -> u32 {
    DEFAULT_ROLLING_MAX_AGE_DAYS
}

const fn default_rolling_max_size_mib() -> u32 {
    DEFAULT_ROLLING_MAX_SIZE_MIB
}

fn default_trend_woeid() -> u32 {
    1
}

fn default_trend_location_label() -> String {
    "Worldwide".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XSettings {
    pub default_conversation_mode: ConversationDisplayMode,
    pub card_width_mode: CardWidthMode,
    pub max_card_width: u32,
    pub blur_sensitive_media: bool,
    pub enforce_rate_limits: bool,
    #[serde(default = "default_trend_woeid")]
    pub default_trend_woeid: u32,
    #[serde(default = "default_trend_location_label")]
    pub default_trend_location_label: String,
    #[serde(default)]
    pub retention_policy: RetentionPolicy,
    #[serde(default)]
    pub auto_pin_threads: bool,
    #[serde(default = "default_rolling_max_age_days")]
    pub rolling_max_age_days: u32,
    #[serde(default = "default_rolling_max_size_mib")]
    pub rolling_max_size_mib: u32,
    #[serde(default)]
    pub filter_rules: Vec<XFilterRule>,
    #[serde(default = "default_auto_refresh_interval_secs")]
    pub auto_refresh_interval_secs: u32,
    #[serde(default)]
    pub external_playback_mode: XExternalPlaybackMode,
    #[serde(default = "default_yt_dlp_command")]
    pub yt_dlp_command: String,
    #[serde(default = "default_external_player_command")]
    pub external_player_command: String,
    #[serde(default = "default_true")]
    pub prefer_status_url_for_player: bool,
    #[serde(default)]
    pub hide_posts_before_op: bool,
}

impl Default for XSettings {
    fn default() -> Self {
        Self {
            default_conversation_mode: ConversationDisplayMode::ThreadedTree,
            card_width_mode: CardWidthMode::Fixed,
            max_card_width: DEFAULT_CARD_MAX_WIDTH,
            blur_sensitive_media: true,
            enforce_rate_limits: true,
            default_trend_woeid: default_trend_woeid(),
            default_trend_location_label: default_trend_location_label(),
            retention_policy: RetentionPolicy::RollingWithPinned,
            auto_pin_threads: false,
            rolling_max_age_days: DEFAULT_ROLLING_MAX_AGE_DAYS,
            rolling_max_size_mib: DEFAULT_ROLLING_MAX_SIZE_MIB,
            filter_rules: Vec::new(),
            auto_refresh_interval_secs: DEFAULT_AUTO_REFRESH_INTERVAL_SECS,
            external_playback_mode: XExternalPlaybackMode::DownloadArchiveThenPlay,
            yt_dlp_command: default_yt_dlp_command(),
            external_player_command: default_external_player_command(),
            prefer_status_url_for_player: true,
            hide_posts_before_op: false,
        }
    }
}
