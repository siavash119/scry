use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeTimelineMode {
    #[default]
    Following,
    ForYou,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserProfileTab {
    #[default]
    Posts,
    Replies,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchTab {
    #[default]
    Top,
    Latest,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExploreCategory {
    ForYou,
    Trending,
    News,
    Sports,
    Entertainment,
}

impl ExploreCategory {
    pub const ALL: [Self; 5] = [
        Self::ForYou,
        Self::Trending,
        Self::News,
        Self::Sports,
        Self::Entertainment,
    ];

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "for-you" | "for_you" | "foryou" => Some(Self::ForYou),
            "trending" => Some(Self::Trending),
            "news" | "news_unified" => Some(Self::News),
            "sports" | "sports_unified" => Some(Self::Sports),
            "entertainment" | "entertainment_unified" => Some(Self::Entertainment),
            _ => None,
        }
    }

    pub const fn canonical_slug(self) -> &'static str {
        match self {
            Self::ForYou => "for-you",
            Self::Trending => "trending",
            Self::News => "news",
            Self::Sports => "sports",
            Self::Entertainment => "entertainment",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ForYou => "For You",
            Self::Trending => "Trending",
            Self::News => "News",
            Self::Sports => "Sports",
            Self::Entertainment => "Entertainment",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum XRoute {
    HomeTimeline {
        mode: HomeTimelineMode,
    },
    ConversationThread {
        status_id: u64,
        author_hint: Option<String>,
    },
    UserProfile {
        handle: String,
        tab: UserProfileTab,
    },
    Search {
        query: String,
        tab: SearchTab,
    },
    Bookmarks,
    List {
        list_id: u64,
    },
    Trends {
        woeid: u32,
        explore_tab: Option<ExploreCategory>,
    },
}

impl XRoute {
    /// Returns `true` for listing/feed routes that support toggling between [`scry_core::ListingViewMode::Stream`]
    /// and [`scry_core::ListingViewMode::Catalog`].
    pub const fn supports_catalog_view(&self) -> bool {
        matches!(
            self,
            Self::HomeTimeline { .. }
                | Self::UserProfile { .. }
                | Self::Search { .. }
                | Self::Bookmarks
                | Self::List { .. }
        )
    }
}

const CLAIMED_HOSTS: &[&str] = &[
    "x.com",
    "www.x.com",
    "mobile.x.com",
    "twitter.com",
    "www.twitter.com",
    "mobile.twitter.com",
    "fxtwitter.com",
    "www.fxtwitter.com",
    "vxtwitter.com",
    "www.vxtwitter.com",
    "fixupx.com",
    "www.fixupx.com",
];

const RESERVED_ROOT_SEGMENTS: &[&str] = &[
    "i",
    "intent",
    "compose",
    "messages",
    "notifications",
    "settings",
    "login",
    "logout",
    "signup",
    "tos",
    "privacy",
    "about",
    "jobs",
    "share",
    "account",
    "home",
    "search",
    "explore",
    "hashtag",
    "bookmarks",
];

fn is_claimed_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    CLAIMED_HOSTS.contains(&lower.as_str())
}

fn is_valid_x_handle(raw: &str) -> bool {
    let h = raw.strip_prefix('@').unwrap_or(raw);
    if h.is_empty() || h.len() > 15 {
        return false;
    }
    let lower = h.to_ascii_lowercase();
    if RESERVED_ROOT_SEGMENTS.contains(&lower.as_str()) {
        return false;
    }
    h.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                let hi = char::from_digit(u32::from(b >> 4), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase();
                let lo = char::from_digit(u32::from(b & 0x0F), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase();
                out.push('%');
                out.push(hi);
                out.push(lo);
            }
        }
    }
    out
}

pub fn percent_decode_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

impl XRoute {
    pub fn url_has_explicit_woeid(input: &str) -> bool {
        let trimmed = input.trim();
        if trimmed.contains("woeid=") {
            return true;
        }
        if let Some(rest) = trimmed.strip_prefix("x://") {
            let clean = rest.trim_start_matches('/');
            if let Some(after_trends) = clean.strip_prefix("trends/") {
                let seg = after_trends.split(['/', '?']).next().unwrap_or("");
                if seg.parse::<u32>().is_ok() {
                    return true;
                }
            }
        }
        false
    }

    pub fn parse_claimed_url_with_web_origin(input: &str, web_origin: &str) -> Option<Self> {
        if let Some(route) = Self::parse_claimed_url(input) {
            return Some(route);
        }
        let web_base = web_origin.trim().trim_end_matches('/');
        if !web_base.is_empty()
            && let Some(rest) = input.trim().strip_prefix(web_base)
        {
            let rewritten = format!("https://x.com/{}", rest.trim_start_matches('/'));
            return Self::parse_claimed_url(&rewritten);
        }
        None
    }

    pub fn parse_claimed_url(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }

        if let Some(rest) = trimmed.strip_prefix("x://") {
            return Self::parse_internal_scheme(rest);
        }

        let normalized_url_str = if trimmed.starts_with("https://") || trimmed.starts_with("http://")
        {
            trimmed.to_string()
        } else {
            let host_candidate = trimmed
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if is_claimed_host(&host_candidate) {
                format!("https://{trimmed}")
            } else {
                return None;
            }
        };

        let parsed = Url::parse(&normalized_url_str).ok()?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        let host = parsed.host_str()?;
        if !is_claimed_host(host) {
            return None;
        }

        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|it| it.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();

        if segments.is_empty() {
            return Some(Self::HomeTimeline {
                mode: HomeTimelineMode::Following,
            });
        }

        let s0_lower = segments[0].to_ascii_lowercase();
        match s0_lower.as_str() {
            "home" => {
                let mut mode = HomeTimelineMode::Following;
                for (k, v) in parsed.query_pairs() {
                    if k == "f" && (v == "for_you" || v == "foryou") {
                        mode = HomeTimelineMode::ForYou;
                    }
                }
                Some(Self::HomeTimeline { mode })
            }
            "bookmarks" => Some(Self::Bookmarks),
            "search" => {
                let mut query = String::new();
                let mut tab = SearchTab::Top;
                for (k, v) in parsed.query_pairs() {
                    if k == "q" {
                        query = v.into_owned();
                    } else if k == "f" {
                        match v.to_ascii_lowercase().as_str() {
                            "live" | "latest" => tab = SearchTab::Latest,
                            "media" | "image" | "video" => tab = SearchTab::Media,
                            _ => tab = SearchTab::Top,
                        }
                    }
                }
                let q_trimmed = query.trim().to_string();
                if q_trimmed.is_empty() {
                    Some(Self::Trends {
                        woeid: 1,
                        explore_tab: None,
                    })
                } else {
                    Some(Self::Search {
                        query: q_trimmed,
                        tab,
                    })
                }
            }
            "hashtag" => {
                let tag = segments.get(1)?.trim();
                if tag.is_empty() {
                    return None;
                }
                let mut tab = SearchTab::Top;
                for (k, v) in parsed.query_pairs() {
                    if k == "f" && v.eq_ignore_ascii_case("live") {
                        tab = SearchTab::Latest;
                    }
                }
                Some(Self::Search {
                    query: format!("#{tag}"),
                    tab,
                })
            }
            "explore" => {
                let mut woeid = 1u32;
                for (k, v) in parsed.query_pairs() {
                    if k == "woeid"
                        && let Ok(parsed_w) = v.parse::<u32>()
                        && parsed_w > 0
                    {
                        woeid = parsed_w;
                    }
                }
                let explore_tab = if segments.len() >= 3 && segments[1].eq_ignore_ascii_case("tabs")
                {
                    ExploreCategory::from_slug(segments[2])
                } else if segments.len() >= 2 {
                    ExploreCategory::from_slug(segments[1])
                } else {
                    None
                };
                Some(Self::Trends { woeid, explore_tab })
            }
            "i" => {
                let s1 = segments.get(1)?.to_ascii_lowercase();
                match s1.as_str() {
                    "bookmarks" => Some(Self::Bookmarks),
                    "trends" => {
                        let mut woeid = 1u32;
                        for (k, v) in parsed.query_pairs() {
                            if k == "woeid"
                                && let Ok(parsed_w) = v.parse::<u32>()
                                && parsed_w > 0
                            {
                                woeid = parsed_w;
                            }
                        }
                        Some(Self::Trends {
                            woeid,
                            explore_tab: None,
                        })
                    }
                    "lists" => {
                        let list_id = segments.get(2)?.parse::<u64>().ok()?;
                        Some(Self::List { list_id })
                    }
                    "status" | "statuses" => {
                        let status_id = segments.get(2)?.parse::<u64>().ok()?;
                        Some(Self::ConversationThread {
                            status_id,
                            author_hint: None,
                        })
                    }
                    "web"
                        if segments
                            .get(2)
                            .is_some_and(|s| s.eq_ignore_ascii_case("status")) =>
                    {
                        let status_id = segments.get(3)?.parse::<u64>().ok()?;
                        Some(Self::ConversationThread {
                            status_id,
                            author_hint: None,
                        })
                    }
                    _ => None,
                }
            }
            _ => {
                let handle = segments[0].strip_prefix('@').unwrap_or(segments[0]);
                if segments.len() >= 3
                    && (segments[1].eq_ignore_ascii_case("status")
                        || segments[1].eq_ignore_ascii_case("statuses"))
                {
                    let status_id = segments[2].parse::<u64>().ok()?;
                    let author_hint = is_valid_x_handle(handle).then(|| handle.to_string());
                    return Some(Self::ConversationThread {
                        status_id,
                        author_hint,
                    });
                }

                if !is_valid_x_handle(handle) {
                    return None;
                }
                let tab = match segments.get(1).map(|s| s.to_ascii_lowercase()).as_deref() {
                    None => UserProfileTab::Posts,
                    Some("with_replies") => UserProfileTab::Replies,
                    Some("media") => UserProfileTab::Media,
                    _ => return None,
                };
                Some(Self::UserProfile {
                    handle: handle.to_string(),
                    tab,
                })
            }
        }
    }

    fn parse_internal_scheme(rest: &str) -> Option<Self> {
        let synthetic = format!("https://x.internal/{}", rest.trim_start_matches('/'));
        let parsed = Url::parse(&synthetic).ok()?;
        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|it| it.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        let head = segments.first().copied().unwrap_or("home");
        match head.to_ascii_lowercase().as_str() {
            "bookmarks" => Some(Self::Bookmarks),
            "home" => Some(Self::HomeTimeline {
                mode: HomeTimelineMode::Following,
            }),
            "trends" => {
                let mut woeid = segments
                    .get(1)
                    .and_then(|s| s.parse::<u32>().ok())
                    .filter(|&w| w > 0)
                    .unwrap_or(1);
                for (k, v) in parsed.query_pairs() {
                    if k == "woeid"
                        && let Ok(w) = v.parse::<u32>()
                        && w > 0
                    {
                        woeid = w;
                    }
                }
                Some(Self::Trends {
                    woeid,
                    explore_tab: None,
                })
            }
            "search" => {
                let mut q = String::new();
                for (k, v) in parsed.query_pairs() {
                    if k == "q" {
                        q = v.into_owned();
                    }
                }
                if q.trim().is_empty() {
                    None
                } else {
                    Some(Self::Search {
                        query: q.trim().to_string(),
                        tab: SearchTab::Top,
                    })
                }
            }
            _ => None,
        }
    }

    pub fn canonical_url(&self) -> String {
        match self {
            Self::HomeTimeline {
                mode: HomeTimelineMode::Following,
            } => "https://x.com/home".to_string(),
            Self::HomeTimeline {
                mode: HomeTimelineMode::ForYou,
            } => "https://x.com/home?f=for_you".to_string(),
            Self::ConversationThread {
                status_id,
                author_hint: Some(handle),
            } => format!("https://x.com/{handle}/status/{status_id}"),
            Self::ConversationThread {
                status_id,
                author_hint: None,
            } => format!("https://x.com/i/status/{status_id}"),
            Self::UserProfile {
                handle,
                tab: UserProfileTab::Posts,
            } => format!("https://x.com/{handle}"),
            Self::UserProfile {
                handle,
                tab: UserProfileTab::Replies,
            } => format!("https://x.com/{handle}/with_replies"),
            Self::UserProfile {
                handle,
                tab: UserProfileTab::Media,
            } => format!("https://x.com/{handle}/media"),
            Self::Search { query, tab } => {
                let q = encode_query_component(query);
                match tab {
                    SearchTab::Top => format!("https://x.com/search?q={q}"),
                    SearchTab::Latest => format!("https://x.com/search?q={q}&f=live"),
                    SearchTab::Media => format!("https://x.com/search?q={q}&f=media"),
                }
            }
            Self::Bookmarks => "https://x.com/i/bookmarks".to_string(),
            Self::List { list_id } => format!("https://x.com/i/lists/{list_id}"),
            Self::Trends { woeid, explore_tab } => {
                let slug = explore_tab
                    .map(ExploreCategory::canonical_slug)
                    .unwrap_or("trending");
                if *woeid == 1 || explore_tab.is_some() {
                    format!("https://x.com/explore/tabs/{slug}")
                } else {
                    format!("https://x.com/explore/tabs/{slug}?woeid={woeid}")
                }
            }
        }
    }

    pub fn default_title(&self) -> String {
        match self {
            Self::HomeTimeline {
                mode: HomeTimelineMode::Following,
            } => "Home (Following)".to_string(),
            Self::HomeTimeline {
                mode: HomeTimelineMode::ForYou,
            } => "Home (For You)".to_string(),
            Self::ConversationThread {
                status_id,
                author_hint: Some(handle),
            } => format!("@{handle} #{status_id}"),
            Self::ConversationThread {
                status_id,
                author_hint: None,
            } => format!("Post #{status_id}"),
            Self::UserProfile {
                handle,
                tab: UserProfileTab::Posts,
            } => format!("@{handle}"),
            Self::UserProfile {
                handle,
                tab: UserProfileTab::Replies,
            } => format!("@{handle} (Replies)"),
            Self::UserProfile {
                handle,
                tab: UserProfileTab::Media,
            } => format!("@{handle} (Media)"),
            Self::Search { query, tab } => match tab {
                SearchTab::Top => format!("Search: {query}"),
                SearchTab::Latest => format!("Search (Latest): {query}"),
                SearchTab::Media => format!("Search (Media): {query}"),
            },
            Self::Bookmarks => "Bookmarks".to_string(),
            Self::List { list_id } => format!("List #{list_id}"),
            Self::Trends {
                woeid,
                explore_tab: Some(cat),
            } => {
                let _ = woeid;
                format!("Explore: {}", cat.label())
            }
            Self::Trends {
                woeid: 1,
                explore_tab: None,
            } => "Trends (Worldwide)".to_string(),
            Self::Trends {
                woeid,
                explore_tab: None,
            } => format!("Trends (WOEID {woeid})"),
        }
    }
}
