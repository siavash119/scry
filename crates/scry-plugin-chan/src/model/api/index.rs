use crate::model::api::post::{Post, ThreadIndexCache};
use serde::{Deserialize, Serialize};

/// Represents a thread in an index page (`{page}.json`), containing its OP and teaser posts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PageThread {
    pub posts: Vec<Post>,
    #[doc(hidden)]
    #[serde(skip)]
    pub index_cache: ThreadIndexCache,
}

impl PageThread {
    pub fn new(posts: Vec<Post>) -> Self {
        Self {
            posts,
            index_cache: ThreadIndexCache::default(),
        }
    }

    pub fn warm_index(&self) {
        let _ = self.index_cache.ensure_for_posts(&self.posts);
    }

    pub fn is_index_warmed(&self) -> bool {
        self.index_cache.is_warmed_for_posts(&self.posts)
    }

    pub fn find_post(&self, no: u64) -> Option<&Post> {
        self.index_cache
            .find_post_with_index(&self.posts, no)
            .map(|(_, p)| p)
    }

    pub fn replies_to(&self, post_no: u64) -> Vec<u64> {
        self.index_cache.replies_to_for_posts(&self.posts, post_no)
    }

    pub fn op(&self) -> Option<&Post> {
        self.posts.first().filter(|p| p.is_op())
    }

    pub fn replies(&self) -> &[Post] {
        if self.posts.is_empty() {
            &[]
        } else {
            &self.posts[1..]
        }
    }

    /// Derives the "YYYY-MM" year-month string from the OP post's timestamp.
    pub fn year_month(&self) -> String {
        self.op()
            .map(|op| crate::model::archive_store::ArchiveStore::year_month_from_timestamp(op.time))
            .unwrap_or_else(|| "1970-01".to_string())
    }
}

/// Represents the response from `/{board}/{page}.json` (e.g. `1.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexPage {
    pub threads: Vec<PageThread>,
}

/// Represents a lightweight thread summary in `/{board}/threads.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageThreadStub {
    pub no: u64,
    pub last_modified: u64,
}

/// Represents a page object in `/{board}/threads.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadsPage {
    pub page: u32,
    pub threads: Vec<PageThreadStub>,
}

pub type ThreadsIndexResponse = Vec<ThreadsPage>;
