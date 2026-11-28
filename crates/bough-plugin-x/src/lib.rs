//! Personal-session X (`x.com`) browsing, location trends, publishing, and two-tier archiver
//! plugin for Bough (`bough-plugin-x`).

pub mod cli;
pub mod client;
pub mod core;
pub mod model;

#[cfg(feature = "iced")]
pub mod iced_view;
#[cfg(feature = "iced")]
pub use self::iced_view::XIcedView;

#[cfg(feature = "egui")]
pub mod egui_view;
#[cfg(feature = "egui")]
pub use self::egui_view::XEguiView;

pub use self::core::{X_PLUGIN_ID, XCore, XMessage, XPlugin, XTabState};
pub use self::model::cookie_store::{XCookieStore, x_cookie_domain_specs};
pub use self::model::post::{
    ConversationDisplayMode, ConversationReplyCursor, ConversationThreadData, XAuthor, XEntityUrl,
    XMediaAttachment, XMediaKind, XPoll, XPollOption, XPost, XStreamItem, XSubKey, unwrap_tco_urls,
};
pub use self::model::route::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute,
};
pub use self::model::settings::XSettings;
pub use self::model::timeline::{
    TimelineData, TimelinePage, TrendLocation, TrendsFetchOutcome, UserProfileFetchOutcome,
    XTrendItem, XUserProfile, filter_trend_locations, resolve_trend_location,
};
