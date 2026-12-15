//! Story, user profile, and listing page domain models (`HnStory`, `HnUserProfile`, `HnListingPage`).

use serde::{Deserialize, Serialize};
use url::Url;

/// Extracts a concise host domain (stripping leading `www.`) from an article URL.
pub fn extract_domain_from_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let trimmed = host.strip_prefix("www.").unwrap_or(&host);
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Top-level Hacker News story, Ask HN, Show HN, job posting, or poll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnStory {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub score: i64,
    #[serde(default)]
    pub descendants: u64,
    #[serde(default)]
    pub created_utc: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// Optional HN HTML body text (Ask HN, Show HN, text posts, jobs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_html: Option<String>,
    /// Raw HN item type (`"story"`, `"job"`, `"poll"`, `"comment"`, etc.).
    #[serde(default = "default_item_type")]
    pub item_type: String,
    #[serde(default)]
    pub dead: bool,
    #[serde(default)]
    pub deleted: bool,
    /// Direct child comment IDs (populated from Firebase `kids` for fallback/counts).
    #[serde(default)]
    pub kids: Vec<u64>,
}

fn default_item_type() -> String {
    "story".to_string()
}

impl HnStory {
    /// Canonical Hacker News discussion permalink.
    pub fn discussion_url(&self) -> String {
        format!("https://news.ycombinator.com/item?id={}", self.id)
    }

    /// Best external URL if this story links off-site.
    pub fn external_url(&self) -> Option<&str> {
        self.url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
    }

    /// Domain pill label (e.g. `github.com`), computed from `domain` or `url`.
    pub fn effective_domain(&self) -> Option<String> {
        self.domain
            .clone()
            .filter(|d| !d.is_empty())
            .or_else(|| self.external_url().and_then(extract_domain_from_url))
    }

    /// Returns `true` if this is a job posting.
    pub fn is_job(&self) -> bool {
        self.item_type.eq_ignore_ascii_case("job")
    }
}

/// Hacker News user profile (`user/{handle}.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnUserProfile {
    pub id: String,
    #[serde(default)]
    pub created_utc: u64,
    #[serde(default)]
    pub karma: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about_html: Option<String>,
    #[serde(default)]
    pub submitted: Vec<u64>,
}

/// A loaded page of Hacker News stories (from Firebase feed, User profile, or Algolia search).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnListingPage {
    pub stories: Vec<HnStory>,
    /// Full ranked/submitted ID list for Firebase-backed pagination (30 per page).
    #[serde(default)]
    pub all_ids: Vec<u64>,
    /// Next offset into `all_ids` (Firebase feeds/users) or next page index (Algolia search).
    #[serde(default)]
    pub next_offset: usize,
    /// Total pages reported by Algolia search (when applicable).
    #[serde(default)]
    pub total_pages: Option<usize>,
    /// User profile header when viewing `HnRoute::User`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_profile: Option<HnUserProfile>,
    pub fetched_at_unix: u64,
}

impl HnListingPage {
    /// Returns `true` when additional stories can be fetched via `Load More`.
    pub fn has_more(&self) -> bool {
        if let Some(total) = self.total_pages {
            self.next_offset < total
        } else {
            self.next_offset < self.all_ids.len()
        }
    }
}
