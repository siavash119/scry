use std::hash::{Hash, Hasher};

use bough_core::{MediaKey, clamp_stream_item_key};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationDisplayMode {
    #[default]
    ThreadedTree,
    FlatChronological,
}

impl ConversationDisplayMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::ThreadedTree => Self::FlatChronological,
            Self::FlatChronological => Self::ThreadedTree,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ThreadedTree => "Threaded",
            Self::FlatChronological => "Flat",
        }
    }
}

/// Maximum path length (`root` + up to `7` nested levels) for inline nested replies on an `XCard`.
pub const MAX_X_NESTED_DEPTH: usize = 8;

/// Copyable fixed-capacity inline reply expansion path (`[root_status_id, child_id, ...]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct XNestedPath {
    pub ids: [u64; MAX_X_NESTED_DEPTH],
    pub len: u8,
}

impl Default for XNestedPath {
    fn default() -> Self {
        Self {
            ids: [0; MAX_X_NESTED_DEPTH],
            len: 0,
        }
    }
}

impl XNestedPath {
    pub const fn root(status_id: u64) -> Self {
        let mut ids = [0; MAX_X_NESTED_DEPTH];
        ids[0] = status_id;
        Self { ids, len: 1 }
    }

    pub fn from_slice(slice: &[u64]) -> Option<Self> {
        if slice.is_empty() || slice.len() > MAX_X_NESTED_DEPTH {
            return None;
        }
        let mut ids = [0; MAX_X_NESTED_DEPTH];
        ids[..slice.len()].copy_from_slice(slice);
        Some(Self {
            ids,
            len: slice.len() as u8,
        })
    }

    pub fn as_slice(&self) -> &[u64] {
        let n = usize::from(self.len).min(MAX_X_NESTED_DEPTH);
        &self.ids[..n]
    }

    pub fn root_id(&self) -> u64 {
        self.ids[0]
    }

    pub fn leaf_id(&self) -> u64 {
        let n = usize::from(self.len).min(MAX_X_NESTED_DEPTH);
        if n == 0 { 0 } else { self.ids[n - 1] }
    }

    /// Nesting depth (`0` for root card, `1..=7` for inline nested cards).
    pub fn depth(&self) -> usize {
        usize::from(self.len)
            .min(MAX_X_NESTED_DEPTH)
            .saturating_sub(1)
    }

    pub fn contains(&self, status_id: u64) -> bool {
        self.as_slice().contains(&status_id)
    }

    pub fn starts_with(&self, prefix: &Self) -> bool {
        let ps = prefix.as_slice();
        let ss = self.as_slice();
        ss.len() >= ps.len() && &ss[..ps.len()] == ps
    }

    pub fn push(&self, child_status_id: u64) -> Option<Self> {
        let n = usize::from(self.len);
        if n == 0 || n >= MAX_X_NESTED_DEPTH || self.contains(child_status_id) {
            return None;
        }
        let mut next = *self;
        next.ids[n] = child_status_id;
        next.len = (n + 1) as u8;
        Some(next)
    }

    pub fn parent(&self) -> Option<Self> {
        let n = usize::from(self.len).min(MAX_X_NESTED_DEPTH);
        if n <= 1 {
            return None;
        }
        let mut p = *self;
        p.ids[n - 1] = 0;
        p.len = (n - 1) as u8;
        Some(p)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum XSubKey {
    MediaTile(u8),
    QuotedPost(u64),
    NestedPost {
        path: XNestedPath,
        media_tile: Option<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XEntityUrl {
    pub short_url: String,
    pub expanded_url: String,
    pub display_url: String,
}

pub fn parse_entity_urls(urls_val: Option<&serde_json::Value>) -> Vec<XEntityUrl> {
    let Some(arr) = urls_val.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|u| {
            let short = u.get("url")?.as_str()?.to_string();
            let expanded = u
                .get("expanded_url")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&short)
                .to_string();
            let display = u
                .get("display_url")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&expanded)
                .to_string();
            Some(XEntityUrl {
                short_url: short,
                expanded_url: expanded,
                display_url: display,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XMediaKind {
    Image,
    Gif,
    Video,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XMediaAttachment {
    pub media_id: String,
    pub kind: XMediaKind,
    pub thumb_url: String,
    pub full_urls: Vec<String>,
    pub video_mp4_url: Option<String>,
    pub alt_text: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(skip)]
    pub thumb_key: Option<MediaKey>,
    #[serde(skip)]
    pub full_key: Option<MediaKey>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XPollOption {
    pub label: String,
    pub votes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XPoll {
    pub options: Vec<XPollOption>,
    pub end_datetime_utc: Option<String>,
    pub counts_are_final: bool,
}

impl XPoll {
    pub fn total_votes(&self) -> u64 {
        self.options
            .iter()
            .fold(0u64, |acc, opt| acc.saturating_add(opt.votes))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct XAuthor {
    pub rest_id: String,
    pub name: String,
    pub handle: String,
    pub avatar_url: Option<String>,
    pub bio: String,
    pub verified: bool,
    pub protected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XPost {
    pub status_id: u64,
    pub author: XAuthor,
    pub text: String,
    pub is_note_tweet: bool,
    pub created_at_unix: i64,
    pub created_at_display: String,
    pub in_reply_to_status_id: Option<u64>,
    pub in_reply_to_handle: Option<String>,
    #[serde(default)]
    pub in_reply_to_user_id: Option<String>,
    pub reposted_by: Option<XAuthor>,
    pub media: Vec<XMediaAttachment>,
    pub quoted_post: Option<Box<XPost>>,
    pub poll: Option<XPoll>,
    pub reply_count: u64,
    pub repost_count: u64,
    pub like_count: u64,
    pub bookmark_count: u64,
    pub view_count: Option<u64>,
    pub liked: bool,
    pub reposted: bool,
    pub bookmarked: bool,
    pub possibly_sensitive: bool,
    pub is_tombstone: bool,
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationReplyCursor {
    pub entry_id: String,
    pub cursor: String,
    pub label: String,
    pub depth: u8,
    pub parent_status_id: Option<u64>,
    #[serde(default)]
    pub insert_after_reply_idx: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationThreadData {
    pub focal_status_id: u64,
    pub ancestors: Vec<XPost>,
    pub focal_post: Option<XPost>,
    pub replies: Vec<(XPost, u8)>,
    pub reply_cursors: Vec<ConversationReplyCursor>,
    pub bottom_cursor: Option<String>,
}

impl ConversationThreadData {
    pub fn contains_status(&self, status_id: u64) -> bool {
        self.focal_post
            .as_ref()
            .is_some_and(|p| p.status_id == status_id)
            || self.ancestors.iter().any(|p| p.status_id == status_id)
            || self.replies.iter().any(|(p, _)| p.status_id == status_id)
    }

    pub fn find_post_mut(&mut self, status_id: u64) -> Option<&mut XPost> {
        if let Some(ref mut fp) = self.focal_post
            && fp.status_id == status_id
        {
            return Some(fp);
        }
        if let Some(anc) = self
            .ancestors
            .iter_mut()
            .find(|p| p.status_id == status_id)
        {
            return Some(anc);
        }
        self.replies
            .iter_mut()
            .find(|(p, _)| p.status_id == status_id)
            .map(|(p, _)| p)
    }

    pub fn find_post(&self, status_id: u64) -> Option<&XPost> {
        if let Some(ref fp) = self.focal_post
            && fp.status_id == status_id
        {
            return Some(fp);
        }
        if let Some(anc) = self.ancestors.iter().find(|p| p.status_id == status_id) {
            return Some(anc);
        }
        self.replies
            .iter()
            .find(|(p, _)| p.status_id == status_id)
            .map(|(p, _)| p)
    }

    pub fn remove_post(&mut self, status_id: u64) -> bool {
        let before_anc = self.ancestors.len();
        self.ancestors.retain(|p| p.status_id != status_id);
        let before_rep = self.replies.len();
        self.replies.retain(|(p, _)| p.status_id != status_id);
        let removed_focal = if self
            .focal_post
            .as_ref()
            .is_some_and(|fp| fp.status_id == status_id)
        {
            self.focal_post = None;
            true
        } else {
            false
        };
        removed_focal || self.ancestors.len() != before_anc || self.replies.len() != before_rep
    }

    pub fn project_stream_items(&self, mode: ConversationDisplayMode) -> Vec<XStreamItem> {
        match mode {
            ConversationDisplayMode::ThreadedTree => {
                let mut items = Vec::with_capacity(
                    self.ancestors.len()
                        + usize::from(self.focal_post.is_some())
                        + self.replies.len()
                        + self.reply_cursors.len(),
                );
                for anc in &self.ancestors {
                    items.push(XStreamItem::Post {
                        post: Box::new(anc.clone()),
                        depth: 0,
                        is_focal: false,
                        is_ancestor: true,
                    });
                }
                if let Some(ref focal) = self.focal_post {
                    items.push(XStreamItem::Post {
                        post: Box::new(focal.clone()),
                        depth: 0,
                        is_focal: true,
                        is_ancestor: false,
                    });
                }
                for c in self
                    .reply_cursors
                    .iter()
                    .filter(|c| c.insert_after_reply_idx == 0)
                {
                    items.push(XStreamItem::ShowMoreReplies {
                        cursor_item: c.clone(),
                    });
                }
                for (idx, (reply, depth)) in self.replies.iter().enumerate() {
                    items.push(XStreamItem::Post {
                        post: Box::new(reply.clone()),
                        depth: *depth,
                        is_focal: false,
                        is_ancestor: false,
                    });
                    let after_pos = idx + 1;
                    for c in self
                        .reply_cursors
                        .iter()
                        .filter(|c| c.insert_after_reply_idx == after_pos)
                    {
                        items.push(XStreamItem::ShowMoreReplies {
                            cursor_item: c.clone(),
                        });
                    }
                }
                for c in self
                    .reply_cursors
                    .iter()
                    .filter(|c| c.insert_after_reply_idx > self.replies.len())
                {
                    items.push(XStreamItem::ShowMoreReplies {
                        cursor_item: c.clone(),
                    });
                }
                items
            }
            ConversationDisplayMode::FlatChronological => {
                let mut posts: Vec<XStreamItem> = Vec::with_capacity(
                    self.ancestors.len() + usize::from(self.focal_post.is_some()) + self.replies.len(),
                );
                for anc in &self.ancestors {
                    posts.push(XStreamItem::Post {
                        post: Box::new(anc.clone()),
                        depth: 0,
                        is_focal: false,
                        is_ancestor: true,
                    });
                }
                if let Some(ref focal) = self.focal_post {
                    posts.push(XStreamItem::Post {
                        post: Box::new(focal.clone()),
                        depth: 0,
                        is_focal: true,
                        is_ancestor: false,
                    });
                }
                for (reply, _) in &self.replies {
                    posts.push(XStreamItem::Post {
                        post: Box::new(reply.clone()),
                        depth: 0,
                        is_focal: false,
                        is_ancestor: false,
                    });
                }
                posts.sort_by(|a, b| match (a, b) {
                    (
                        XStreamItem::Post { post: pa, .. },
                        XStreamItem::Post { post: pb, .. },
                    ) => pa
                        .created_at_unix
                        .cmp(&pb.created_at_unix)
                        .then_with(|| pa.status_id.cmp(&pb.status_id)),
                    _ => std::cmp::Ordering::Equal,
                });
                for c in &self.reply_cursors {
                    posts.push(XStreamItem::ShowMoreReplies {
                        cursor_item: c.clone(),
                    });
                }
                posts
            }
        }
    }

    pub fn focal_index_in(&self, items: &[XStreamItem]) -> Option<usize> {
        items
            .iter()
            .position(|it| matches!(it, XStreamItem::Post { is_focal: true, .. }))
    }
}

use super::timeline::XTrendItem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XStreamItem {
    Post {
        post: Box<XPost>,
        depth: u8,
        is_focal: bool,
        is_ancestor: bool,
    },
    CollapsedFilterStub {
        post: Box<XPost>,
        matched_rule_label: String,
        depth: u8,
    },
    ShowMoreReplies {
        cursor_item: ConversationReplyCursor,
    },
    Trend {
        trend: XTrendItem,
    },
    LoadMoreTimeline {
        cursor: String,
    },
}

impl XStreamItem {
    pub fn stream_key(&self) -> u64 {
        match self {
            Self::Post { post, .. } | Self::CollapsedFilterStub { post, .. } => {
                clamp_stream_item_key(post.status_id)
            }
            Self::ShowMoreReplies { cursor_item } => {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                cursor_item.cursor.hash(&mut h);
                cursor_item.entry_id.hash(&mut h);
                let raw = (1_u64 << 62) | (h.finish() & ((1_u64 << 61) - 1));
                clamp_stream_item_key(raw)
            }
            Self::Trend { trend } => {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                "trend".hash(&mut h);
                trend.rank.hash(&mut h);
                trend.name.hash(&mut h);
                let raw = (1_u64 << 62) | (h.finish() & ((1_u64 << 61) - 1));
                clamp_stream_item_key(raw)
            }
            Self::LoadMoreTimeline { cursor } => {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                "load_more_timeline".hash(&mut h);
                cursor.hash(&mut h);
                let raw = (1_u64 << 62) | (h.finish() & ((1_u64 << 61) - 1));
                clamp_stream_item_key(raw)
            }
        }
    }
}

pub fn unescape_x_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

pub fn unwrap_tco_urls(raw: &str, entities: &[XEntityUrl]) -> String {
    let mut text = unescape_x_html_entities(raw);
    for entity in entities {
        let short = entity.short_url.trim();
        let expanded = entity.expanded_url.trim();
        if !short.is_empty() && !expanded.is_empty() && text.contains(short) {
            text = text.replace(short, expanded);
        }
    }
    text
}
