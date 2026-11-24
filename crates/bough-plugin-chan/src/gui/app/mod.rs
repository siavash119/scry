pub mod message;
pub mod state;

pub use crate::core::{
    CHAN_PLUGIN_ID, ChanCore, ChanOutcome, ChanTopology, QUICK_REPLY_PANEL_KEY,
};
pub use crate::gui::components::chan_settings::{
    ChanSettingsState, ChanSettingsView, SettingsMessage,
};
pub use crate::gui::iced_view::{ChanIcedEvent, ChanIcedView, ChanViewMessage};
pub use message::Message;
pub use state::{ChanTabViewCache, ChanViewCaches, TabSession, is_post_visible, is_thread_visible};

/// Backwards-compatible alias for [`ChanCore`].
pub type ChanPlugin = ChanCore;
