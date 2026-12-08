//! Local-first RSS 2.0, Atom 1.0, and JSON Feed 1.1 reader, OPML manager, and two-tier SQLite
//! archiver plugin for `scry`.

pub mod client;
pub mod core;
#[cfg(feature = "egui")]
pub mod egui_view;
#[cfg(feature = "iced")]
pub mod iced_view;
pub mod model;
pub mod store;

pub use client::{RssClient, RssClientError, extract_first_img_src, html_to_plain_text, is_loopback_url, parse_feed_bytes};
pub use core::{RSS_PLUGIN_ID, RssCore, RssMessage, RssState, RssTabSession};
pub use core::agent_bridge::RssAgentOps;
pub use model::{
    DEFAULT_RSS_AUTO_REFRESH_MINUTES, DEFAULT_RSS_MAX_CARD_WIDTH_PX,
    DEFAULT_RSS_REQUEST_MIN_INTERVAL_MS, DEFAULT_RSS_USER_AGENT, FeedSubscription, OpmlOutline,
    RssEntry, RssFeed, RssRoute, RssSettings, compute_entry_key, discover_feed_urls, export_opml,
    parse_opml,
};
pub use store::{RssStore, RssStoreStats};

/// Canonical multi-toolkit plugin type alias matching `ChanPlugin`, `XPlugin`, `RedditPlugin`,
/// and `NotesPlugin`.
pub type RssPlugin = RssCore;
