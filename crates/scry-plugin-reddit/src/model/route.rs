//! Typed [`RedditRoute`] parsing and formatting for `reddit.com` (`www`, `old`, `np`, `m`),
//! `redd.it/<id>` short links, and address-bar shorthand (`r/rust`, `r/rust+programming`, `u/spez`).

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedditListingSort {
    #[default]
    Hot,
    New,
    Top,
    Rising,
}

impl RedditListingSort {
    pub const ALL: [Self; 4] = [Self::Hot, Self::New, Self::Top, Self::Rising];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Hot => "hot",
            Self::New => "new",
            Self::Top => "top",
            Self::Rising => "rising",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hot => "Hot",
            Self::New => "New",
            Self::Top => "Top",
            Self::Rising => "Rising",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hot" | "best" => Some(Self::Hot),
            "new" => Some(Self::New),
            "top" => Some(Self::Top),
            "rising" => Some(Self::Rising),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedditTimeRange {
    Hour,
    #[default]
    Day,
    Week,
    Month,
    Year,
    All,
}

impl RedditTimeRange {
    pub const ALL: [Self; 6] = [
        Self::Hour,
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Year,
        Self::All,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
            Self::All => "all",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hour => "Hour",
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
            Self::All => "All",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hour" => Some(Self::Hour),
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedditCommentSort {
    #[default]
    Best,
    Top,
    New,
    Controversial,
    Old,
    Qa,
}

impl RedditCommentSort {
    pub const ALL: [Self; 6] = [
        Self::Best,
        Self::Top,
        Self::New,
        Self::Controversial,
        Self::Old,
        Self::Qa,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Best => "confidence",
            Self::Top => "top",
            Self::New => "new",
            Self::Controversial => "controversial",
            Self::Old => "old",
            Self::Qa => "qa",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Best => "Best",
            Self::Top => "Top",
            Self::New => "New",
            Self::Controversial => "Controversial",
            Self::Old => "Old",
            Self::Qa => "Q&A",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "best" | "confidence" => Some(Self::Best),
            "top" => Some(Self::Top),
            "new" => Some(Self::New),
            "controversial" => Some(Self::Controversial),
            "old" => Some(Self::Old),
            "qa" => Some(Self::Qa),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedditUserTab {
    #[default]
    Overview,
    Submitted,
    Comments,
}

impl RedditUserTab {
    pub const ALL: [Self; 3] = [Self::Overview, Self::Submitted, Self::Comments];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Submitted => "submitted",
            Self::Comments => "comments",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Submitted => "Submissions",
            Self::Comments => "Comments",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "overview" => Some(Self::Overview),
            "submitted" | "posts" => Some(Self::Submitted),
            "comments" => Some(Self::Comments),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedditSearchSort {
    #[default]
    Relevance,
    Hot,
    Top,
    New,
    Comments,
}

impl RedditSearchSort {
    pub const ALL: [Self; 5] = [
        Self::Relevance,
        Self::Hot,
        Self::Top,
        Self::New,
        Self::Comments,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Hot => "hot",
            Self::Top => "top",
            Self::New => "new",
            Self::Comments => "comments",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Relevance",
            Self::Hot => "Hot",
            Self::Top => "Top",
            Self::New => "New",
            Self::Comments => "Comments",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "relevance" => Some(Self::Relevance),
            "hot" => Some(Self::Hot),
            "top" => Some(Self::Top),
            "new" => Some(Self::New),
            "comments" => Some(Self::Comments),
            _ => None,
        }
    }
}

/// Typed Reddit destination claimed by [`crate::RedditPlugin`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RedditRoute {
    Subreddit {
        subreddit: String,
        #[serde(default)]
        sort: RedditListingSort,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<RedditTimeRange>,
    },
    Thread {
        subreddit: String,
        submission_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slug: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comment_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort: Option<RedditCommentSort>,
    },
    User {
        username: String,
        #[serde(default)]
        tab: RedditUserTab,
        #[serde(default)]
        sort: RedditListingSort,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<RedditTimeRange>,
    },
    Search {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subreddit: Option<String>,
        #[serde(default)]
        sort: RedditSearchSort,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<RedditTimeRange>,
    },
}

impl RedditRoute {
    /// Returns `true` for listing routes that support toggling between
    /// [`scry_core::ListingViewMode::Stream`] and [`scry_core::ListingViewMode::Catalog`].
    pub const fn supports_catalog_view(&self) -> bool {
        matches!(
            self,
            Self::Subreddit { .. } | Self::User { .. } | Self::Search { .. }
        )
    }
}

fn is_valid_reddit_ident(s: &str, allow_plus: bool) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric() || c == '_' || c == '-' || (allow_plus && c == '+')
        })
}

fn is_reddit_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "reddit.com"
            | "www.reddit.com"
            | "old.reddit.com"
            | "new.reddit.com"
            | "np.reddit.com"
            | "m.reddit.com"
            | "sh.reddit.com"
    )
}

impl RedditRoute {
    /// Parses a Reddit URL (`reddit.com`, `redd.it`) or address-bar shorthand (`r/rust`,
    /// `/r/rust+programming`, `u/spez`, `/u/spez`).
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        // Shorthand: r/<sub>[/sort] or /r/<sub>[/sort]
        if let Some(rest) = trimmed
            .strip_prefix("/r/")
            .or_else(|| trimmed.strip_prefix("r/"))
        {
            let synthetic = format!("https://www.reddit.com/r/{rest}");
            return Self::parse_http_url(&synthetic);
        }

        // Shorthand: u/<name> or /u/<name> or user/<name>
        if let Some(rest) = trimmed
            .strip_prefix("/u/")
            .or_else(|| trimmed.strip_prefix("u/"))
            .or_else(|| trimmed.strip_prefix("/user/"))
            .or_else(|| trimmed.strip_prefix("user/"))
        {
            let synthetic = format!("https://www.reddit.com/user/{rest}");
            return Self::parse_http_url(&synthetic);
        }

        // Scheme-less reddit.com / redd.it input
        let candidate = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else {
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("reddit.com")
                || lower.starts_with("www.reddit.com")
                || lower.starts_with("old.reddit.com")
                || lower.starts_with("sh.reddit.com")
                || lower.starts_with("new.reddit.com")
                || lower.starts_with("np.reddit.com")
                || lower.starts_with("m.reddit.com")
                || lower.starts_with("redd.it/")
            {
                format!("https://{trimmed}")
            } else {
                return None;
            }
        };

        Self::parse_http_url(&candidate)
    }

    fn parse_http_url(input: &str) -> Option<Self> {
        let url = Url::parse(input).ok()?;
        let host = url.host_str()?.to_ascii_lowercase();

        // Short links: https://redd.it/<submission_id>
        if host == "redd.it" {
            let segs: Vec<&str> = url
                .path_segments()
                .map(|s| s.filter(|p| !p.is_empty()).collect())
                .unwrap_or_default();
            let id = segs.first().copied()?;
            if !is_valid_reddit_ident(id, false) {
                return None;
            }
            return Some(Self::Thread {
                subreddit: "all".to_string(),
                submission_id: id.to_string(),
                slug: None,
                comment_id: None,
                sort: None,
            });
        }

        if !is_reddit_host(&host) {
            return None;
        }

        let segs: Vec<&str> = url
            .path_segments()
            .map(|s| s.filter(|p| !p.is_empty()).collect())
            .unwrap_or_default();

        let query_param = |key: &str| -> Option<String> {
            url.query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.into_owned())
        };
        let time = query_param("t").and_then(|v| RedditTimeRange::from_slug(&v));

        if segs.is_empty() {
            return Some(Self::Subreddit {
                subreddit: "popular".to_string(),
                sort: RedditListingSort::Hot,
                time: None,
            });
        }

        match segs[0].to_ascii_lowercase().as_str() {
            "r" => {
                let sub = segs.get(1).copied()?;
                if !is_valid_reddit_ident(sub, true) {
                    return None;
                }
                match segs.get(2).map(|s| s.to_ascii_lowercase()).as_deref() {
                    Some("comments") => {
                        let submission_id = segs.get(3).copied()?;
                        if !is_valid_reddit_ident(submission_id, false) {
                            return None;
                        }
                        let slug = segs
                            .get(4)
                            .copied()
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        let comment_id = segs
                            .get(5)
                            .copied()
                            .filter(|s| is_valid_reddit_ident(s, false))
                            .map(str::to_string);
                        let sort =
                            query_param("sort").and_then(|v| RedditCommentSort::from_slug(&v));
                        Some(Self::Thread {
                            subreddit: sub.to_string(),
                            submission_id: submission_id.to_string(),
                            slug,
                            comment_id,
                            sort,
                        })
                    }
                    Some("search") => {
                        let q = query_param("q").unwrap_or_default();
                        let sort = query_param("sort")
                            .and_then(|v| RedditSearchSort::from_slug(&v))
                            .unwrap_or_default();
                        Some(Self::Search {
                            query: q,
                            subreddit: Some(sub.to_string()),
                            sort,
                            time,
                        })
                    }
                    Some(sort_raw) => {
                        let sort = RedditListingSort::from_slug(sort_raw).unwrap_or_default();
                        Some(Self::Subreddit {
                            subreddit: sub.to_string(),
                            sort,
                            time,
                        })
                    }
                    None => Some(Self::Subreddit {
                        subreddit: sub.to_string(),
                        sort: RedditListingSort::Hot,
                        time,
                    }),
                }
            }
            "u" | "user" => {
                let username = segs.get(1).copied()?;
                if !is_valid_reddit_ident(username, false) {
                    return None;
                }
                let tab = segs
                    .get(2)
                    .and_then(|s| RedditUserTab::from_slug(s))
                    .unwrap_or_default();
                let sort = query_param("sort")
                    .and_then(|v| RedditListingSort::from_slug(&v))
                    .unwrap_or_default();
                Some(Self::User {
                    username: username.to_string(),
                    tab,
                    sort,
                    time,
                })
            }
            "comments" => {
                let submission_id = segs.get(1).copied()?;
                if !is_valid_reddit_ident(submission_id, false) {
                    return None;
                }
                let sort = query_param("sort").and_then(|v| RedditCommentSort::from_slug(&v));
                Some(Self::Thread {
                    subreddit: "all".to_string(),
                    submission_id: submission_id.to_string(),
                    slug: segs.get(2).copied().map(str::to_string),
                    comment_id: segs.get(3).copied().map(str::to_string),
                    sort,
                })
            }
            "search" => {
                let q = query_param("q").unwrap_or_default();
                let sort = query_param("sort")
                    .and_then(|v| RedditSearchSort::from_slug(&v))
                    .unwrap_or_default();
                Some(Self::Search {
                    query: q,
                    subreddit: None,
                    sort,
                    time,
                })
            }
            other => RedditListingSort::from_slug(other).map(|sort| Self::Subreddit {
                subreddit: "popular".to_string(),
                sort,
                time,
            }),
        }
    }

    /// Canonical browser URL for the address bar and external opening.
    pub fn canonical_url(&self) -> String {
        match self {
            Self::Subreddit {
                subreddit,
                sort,
                time,
            } => {
                let mut url = format!("https://www.reddit.com/r/{subreddit}/{}", sort.slug());
                if *sort == RedditListingSort::Top
                    && let Some(t) = time
                {
                    url.push_str(&format!("?t={}", t.slug()));
                }
                url
            }
            Self::Thread {
                subreddit,
                submission_id,
                slug,
                comment_id,
                sort,
            } => {
                let mut url = format!("https://www.reddit.com/r/{subreddit}/comments/{submission_id}");
                if let Some(s) = slug {
                    url.push('/');
                    url.push_str(s);
                }
                if let Some(cid) = comment_id {
                    if slug.is_none() {
                        url.push_str("/_");
                    }
                    url.push('/');
                    url.push_str(cid);
                }
                if let Some(s) = sort {
                    url.push_str(&format!("?sort={}", s.slug()));
                }
                url
            }
            Self::User {
                username,
                tab,
                sort,
                time,
            } => {
                let mut url = format!(
                    "https://www.reddit.com/user/{username}/{}?sort={}",
                    tab.slug(),
                    sort.slug()
                );
                if *sort == RedditListingSort::Top
                    && let Some(t) = time
                {
                    url.push_str(&format!("&t={}", t.slug()));
                }
                url
            }
            Self::Search {
                query,
                subreddit,
                sort,
                time,
            } => {
                let encoded_q: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
                let base = if let Some(sub) = subreddit {
                    format!(
                        "https://www.reddit.com/r/{sub}/search?q={encoded_q}&restrict_sr=1&sort={}",
                        sort.slug()
                    )
                } else {
                    format!(
                        "https://www.reddit.com/search?q={encoded_q}&sort={}",
                        sort.slug()
                    )
                };
                if let Some(t) = time {
                    format!("{base}&t={}", t.slug())
                } else {
                    base
                }
            }
        }
    }

    /// Stable cache key for SQLite storage.
    pub fn cache_key(&self) -> String {
        match self {
            Self::Subreddit {
                subreddit,
                sort,
                time,
            } => format!(
                "sub:{}:{}:{}",
                subreddit.to_ascii_lowercase(),
                sort.slug(),
                time.map(RedditTimeRange::slug).unwrap_or("")
            ),
            Self::Thread {
                submission_id,
                comment_id,
                sort,
                ..
            } => format!(
                "thread:{}:{}:{}",
                submission_id,
                comment_id.as_deref().unwrap_or(""),
                sort.map(RedditCommentSort::slug).unwrap_or("")
            ),
            Self::User {
                username,
                tab,
                sort,
                time,
            } => format!(
                "user:{}:{}:{}:{}",
                username.to_ascii_lowercase(),
                tab.slug(),
                sort.slug(),
                time.map(RedditTimeRange::slug).unwrap_or("")
            ),
            Self::Search {
                query,
                subreddit,
                sort,
                time,
            } => format!(
                "search:{}:{}:{}:{}",
                subreddit.as_deref().unwrap_or("*").to_ascii_lowercase(),
                query.trim().to_ascii_lowercase(),
                sort.slug(),
                time.map(RedditTimeRange::slug).unwrap_or("")
            ),
        }
    }

    /// Human-readable default tab title.
    pub fn default_title(&self) -> String {
        match self {
            Self::Subreddit {
                subreddit, sort, ..
            } => format!("r/{subreddit} ({})", sort.label()),
            Self::Thread {
                subreddit,
                submission_id,
                ..
            } => format!("r/{subreddit} · {submission_id}"),
            Self::User { username, tab, .. } => format!("u/{username} ({})", tab.label()),
            Self::Search {
                query, subreddit, ..
            } => {
                if let Some(sub) = subreddit {
                    format!("r/{sub} search: {query}")
                } else {
                    format!("Reddit search: {query}")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reddit_route_parses_domains_shorthands_and_permalinks() {
        assert_eq!(
            RedditRoute::parse("r/rust"),
            Some(RedditRoute::Subreddit {
                subreddit: "rust".to_string(),
                sort: RedditListingSort::Hot,
                time: None,
            })
        );
        assert_eq!(
            RedditRoute::parse("/r/rust+programming/top?t=week"),
            Some(RedditRoute::Subreddit {
                subreddit: "rust+programming".to_string(),
                sort: RedditListingSort::Top,
                time: Some(RedditTimeRange::Week),
            })
        );
        assert_eq!(
            RedditRoute::parse("https://old.reddit.com/r/rust/comments/abc123/my_post/def456/?sort=new"),
            Some(RedditRoute::Thread {
                subreddit: "rust".to_string(),
                submission_id: "abc123".to_string(),
                slug: Some("my_post".to_string()),
                comment_id: Some("def456".to_string()),
                sort: Some(RedditCommentSort::New),
            })
        );
        assert_eq!(
            RedditRoute::parse("https://redd.it/xyz789"),
            Some(RedditRoute::Thread {
                subreddit: "all".to_string(),
                submission_id: "xyz789".to_string(),
                slug: None,
                comment_id: None,
                sort: None,
            })
        );
        assert_eq!(
            RedditRoute::parse("u/alice"),
            Some(RedditRoute::User {
                username: "alice".to_string(),
                tab: RedditUserTab::Overview,
                sort: RedditListingSort::Hot,
                time: None,
            })
        );
        assert_eq!(
            RedditRoute::parse("https://www.reddit.com/r/rust/search?q=async&sort=top&t=month"),
            Some(RedditRoute::Search {
                query: "async".to_string(),
                subreddit: Some("rust".to_string()),
                sort: RedditSearchSort::Top,
                time: Some(RedditTimeRange::Month),
            })
        );
        assert!(RedditRoute::parse("https://boards.4chan.org/g/").is_none());
        assert!(RedditRoute::parse("https://x.com/rustlang").is_none());
    }
}
