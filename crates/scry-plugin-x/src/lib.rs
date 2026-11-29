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

pub use self::core::{
    X_COMPOSER_PANEL_KEY, X_PLUGIN_ID, XComposerLane, XComposerState, XCore, XMessage, XPlugin,
    XTabState,
};
pub use self::model::cookie_store::{XCookieStore, x_cookie_domain_specs};
pub use self::model::draft::{
    DraftValidationError, LONG_FORM_POST_CHAR_LIMIT, STANDARD_POST_CHAR_LIMIT,
    TWITTER_URL_WEIGHTED_LEN, WeightedTextMetrics, XDraft, XDraftAttachment, XDraftTarget,
    compute_weighted_post_length, validate_draft_attachments, validate_draft_for_submission,
};
pub use self::model::filter::{XFilterAction, XFilterKind, XFilterRule, evaluate_filter_rules};
pub use self::model::post::{
    ConversationDisplayMode, ConversationReplyCursor, ConversationThreadData, XAuthor, XEntityUrl,
    XMediaAttachment, XMediaKind, XPoll, XPollOption, XPost, XStreamItem, XSubKey, XTextToken,
    tokenize_x_text_spans, unwrap_tco_urls,
};
pub use self::model::route::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute,
};
pub use self::model::settings::{XExternalPlaybackMode, XSettings};
pub use self::model::store::{CachedThreadRecord, RetentionPolicy, XStore, XStoreStats};
pub use self::model::timeline::{
    TimelineData, TimelinePage, TrendLocation, TrendsFetchOutcome, UserProfileFetchOutcome,
    XTrendItem, XUserProfile, filter_trend_locations, resolve_trend_location,
};
