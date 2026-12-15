//! Typed Hacker News route parser and canonical URL formatter (`HnRoute`).

use serde::{Deserialize, Serialize};
use url::Url;

/// Ranked Hacker News feed categories backed by Firebase `v0/*stories.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HnFeedKind {
    #[default]
    Top,
    New,
    Best,
    Ask,
    Show,
    Jobs,
}

impl HnFeedKind {
    pub const ALL: [Self; 6] = [
        Self::Top,
        Self::New,
        Self::Best,
        Self::Ask,
        Self::Show,
        Self::Jobs,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::New => "new",
            Self::Best => "best",
            Self::Ask => "ask",
            Self::Show => "show",
            Self::Jobs => "jobs",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::New => "New",
            Self::Best => "Best",
            Self::Ask => "Ask HN",
            Self::Show => "Show HN",
            Self::Jobs => "Jobs",
        }
    }

    pub const fn firebase_endpoint(self) -> &'static str {
        match self {
            Self::Top => "topstories.json",
            Self::New => "newstories.json",
            Self::Best => "beststories.json",
            Self::Ask => "askstories.json",
            Self::Show => "showstories.json",
            Self::Jobs => "jobstories.json",
        }
    }

    pub const fn web_path(self) -> &'static str {
        match self {
            Self::Top => "news",
            Self::New => "newest",
            Self::Best => "best",
            Self::Ask => "ask",
            Self::Show => "show",
            Self::Jobs => "jobs",
        }
    }

    pub fn from_path_segment(seg: &str) -> Option<Self> {
        match seg.trim().to_ascii_lowercase().as_str() {
            "" | "news" | "top" | "front" | "topstories" => Some(Self::Top),
            "newest" | "new" | "newstories" => Some(Self::New),
            "best" | "beststories" => Some(Self::Best),
            "ask" | "askstories" | "askhn" => Some(Self::Ask),
            "show" | "showstories" | "showhn" => Some(Self::Show),
            "jobs" | "job" | "jobstories" => Some(Self::Jobs),
            _ => None,
        }
    }
}

/// Sort order for HN comment threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HnThreadSort {
    #[default]
    HnOrder,
    Oldest,
    Newest,
}

impl HnThreadSort {
    pub const ALL: [Self; 3] = [Self::HnOrder, Self::Oldest, Self::Newest];

    pub const fn label(self) -> &'static str {
        match self {
            Self::HnOrder => "HN Order",
            Self::Oldest => "Oldest",
            Self::Newest => "Newest",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::HnOrder => "hn_order",
            Self::Oldest => "oldest",
            Self::Newest => "newest",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::HnOrder => Self::Oldest,
            Self::Oldest => Self::Newest,
            Self::Newest => Self::HnOrder,
        }
    }
}

/// Sort order for Algolia HN search queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HnSearchSort {
    #[default]
    Relevance,
    Date,
}

impl HnSearchSort {
    pub const ALL: [Self; 2] = [Self::Relevance, Self::Date];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Relevance",
            Self::Date => "Date",
        }
    }

    pub const fn algolia_endpoint(self) -> &'static str {
        match self {
            Self::Relevance => "search",
            Self::Date => "search_by_date",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Relevance => Self::Date,
            Self::Date => Self::Relevance,
        }
    }
}

/// Typed Hacker News destination claimed by `HnPlugin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HnRoute {
    /// Ranked Hacker News feed (`/`, `/news`, `/newest`, `/best`, `/ask`, `/show`, `/jobs`).
    Feed { kind: HnFeedKind },
    /// Discussion thread for a Hacker News item (`/item?id=<N>`).
    Item { id: u64 },
    /// Hacker News user profile (`/user?id=<handle>`).
    User { handle: String },
    /// Algolia Hacker News search (`hn:search/<query>` or `https://hn.algolia.com/?q=...`).
    Search { query: String, sort: HnSearchSort },
}

impl HnRoute {
    /// Parses a Hacker News URL or `hn:` shorthand into a typed [`HnRoute`].
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        // Direct `hn:` short-protocol forms (also handled after shell expansion, but we accept raw too).
        if let Some(rest) = trimmed
            .strip_prefix("hn:")
            .or_else(|| trimmed.strip_prefix("HN:"))
        {
            return Self::parse_shorthand(rest);
        }

        let candidate = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else if trimmed.starts_with("news.ycombinator.com")
            || trimmed.starts_with("hn.algolia.com")
        {
            format!("https://{trimmed}")
        } else {
            return None;
        };

        let url = Url::parse(&candidate).ok()?;
        let host = url.host_str()?.to_ascii_lowercase();

        if host == "hn.algolia.com" {
            let mut query_text = String::new();
            let mut sort = HnSearchSort::Relevance;
            for (k, v) in url.query_pairs() {
                match k.as_ref() {
                    "q" | "query" => query_text = v.into_owned(),
                    "sort" if v.eq_ignore_ascii_case("byDate") || v.eq_ignore_ascii_case("date") => {
                        sort = HnSearchSort::Date;
                    }
                    _ => {}
                }
            }
            if query_text.trim().is_empty() {
                return Some(Self::Feed {
                    kind: HnFeedKind::Top,
                });
            }
            return Some(Self::Search {
                query: query_text.trim().to_string(),
                sort,
            });
        }

        if host != "news.ycombinator.com" && host != "www.news.ycombinator.com" {
            return None;
        }

        let path = url.path().trim_matches('/');

        // Handle shell-expanded `hn:` forms like `https://news.ycombinator.com/search/rust`
        // or `https://news.ycombinator.com/user/pg` or `https://news.ycombinator.com/42000001`.
        if let Some(rest) = path.strip_prefix("search/") {
            let decoded = urlencoding_decode(rest);
            let q = decoded.trim().to_string();
            if !q.is_empty() {
                let mut sort = HnSearchSort::Relevance;
                for (k, v) in url.query_pairs() {
                    if k == "sort"
                        && (v.eq_ignore_ascii_case("date") || v.eq_ignore_ascii_case("byDate"))
                    {
                        sort = HnSearchSort::Date;
                    }
                }
                return Some(Self::Search { query: q, sort });
            }
        }
        if let Some(rest) = path.strip_prefix("user/") {
            let handle = rest.trim_matches('/').to_string();
            if !handle.is_empty() {
                return Some(Self::User { handle });
            }
        }
        if !path.is_empty()
            && path.chars().all(|c| c.is_ascii_digit())
            && let Ok(id) = path.parse::<u64>()
        {
            return Some(Self::Item { id });
        }

        match path {
            "item" => {
                let id = url
                    .query_pairs()
                    .find(|(k, _)| k == "id")
                    .and_then(|(_, v)| v.trim().parse::<u64>().ok())?;
                Some(Self::Item { id })
            }
            "user" => {
                let handle = url
                    .query_pairs()
                    .find(|(k, _)| k == "id")
                    .map(|(_, v)| v.trim().to_string())
                    .filter(|s| !s.is_empty())?;
                Some(Self::User { handle })
            }
            "search" => {
                let mut q = String::new();
                let mut sort = HnSearchSort::Relevance;
                for (k, v) in url.query_pairs() {
                    if k == "q" || k == "query" {
                        q = v.trim().to_string();
                    } else if k == "sort"
                        && (v.eq_ignore_ascii_case("date") || v.eq_ignore_ascii_case("byDate"))
                    {
                        sort = HnSearchSort::Date;
                    }
                }
                if q.is_empty() {
                    Some(Self::Feed {
                        kind: HnFeedKind::Top,
                    })
                } else {
                    Some(Self::Search { query: q, sort })
                }
            }
            other => HnFeedKind::from_path_segment(other).map(|kind| Self::Feed { kind }),
        }
    }

    fn parse_shorthand(rest: &str) -> Option<Self> {
        let trimmed = rest.trim().trim_start_matches('/');
        if trimmed.is_empty() {
            return Some(Self::Feed {
                kind: HnFeedKind::Top,
            });
        }
        if let Ok(id) = trimmed.parse::<u64>() {
            return Some(Self::Item { id });
        }
        if let Some(handle) = trimmed.strip_prefix("user/") {
            let handle = handle.trim().trim_matches('/');
            if !handle.is_empty() {
                return Some(Self::User {
                    handle: handle.to_string(),
                });
            }
        }
        if let Some(q) = trimmed.strip_prefix("search/") {
            let q = q.trim();
            if !q.is_empty() {
                return Some(Self::Search {
                    query: q.to_string(),
                    sort: HnSearchSort::Relevance,
                });
            }
        }
        if let Some(item_rest) = trimmed.strip_prefix("item?id=")
            && let Ok(id) = item_rest.trim().parse::<u64>()
        {
            return Some(Self::Item { id });
        }
        if let Some(user_rest) = trimmed.strip_prefix("user?id=") {
            let handle = user_rest.trim();
            if !handle.is_empty() {
                return Some(Self::User {
                    handle: handle.to_string(),
                });
            }
        }
        HnFeedKind::from_path_segment(trimmed).map(|kind| Self::Feed { kind })
    }

    /// Canonical Hacker News web URL for this route.
    pub fn canonical_url(&self) -> String {
        match self {
            Self::Feed { kind } => match kind {
                HnFeedKind::Top => "https://news.ycombinator.com/".to_string(),
                other => format!("https://news.ycombinator.com/{}", other.web_path()),
            },
            Self::Item { id } => format!("https://news.ycombinator.com/item?id={id}"),
            Self::User { handle } => format!("https://news.ycombinator.com/user?id={handle}"),
            Self::Search { query, sort } => {
                let encoded = percent_encode_query(query);
                match sort {
                    HnSearchSort::Relevance => format!("https://hn.algolia.com/?q={encoded}"),
                    HnSearchSort::Date => {
                        format!("https://hn.algolia.com/?q={encoded}&sort=byDate")
                    }
                }
            }
        }
    }

    /// Short human-readable title for the tab bar before story title hydration.
    pub fn display_title(&self) -> String {
        match self {
            Self::Feed { kind } => format!("HN · {}", kind.label()),
            Self::Item { id } => format!("HN #{id}"),
            Self::User { handle } => format!("HN u/{handle}"),
            Self::Search { query, .. } => format!("HN Search: {query}"),
        }
    }

    /// Returns `true` if this route renders a story listing (Feed, User, or Search).
    pub fn is_listing(&self) -> bool {
        !matches!(self, Self::Item { .. })
    }

    /// Stable cache key for `HnStore` rolling cache lookups.
    pub fn cache_key(&self) -> String {
        match self {
            Self::Feed { kind } => format!("feed:{}", kind.slug()),
            Self::Item { id } => format!("item:{id}"),
            Self::User { handle } => format!("user:{}", handle.to_ascii_lowercase()),
            Self::Search { query, sort } => {
                format!(
                    "search:{}:{}",
                    sort.algolia_endpoint(),
                    query.to_ascii_lowercase()
                )
            }
        }
    }
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else if byte == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn urlencoding_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_canonical_and_shorthand_hn_routes() {
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/"),
            Some(HnRoute::Feed {
                kind: HnFeedKind::Top
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/newest"),
            Some(HnRoute::Feed {
                kind: HnFeedKind::New
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/best"),
            Some(HnRoute::Feed {
                kind: HnFeedKind::Best
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/ask"),
            Some(HnRoute::Feed {
                kind: HnFeedKind::Ask
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/show"),
            Some(HnRoute::Feed {
                kind: HnFeedKind::Show
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/jobs"),
            Some(HnRoute::Feed {
                kind: HnFeedKind::Jobs
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/item?id=42000123"),
            Some(HnRoute::Item { id: 42000123 })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/user?id=pg"),
            Some(HnRoute::User {
                handle: "pg".to_string()
            })
        );
        assert_eq!(
            HnRoute::parse("https://hn.algolia.com/?q=rust+async&sort=byDate"),
            Some(HnRoute::Search {
                query: "rust async".to_string(),
                sort: HnSearchSort::Date
            })
        );
        // Short protocols (raw & shell-expanded)
        assert_eq!(
            HnRoute::parse("hn:top"),
            Some(HnRoute::Feed {
                kind: HnFeedKind::Top
            })
        );
        assert_eq!(
            HnRoute::parse("hn:42000123"),
            Some(HnRoute::Item { id: 42000123 })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/42000123"),
            Some(HnRoute::Item { id: 42000123 })
        );
        assert_eq!(
            HnRoute::parse("hn:user/dang"),
            Some(HnRoute::User {
                handle: "dang".to_string()
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/user/dang"),
            Some(HnRoute::User {
                handle: "dang".to_string()
            })
        );
        assert_eq!(
            HnRoute::parse("hn:search/sqlite"),
            Some(HnRoute::Search {
                query: "sqlite".to_string(),
                sort: HnSearchSort::Relevance
            })
        );
        assert_eq!(
            HnRoute::parse("https://news.ycombinator.com/search/sqlite%20wal"),
            Some(HnRoute::Search {
                query: "sqlite wal".to_string(),
                sort: HnSearchSort::Relevance
            })
        );
        assert_eq!(HnRoute::parse("https://example.com/"), None);
    }
}
