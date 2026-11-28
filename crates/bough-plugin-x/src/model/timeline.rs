use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::post::{XPost, XStreamItem};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct XUserProfile {
    pub rest_id: String,
    pub name: String,
    pub handle: String,
    pub bio: String,
    pub website_url: Option<String>,
    pub avatar_url: Option<String>,
    pub followers_count: u64,
    pub following_count: u64,
    pub statuses_count: u64,
    pub verified: bool,
    pub protected: bool,
}

impl XUserProfile {
    pub fn avatar_media_id(&self) -> String {
        if self.rest_id.is_empty() {
            format!("avatar_{}", self.handle.to_ascii_lowercase())
        } else {
            format!("avatar_{}", self.rest_id)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserProfileFetchOutcome {
    pub profile: XUserProfile,
    pub page: TimelinePage,
    pub auth_recovery: Option<bough_core::AuthRecoveryState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TrendLocation {
    pub name: String,
    pub country: String,
    pub country_code: Option<String>,
    pub woeid: u32,
    pub parent_id: u32,
    pub place_type: String,
}

impl TrendLocation {
    pub fn display_label(&self) -> String {
        if self.country.is_empty() || self.country.eq_ignore_ascii_case(&self.name) {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.country)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrendsFetchOutcome {
    pub locations: Vec<TrendLocation>,
    pub page: TimelinePage,
}

pub fn fallback_common_trend_locations() -> Vec<TrendLocation> {
    vec![
        TrendLocation {
            name: "Worldwide".to_string(),
            country: String::new(),
            country_code: None,
            woeid: 1,
            parent_id: 0,
            place_type: "Supername".to_string(),
        },
        TrendLocation {
            name: "United States".to_string(),
            country: "United States".to_string(),
            country_code: Some("US".to_string()),
            woeid: 23424977,
            parent_id: 1,
            place_type: "Country".to_string(),
        },
        TrendLocation {
            name: "Japan".to_string(),
            country: "Japan".to_string(),
            country_code: Some("JP".to_string()),
            woeid: 23424856,
            parent_id: 1,
            place_type: "Country".to_string(),
        },
        TrendLocation {
            name: "Tokyo".to_string(),
            country: "Japan".to_string(),
            country_code: Some("JP".to_string()),
            woeid: 1118370,
            parent_id: 23424856,
            place_type: "Town".to_string(),
        },
        TrendLocation {
            name: "United Kingdom".to_string(),
            country: "United Kingdom".to_string(),
            country_code: Some("GB".to_string()),
            woeid: 23424975,
            parent_id: 1,
            place_type: "Country".to_string(),
        },
        TrendLocation {
            name: "London".to_string(),
            country: "United Kingdom".to_string(),
            country_code: Some("GB".to_string()),
            woeid: 44418,
            parent_id: 23424975,
            place_type: "Town".to_string(),
        },
    ]
}

pub fn resolve_trend_location<'a>(
    locations: &'a [TrendLocation],
    query: &str,
) -> Option<&'a TrendLocation> {
    let q = query.trim();
    if q.is_empty() {
        return locations.iter().find(|l| l.woeid == 1).or_else(|| locations.first());
    }
    if let Ok(woeid_num) = q.parse::<u32>()
        && let Some(exact_id) = locations.iter().find(|l| l.woeid == woeid_num)
    {
        return Some(exact_id);
    }
    let lower = q.to_ascii_lowercase();
    if let Some(exact_name) = locations
        .iter()
        .find(|l| l.name.to_ascii_lowercase() == lower)
    {
        return Some(exact_name);
    }
    if let Some(exact_cc) = locations.iter().find(|l| {
        l.country_code
            .as_ref()
            .is_some_and(|cc| cc.to_ascii_lowercase() == lower)
            && l.place_type.eq_ignore_ascii_case("Country")
    }) {
        return Some(exact_cc);
    }
    if let Some(prefix) = locations
        .iter()
        .find(|l| l.name.to_ascii_lowercase().starts_with(&lower))
    {
        return Some(prefix);
    }
    locations.iter().find(|l| {
        l.name.to_ascii_lowercase().contains(&lower)
            || l.country.to_ascii_lowercase().contains(&lower)
    })
}

pub fn filter_trend_locations<'a>(
    locations: &'a [TrendLocation],
    query: &str,
) -> Vec<&'a TrendLocation> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return locations.iter().collect();
    }
    locations
        .iter()
        .filter(|l| {
            l.name.to_ascii_lowercase().contains(&q)
                || l.country.to_ascii_lowercase().contains(&q)
                || l.country_code
                    .as_ref()
                    .is_some_and(|cc| cc.to_ascii_lowercase().contains(&q))
                || l.woeid.to_string().contains(&q)
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct XTrendItem {
    pub rank: usize,
    pub name: String,
    pub query: String,
    pub tweet_volume: Option<u64>,
    pub domain_context: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TimelinePage {
    pub posts: Vec<XPost>,
    pub trends: Vec<XTrendItem>,
    pub top_cursor: Option<String>,
    pub bottom_cursor: Option<String>,
    pub resolved_location_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TimelineData {
    pub posts: Vec<XPost>,
    pub trends: Vec<XTrendItem>,
    pub top_cursor: Option<String>,
    pub bottom_cursor: Option<String>,
    pub resolved_location_name: Option<String>,
}

impl TimelineData {
    pub fn from_page(page: TimelinePage) -> Self {
        let mut seen = HashSet::with_capacity(page.posts.len());
        let mut dedup_posts = Vec::with_capacity(page.posts.len());
        for p in page.posts {
            if seen.insert(p.status_id) {
                dedup_posts.push(p);
            }
        }
        Self {
            posts: dedup_posts,
            trends: page.trends,
            top_cursor: page.top_cursor,
            bottom_cursor: page.bottom_cursor,
            resolved_location_name: page.resolved_location_name,
        }
    }

    pub fn append_page(&mut self, page: TimelinePage) {
        let mut seen: HashSet<u64> = self.posts.iter().map(|p| p.status_id).collect();
        for p in page.posts {
            if seen.insert(p.status_id) {
                self.posts.push(p);
            }
        }
        if !page.trends.is_empty() {
            let base_rank = self.trends.len();
            for (idx, mut tr) in page.trends.into_iter().enumerate() {
                if !self.trends.iter().any(|existing| existing.name == tr.name) {
                    if tr.rank == 0 {
                        tr.rank = base_rank + idx + 1;
                    }
                    self.trends.push(tr);
                }
            }
        }
        if page.bottom_cursor.as_deref() == self.bottom_cursor.as_deref() {
            self.bottom_cursor = None;
        } else {
            self.bottom_cursor = page.bottom_cursor;
        }
        if self.resolved_location_name.is_none() && page.resolved_location_name.is_some() {
            self.resolved_location_name = page.resolved_location_name;
        }
    }

    pub fn find_post(&self, status_id: u64) -> Option<&XPost> {
        self.posts.iter().find(|p| p.status_id == status_id)
    }

    pub fn project_stream_items(&self) -> Vec<XStreamItem> {
        let mut items = Vec::with_capacity(
            self.trends.len() + self.posts.len() + usize::from(self.bottom_cursor.is_some()),
        );
        for tr in &self.trends {
            items.push(XStreamItem::Trend { trend: tr.clone() });
        }
        for p in &self.posts {
            items.push(XStreamItem::Post {
                post: Box::new(p.clone()),
                depth: 0,
                is_focal: false,
                is_ancestor: false,
            });
        }
        if let Some(ref cur) = self.bottom_cursor
            && !cur.trim().is_empty()
        {
            items.push(XStreamItem::LoadMoreTimeline {
                cursor: cur.clone(),
            });
        }
        items
    }
}
