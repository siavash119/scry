use bough_core::{CardWidthMode, DEFAULT_CARD_MAX_WIDTH};
use serde::{Deserialize, Serialize};

use super::post::ConversationDisplayMode;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XSettings {
    pub default_conversation_mode: ConversationDisplayMode,
    pub card_width_mode: CardWidthMode,
    pub max_card_width: u32,
    pub blur_sensitive_media: bool,
    pub enforce_rate_limits: bool,
}

impl Default for XSettings {
    fn default() -> Self {
        Self {
            default_conversation_mode: ConversationDisplayMode::ThreadedTree,
            card_width_mode: CardWidthMode::Fixed,
            max_card_width: DEFAULT_CARD_MAX_WIDTH,
            blur_sensitive_media: true,
            enforce_rate_limits: true,
        }
    }
}
