//! Preliminary read-only Reddit (`reddit.com` / `redd.it`) plugin for `scry`.
//!
//! Architecture:
//! - [`RedditCore`]: toolkit-independent [`scry_runtime::PluginCore`] owning `RedditRoute` parsing,
//!   public `.json?raw_json=1` + `SharedCookieStore` fetching via `scry-runtime::http`, two-tier
//!   SQLite `RedditStore` (`RollingCache` + `ThreadArchive`), `RedditCommentTree`, `FeedItem`
//!   projections, and 4 declarative settings sections.
//! - `iced_view::RedditIcedView` (feature `iced`) & `egui_view::RedditEguiView` (feature `egui`):
//!   parity `PluginView<RedditCore>` frontends built on `UniversalCard`, `CardMediaGrid`,
//!   `VirtualStream`, and `AuthRecoveryBanner`.

pub mod client;
pub mod core;
pub mod model;
pub mod store;

#[cfg(feature = "iced")]
pub mod iced_view;

#[cfg(feature = "egui")]
pub mod egui_view;

pub use client::{DEFAULT_REDDIT_BASE_URL, RedditClient, RedditClientError, reddit_cookie_domain_specs};
pub use core::{REDDIT_PLUGIN_ID, RedditCore, RedditMessage, RedditTabSession};
pub use core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditFooterPill, RedditHeaderItem, RedditLinkTarget,
    RedditMediaGrid, RedditMediaTile, RedditQuoteCard, parse_reddit_markdown, project_comment_card,
    project_more_stub_card, project_submission_card,
};
pub use model::{
    RedditComment, RedditCommentNode, RedditCommentSort, RedditCommentTree, RedditCrosspost,
    RedditFilterAction, RedditFilterRule, RedditGalleryItem, RedditInlineMedia, RedditListingPage,
    RedditListingSort, RedditMediaKind, RedditMoreStub, RedditRoute, RedditSearchSort,
    RedditSettings, RedditSubmission, RedditThreadViewMode, RedditTimeRange, RedditUserTab,
    is_gif_url, resolve_giphy_urls,
};
pub use store::{
    CachedListingRecord, CachedThreadRecord, RedditStore, RedditStoreStats, SavedThreadFlags,
};

/// Canonical multi-toolkit plugin type alias matching `XPlugin` and `NotesPlugin`.
pub type RedditPlugin = RedditCore;
