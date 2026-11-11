use crate::model::api::post::Post;
use serde::{Deserialize, Serialize};

/// Represents a thread in an index page (`{page}.json`), containing its OP and teaser posts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageThread {
    pub posts: Vec<Post>,
}

impl PageThread {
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
