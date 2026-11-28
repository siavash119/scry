use bough_core::{CardWidthMode, DEFAULT_CARD_MAX_WIDTH};
use serde::{Deserialize, Serialize};

use super::filter::XFilterRule;
use super::post::ConversationDisplayMode;
use super::store::{
    DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB, RetentionPolicy,
};

pub const DEFAULT_AUTO_REFRESH_INTERVAL_SECS: u32 = 60;

const fn default_auto_refresh_interval_secs() -> u32 {
    DEFAULT_AUTO_REFRESH_INTERVAL_SECS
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
        }
    }
}
