//! Domain models for `scry-plugin-hn`.

pub mod comment;
pub mod html;
pub mod route;
pub mod settings;
pub mod story;

pub use comment::{HnComment, HnCommentNode, HnCommentTree, HnFlatCommentRow};
pub use html::{hn_html_to_plain_text, parse_hn_html};
pub use route::{HnFeedKind, HnRoute, HnSearchSort, HnThreadSort};
pub use settings::{
    DEFAULT_HN_MAX_CARD_WIDTH_PX, DEFAULT_HN_USER_AGENT, DEFAULT_MAX_COMMENT_INDENT_DEPTH,
    HnFilterAction, HnFilterRule, HnSettings, HnThreadViewMode, format_hn_filter_rules_text,
    parse_hn_filter_rules_text,
};
pub use story::{HnListingPage, HnStory, HnUserProfile, extract_domain_from_url};
