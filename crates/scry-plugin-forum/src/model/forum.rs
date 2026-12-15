//! Core forum domain structures: categories, subforums, threads, posts, quotes, media, and reply graphs.

use std::collections::{BTreeMap, HashMap};

use scry_core::RichTextSpan;
use serde::{Deserialize, Serialize};

/// Clickable link target inside a rendered `ForumPlugin` card.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ForumLinkTarget {
    Route(super::route::ForumRoute),
    JumpToPost(u64),
    ToggleInlineReplies(Vec<u64>),
    ToggleSpoiler { post_id: u64, spoiler_idx: usize },
    ExternalUrl(String),
}

impl Default for ForumLinkTarget {
    fn default() -> Self {
        Self::JumpToPost(0)
    }
}

/// Top-level category grouping [`SubforumSummary`] entries on a `SiteIndex`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumCategory {
    pub id: u64,
    pub title: String,
    pub subforums: Vec<SubforumSummary>,
}

/// Summary of a [`Subforum`] shown on a `SiteIndex`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubforumSummary {
    pub id: Option<u64>,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub thread_count: Option<u64>,
    pub message_count: Option<u64>,
    pub latest_thread_title: Option<String>,
    pub latest_author: Option<String>,
    pub latest_timestamp_unix: Option<u64>,
}

/// Complete `SiteIndex` page for a [`super::site::ForumSite`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumSiteIndexPage {
    pub site_id: String,
    pub site_title: String,
    pub categories: Vec<ForumCategory>,
    pub fetched_at_unix: u64,
}

/// Summary of a [`ForumThread`] shown in `Subforum` or `WhatsNew` listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumThreadSummary {
    pub thread_id: u64,
    pub slug: String,
    pub title: String,
    pub prefix: Option<String>,
    pub author: String,
    pub author_id: Option<u64>,
    pub subforum_id: Option<u64>,
    pub subforum_title: Option<String>,
    pub created_utc: u64,
    pub last_post_utc: u64,
    pub last_poster: Option<String>,
    pub reply_count: u64,
    pub view_count: u64,
    pub is_sticky: bool,
    pub is_locked: bool,
    pub snippet: Option<String>,
}

/// Paginated `Subforum` or `WhatsNew` listing page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumListingPage {
    pub site_id: String,
    pub title: String,
    pub subforum_id: Option<u64>,
    pub threads: Vec<ForumThreadSummary>,
    pub current_page: u32,
    pub total_pages: u32,
    pub fetched_at_unix: u64,
}

/// Structured quote parsed from `<blockquote data-quote="..." data-source="post:<id>">`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostQuote {
    pub author: String,
    pub source_post_id: Option<u64>,
    pub excerpt: String,
}

/// Embedded image or attachment inside a [`ForumPost`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostMediaItem {
    pub url: String,
    pub thumb_url: Option<String>,
    pub filename: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Third-party media embed (YouTube, SoundCloud, Bandcamp, Vimeo, etc.) parsed into a callout pill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostEmbed {
    pub provider: String,
    pub url: String,
    pub label: String,
}

/// Collapsible spoiler block inside a [`ForumPost`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostSpoiler {
    pub title: String,
    pub body_text: String,
}

/// Individual message within a [`ForumThread`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumPost {
    pub post_id: u64,
    pub post_number: Option<u64>,
    pub page_number: u32,
    pub author: String,
    pub author_id: Option<u64>,
    pub author_slug: String,
    pub author_title: Option<String>,
    pub is_op: bool,
    pub created_utc: u64,
    pub body_spans: Vec<RichTextSpan<ForumLinkTarget>>,
    pub plain_text: String,
    pub quotes: Vec<PostQuote>,
    pub media: Vec<PostMediaItem>,
    pub embeds: Vec<PostEmbed>,
    pub spoilers: Vec<PostSpoiler>,
    pub reaction_summary: Option<String>,
}

/// Single fetched page of a [`ForumThread`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumThreadPage {
    pub site_id: String,
    pub thread_id: u64,
    pub slug: String,
    pub title: String,
    pub prefix: Option<String>,
    pub subforum_id: Option<u64>,
    pub subforum_title: Option<String>,
    pub current_page: u32,
    pub total_pages: u32,
    pub posts: Vec<ForumPost>,
    pub fetched_at_unix: u64,
}

/// Continuous multi-page thread state stored per tab and in `ForumStore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumThreadState {
    pub site_id: String,
    pub thread_id: u64,
    pub slug: String,
    pub title: String,
    pub prefix: Option<String>,
    pub subforum_id: Option<u64>,
    pub subforum_title: Option<String>,
    pub total_pages: u32,
    /// Loaded pages keyed by 1-based page number so posts stay strictly ordered.
    pub pages: BTreeMap<u32, Vec<ForumPost>>,
    pub fetched_at_unix: u64,
}

impl ForumThreadState {
    pub fn from_page(page: ForumThreadPage) -> Self {
        let mut pages = BTreeMap::new();
        pages.insert(page.current_page, page.posts);
        Self {
            site_id: page.site_id,
            thread_id: page.thread_id,
            slug: page.slug,
            title: page.title,
            prefix: page.prefix,
            subforum_id: page.subforum_id,
            subforum_title: page.subforum_title,
            total_pages: page.total_pages.max(page.current_page).max(1),
            pages,
            fetched_at_unix: page.fetched_at_unix,
        }
    }

    pub fn merge_page(&mut self, mut page: ForumThreadPage) {
        if !page.title.is_empty() {
            self.title = page.title;
        }
        if page.prefix.is_some() {
            self.prefix = page.prefix;
        }
        if page.subforum_id.is_some() {
            self.subforum_id = page.subforum_id;
        }
        if page.subforum_title.is_some() {
            self.subforum_title = page.subforum_title;
        }
        self.total_pages = self
            .total_pages
            .max(page.total_pages)
            .max(page.current_page)
            .max(1);
        self.fetched_at_unix = page.fetched_at_unix;
        // Propagate OP author from page 1 so OP badge works across page 2+!
        let op_author = self
            .pages
            .get(&1)
            .and_then(|ps| ps.first())
            .map(|p| p.author.clone())
            .or_else(|| {
                (page.current_page == 1)
                    .then(|| page.posts.first().map(|p| p.author.clone()))
                    .flatten()
            });
        if let Some(ref op) = op_author
            && !op.is_empty()
        {
            for p in &mut page.posts {
                if p.author == *op {
                    p.is_op = true;
                }
            }
            for posts in self.pages.values_mut() {
                for p in posts {
                    if p.author == *op {
                        p.is_op = true;
                    }
                }
            }
        }
        self.pages.insert(page.current_page, page.posts);
    }

    pub fn highest_loaded_page(&self) -> u32 {
        self.pages.keys().next_back().copied().unwrap_or(1)
    }

    pub fn lowest_loaded_page(&self) -> u32 {
        self.pages.keys().next().copied().unwrap_or(1)
    }

    pub fn has_next_page(&self) -> bool {
        self.highest_loaded_page() < self.total_pages
    }

    pub fn has_prev_page(&self) -> bool {
        self.lowest_loaded_page() > 1
    }

    /// Returns all loaded posts in chronological page order, deduplicated by `post_id`.
    pub fn all_posts(&self) -> Vec<&ForumPost> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for posts in self.pages.values() {
            for p in posts {
                if seen.insert(p.post_id) {
                    out.push(p);
                }
            }
        }
        out
    }

    pub fn post_count(&self) -> usize {
        self.pages.values().map(Vec::len).sum()
    }

    pub fn first_author(&self) -> &str {
        self.pages
            .values()
            .next()
            .and_then(|ps| ps.first())
            .map(|p| p.author.as_str())
            .unwrap_or("")
    }

    /// Builds a [`PostReplyGraph`] mapping each quoted `source_post_id` → list of replying `post_id`s.
    pub fn build_reply_graph(&self) -> PostReplyGraph {
        let mut replies_by_post: HashMap<u64, Vec<u64>> = HashMap::new();
        let mut post_by_id: HashMap<u64, usize> = HashMap::new();
        let posts = self.all_posts();
        for (idx, post) in posts.iter().enumerate() {
            post_by_id.insert(post.post_id, idx);
        }
        for post in &posts {
            let mut quoted_seen = std::collections::HashSet::new();
            for q in &post.quotes {
                if let Some(src_id) = q.source_post_id
                    && src_id != post.post_id
                    && post_by_id.contains_key(&src_id)
                    && quoted_seen.insert(src_id)
                {
                    replies_by_post.entry(src_id).or_default().push(post.post_id);
                }
            }
        }
        PostReplyGraph { replies_by_post }
    }

    pub fn searchable_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.title);
        for post in self.all_posts() {
            out.push('\n');
            out.push_str(&post.author);
            out.push(' ');
            out.push_str(&post.plain_text);
        }
        out
    }
}

/// Directed backlink graph derived from [`PostQuote::source_post_id`] across loaded pages.
#[derive(Debug, Clone, Default)]
pub struct PostReplyGraph {
    pub replies_by_post: HashMap<u64, Vec<u64>>,
}

impl PostReplyGraph {
    pub fn replies_for(&self, post_id: u64) -> &[u64] {
        self.replies_by_post
            .get(&post_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

/// Member profile page (`ForumRoute::Member`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumMemberProfile {
    pub site_id: String,
    pub member_id: u64,
    pub username: String,
    pub title: Option<String>,
    pub joined_text: Option<String>,
    pub message_count: Option<u64>,
    pub reaction_score: Option<u64>,
    pub about_text: Option<String>,
    pub restricted_notice: Option<String>,
    pub fetched_at_unix: u64,
}
