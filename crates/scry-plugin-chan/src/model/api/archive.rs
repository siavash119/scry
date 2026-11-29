use serde::{Deserialize, Serialize};

/// Represents the response from `/{board}/archive.json`.
/// In the 4chan API, this endpoint returns an array of integer thread numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Archive {
    pub thread_ids: Vec<u64>,
}

impl Archive {
    pub fn new(thread_ids: Vec<u64>) -> Self {
        Self { thread_ids }
    }

    /// Checks if a thread number is in the board archive.
    pub fn contains(&self, thread_no: u64) -> bool {
        self.thread_ids.contains(&thread_no)
    }

    /// Number of archived threads on this board.
    pub fn len(&self) -> usize {
        self.thread_ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.thread_ids.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, u64> {
        self.thread_ids.iter()
    }
}

impl From<Vec<u64>> for Archive {
    fn from(ids: Vec<u64>) -> Self {
        Self::new(ids)
    }
}
