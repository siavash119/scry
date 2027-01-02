//! [`RedditComment`], [`RedditMoreStub`], and [`RedditCommentTree`] parsing and flattening for
//! `VirtualStream` projection with collapsible subtrees and on-demand `"Load more"` expansion.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::submission::RedditSubmission;

/// Inline image or Giphy GIF embedded inside a Reddit comment (via `![gif](giphy|ID)` or
/// `comment.data.media_metadata`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditInlineMedia {
    pub id: String,
    pub url: String,
    pub thumb_url: Option<String>,
    pub is_gif: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditComment {
    pub id: String,
    pub fullname: String,
    pub parent_id: String,
    pub author: String,
    pub body: String,
    pub score: i64,
    pub created_utc: i64,
    pub depth: u16,
    pub is_submitter: bool,
    pub stickied: bool,
    pub distinguished: Option<String>,
    pub author_flair: Option<String>,
    pub permalink: String,
    #[serde(default)]
    pub inline_media: Vec<RedditInlineMedia>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditMoreStub {
    pub id: String,
    pub parent_id: String,
    pub depth: u16,
    pub count: u64,
    pub children_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "node_kind", rename_all = "snake_case")]
pub enum RedditCommentNode {
    Comment {
        comment: RedditComment,
        replies: Vec<RedditCommentNode>,
    },
    More(RedditMoreStub),
}

impl RedditCommentNode {
    /// Counts this node plus all descendant comments (used for `[+ N hidden replies]` badges).
    pub fn total_descendant_count(&self) -> usize {
        match self {
            Self::Comment { replies, .. } => replies.iter().fold(0usize, |acc, r| {
                let child_count = match r {
                    Self::Comment { .. } => 1usize.saturating_add(r.total_descendant_count()),
                    Self::More(m) => usize::try_from(m.count).unwrap_or(1).max(1),
                };
                acc.saturating_add(child_count)
            }),
            Self::More(m) => usize::try_from(m.count).unwrap_or(1).max(1),
        }
    }

    /// Inserts newly fetched child comments (from `/api/morechildren.json`) in place of a matching
    /// `More` stub with `stub_id`.
    pub fn replace_more_stub(&mut self, stub_id: &str, new_nodes: &[RedditCommentNode]) -> bool {
        match self {
            Self::Comment { replies, .. } => {
                if let Some(pos) = replies
                    .iter()
                    .position(|r| matches!(r, Self::More(m) if m.id == stub_id))
                {
                    replies.splice(pos..=pos, new_nodes.iter().cloned());
                    return true;
                }
                for child in replies.iter_mut() {
                    if child.replace_more_stub(stub_id, new_nodes) {
                        return true;
                    }
                }
                false
            }
            Self::More(_) => false,
        }
    }
}

/// Complete comment thread rooted at a [`RedditSubmission`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditCommentTree {
    pub submission: RedditSubmission,
    pub roots: Vec<RedditCommentNode>,
}

/// Flattened visible entry projected from [`RedditCommentTree`] into `VirtualStream`.
#[derive(Debug, Clone)]
pub enum FlatCommentEntry<'a> {
    Comment {
        comment: &'a RedditComment,
        collapsed: bool,
        hidden_descendants: usize,
        has_replies: bool,
    },
    More(&'a RedditMoreStub),
}

impl RedditCommentTree {
    /// Parses the standard 2-element Reddit thread JSON array (`[submission_listing, comments_listing]`).
    pub fn from_thread_json(root: &Value) -> Option<Self> {
        let arr = root.as_array()?;
        let sub_listing = arr.first()?;
        let sub_data = sub_listing
            .get("data")
            .and_then(|d| d.get("children"))
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(|c| c.get("data"))?;
        let submission = RedditSubmission::from_json_data(sub_data)?;

        let roots = arr
            .get(1)
            .map(|c| parse_comment_listing_children(c, 0))
            .unwrap_or_default();

        Some(Self { submission, roots })
    }

    /// Flattens visible comment nodes in DFS pre-order, skipping descendants of any comment ID in
    /// `collapsed_ids`.
    pub fn flatten_visible<'a>(
        &'a self,
        collapsed_ids: &HashSet<String>,
    ) -> Vec<FlatCommentEntry<'a>> {
        let mut out = Vec::new();
        for node in &self.roots {
            flatten_node(node, collapsed_ids, &mut out);
        }
        out
    }

    /// Collects all loaded comments across the tree and returns them sorted chronologically by
    /// `(created_utc, id)` for Chan-style flat chronological thread viewing.
    pub fn flatten_chronological(&self) -> Vec<&RedditComment> {
        fn collect<'a>(nodes: &'a [RedditCommentNode], out: &mut Vec<&'a RedditComment>) {
            for node in nodes {
                if let RedditCommentNode::Comment { comment, replies } = node {
                    out.push(comment);
                    collect(replies, out);
                }
            }
        }
        let mut out = Vec::new();
        collect(&self.roots, &mut out);
        out.sort_by(|a, b| a.created_utc.cmp(&b.created_utc).then_with(|| a.id.cmp(&b.id)));
        out
    }

    /// Replaces a `More` continuation stub anywhere in the tree with newly fetched nodes.
    pub fn replace_more_stub(&mut self, stub_id: &str, new_nodes: Vec<RedditCommentNode>) -> bool {
        if let Some(pos) = self
            .roots
            .iter()
            .position(|r| matches!(r, RedditCommentNode::More(m) if m.id == stub_id))
        {
            self.roots.splice(pos..=pos, new_nodes);
            return true;
        }
        for root in &mut self.roots {
            if root.replace_more_stub(stub_id, &new_nodes) {
                return true;
            }
        }
        false
    }
}

fn flatten_node<'a>(
    node: &'a RedditCommentNode,
    collapsed_ids: &HashSet<String>,
    out: &mut Vec<FlatCommentEntry<'a>>,
) {
    match node {
        RedditCommentNode::Comment { comment, replies } => {
            let collapsed = collapsed_ids.contains(&comment.id);
            let hidden = if collapsed {
                node.total_descendant_count()
            } else {
                0
            };
            out.push(FlatCommentEntry::Comment {
                comment,
                collapsed,
                hidden_descendants: hidden,
                has_replies: !replies.is_empty(),
            });
            if !collapsed {
                for child in replies {
                    flatten_node(child, collapsed_ids, out);
                }
            }
        }
        RedditCommentNode::More(stub) => {
            out.push(FlatCommentEntry::More(stub));
        }
    }
}

pub fn parse_comment_listing_children(listing: &Value, depth: u16) -> Vec<RedditCommentNode> {
    let Some(children) = listing
        .get("data")
        .and_then(|d| d.get("children"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(children.len());
    for child in children {
        let kind = child.get("kind").and_then(Value::as_str).unwrap_or("");
        let Some(d) = child.get("data") else {
            continue;
        };
        match kind {
            "t1" => {
                if let Some(comment) = parse_comment_data(d, depth) {
                    let replies = d
                        .get("replies")
                        .filter(|r| r.is_object())
                        .map(|r| parse_comment_listing_children(r, depth.saturating_add(1)))
                        .unwrap_or_default();
                    out.push(RedditCommentNode::Comment { comment, replies });
                }
            }
            "more" => {
                let id = d
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("_")
                    .to_string();
                let parent_id = d
                    .get("parent_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let count = d.get("count").and_then(Value::as_u64).unwrap_or(0);
                let children_ids: Vec<String> = d
                    .get("children")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                if count > 0 || !children_ids.is_empty() {
                    out.push(RedditCommentNode::More(RedditMoreStub {
                        id,
                        parent_id,
                        depth,
                        count: count.max(children_ids.len() as u64),
                        children_ids,
                    }));
                }
            }
            _ => {}
        }
    }
    out
}

pub fn parse_comment_data(d: &Value, fallback_depth: u16) -> Option<RedditComment> {
    let id = d.get("id").and_then(Value::as_str)?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let fullname = d
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("t1_{id}"));
    let parent_id = d
        .get("parent_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let author = d
        .get("author")
        .and_then(Value::as_str)
        .unwrap_or("[deleted]")
        .to_string();
    let raw_body = scry_core::decode_html_entities(
        d.get("body").and_then(Value::as_str).unwrap_or(""),
    );
    let (body, inline_media) = extract_comment_inline_media(&raw_body, d.get("media_metadata"));
    let score = d.get("score").and_then(Value::as_i64).unwrap_or(0);
    let created_utc = d
        .get("created_utc")
        .and_then(Value::as_f64)
        .map(|v| v as i64)
        .or_else(|| d.get("created_utc").and_then(Value::as_i64))
        .unwrap_or(0);
    let depth = d
        .get("depth")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())
        .unwrap_or(fallback_depth);
    let is_submitter = d
        .get("is_submitter")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let stickied = d.get("stickied").and_then(Value::as_bool).unwrap_or(false);
    let distinguished = d
        .get("distinguished")
        .and_then(Value::as_str)
        .map(str::to_string);
    let author_flair = d
        .get("author_flair_text")
        .and_then(Value::as_str)
        .map(scry_core::decode_html_entities)
        .filter(|s| !s.trim().is_empty());
    let permalink = d
        .get("permalink")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    Some(RedditComment {
        id,
        fullname,
        parent_id,
        author,
        body,
        score,
        created_utc,
        depth,
        is_submitter,
        stickied,
        distinguished,
        author_flair,
        permalink,
        inline_media,
    })
}

/// Extracts inline Giphy GIFs (`![gif](giphy|ID)` / `![gif](giphy|ID|downsized)`) and Reddit
/// comment `media_metadata` images/GIFs (`![img](media_id)`), returning cleaned body prose and the
/// deduplicated list of [`RedditInlineMedia`].
fn extract_comment_inline_media(
    raw_body: &str,
    media_metadata: Option<&Value>,
) -> (String, Vec<RedditInlineMedia>) {
    let mut media = Vec::new();
    let mut seen_ids = HashSet::new();

    // 1. Parse `comment.data.media_metadata` (Reddit-hosted inline images & GIFs + Giphy metadata).
    if let Some(meta_map) = media_metadata.and_then(Value::as_object) {
        for (media_id, meta) in meta_map {
            let s_obj = meta.get("s");
            let gif_url = s_obj
                .and_then(|s| s.get("gif"))
                .and_then(Value::as_str)
                .map(scry_core::decode_html_entities)
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
            let img_url = s_obj
                .and_then(|s| s.get("u"))
                .and_then(Value::as_str)
                .map(scry_core::decode_html_entities)
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
            let is_gif = gif_url.is_some()
                || meta
                    .get("e")
                    .and_then(Value::as_str)
                    .is_some_and(|e| e.eq_ignore_ascii_case("AnimatedImage"));
            let Some(url) = gif_url.or(img_url) else {
                continue;
            };
            let thumb_url = meta
                .get("p")
                .and_then(Value::as_array)
                .and_then(|arr| arr.last())
                .and_then(|p| p.get("u"))
                .and_then(Value::as_str)
                .map(scry_core::decode_html_entities)
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                .or_else(|| Some(url.clone()));
            let width = s_obj
                .and_then(|s| s.get("x"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let height = s_obj
                .and_then(|s| s.get("y"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            if seen_ids.insert(media_id.clone()) {
                media.push(RedditInlineMedia {
                    id: media_id.clone(),
                    url,
                    thumb_url,
                    is_gif,
                    width,
                    height,
                });
            }
        }
    }

    // 2. Scan for `![gif](giphy|<ID>...)` and `![img](<media_id>)` tokens in body prose,
    //    resolving Giphy IDs directly to `media.giphy.com` and stripping raw embed syntax.
    let mut cleaned = String::with_capacity(raw_body.len());
    let mut rest = raw_body;
    while let Some(pos) = rest.find("![") {
        cleaned.push_str(&rest[..pos]);
        let after_bang = &rest[pos + 2..];
        let Some(bracket_end) = after_bang.find("](") else {
            cleaned.push_str("![");
            rest = after_bang;
            continue;
        };
        let alt = &after_bang[..bracket_end];
        let after_paren = &after_bang[bracket_end + 2..];
        let Some(paren_end) = after_paren.find(')') else {
            cleaned.push_str("![");
            rest = after_bang;
            continue;
        };
        let target = after_paren[..paren_end].trim();
        let alt_lower = alt.trim().to_ascii_lowercase();

        if alt_lower == "gif"
            && let Some(giphy_spec) = target.strip_prefix("giphy|")
        {
            let giphy_id = giphy_spec.split('|').next().unwrap_or("").trim();
            if giphy_id.len() >= 4 && giphy_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                let key = format!("giphy|{giphy_id}");
                if seen_ids.insert(key.clone()) && !seen_ids.contains(giphy_id) {
                    media.push(RedditInlineMedia {
                        id: key,
                        url: format!("https://media.giphy.com/media/{giphy_id}/giphy.gif"),
                        thumb_url: Some(format!(
                            "https://media.giphy.com/media/{giphy_id}/200w.gif"
                        )),
                        is_gif: true,
                        width: None,
                        height: None,
                    });
                }
            }
            rest = &after_paren[paren_end + 1..];
            continue;
        }

        if (alt_lower == "img" || alt_lower == "gif") && seen_ids.contains(target) {
            // Already extracted from `media_metadata`; strip raw `![img](...)` token.
            rest = &after_paren[paren_end + 1..];
            continue;
        }

        // Preserve any unrelated markdown image syntax.
        let token_len = 2 + bracket_end + 2 + paren_end + 1;
        cleaned.push_str(&rest[pos..pos + token_len]);
        rest = &rest[pos + token_len..];
    }
    cleaned.push_str(rest);

    (cleaned.trim().to_string(), media)
}

/// Parses `/api/morechildren.json` `json.data.things` into nested [`RedditCommentNode`]s,
/// reconstructing parent-child hierarchy via `parent_id` and preserving nested `more` stubs.
pub fn parse_morechildren_things(root: &Value, base_depth: u16) -> Vec<RedditCommentNode> {
    let Some(things) = root
        .get("json")
        .and_then(|j| j.get("data"))
        .and_then(|d| d.get("things"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut nodes: Vec<(String, Option<String>, RedditCommentNode)> = Vec::new();
    for item in things {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
        let Some(d) = item.get("data") else {
            continue;
        };
        if kind == "t1"
            && let Some(comment) = parse_comment_data(d, base_depth)
        {
            let fullname = format!("t1_{}", comment.id);
            let parent = comment.parent_id.clone();
            nodes.push((
                fullname,
                Some(parent),
                RedditCommentNode::Comment {
                    comment,
                    replies: Vec::new(),
                },
            ));
        } else if kind == "more" {
            let id = d
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("_")
                .to_string();
            let parent_id = d
                .get("parent_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let count = d.get("count").and_then(Value::as_u64).unwrap_or(0);
            let children_ids: Vec<String> = d
                .get("children")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if !children_ids.is_empty() || count > 0 {
                let fullname = format!("more_{id}");
                nodes.push((
                    fullname,
                    Some(parent_id.clone()),
                    RedditCommentNode::More(RedditMoreStub {
                        id,
                        parent_id,
                        count,
                        depth: base_depth,
                        children_ids,
                    }),
                ));
            }
        }
    }

    // Reconstruct tree by attaching children to their parent node when present in this batch.
    fn insert_under_parent(
        forest: &mut [RedditCommentNode],
        parent_fullname: &str,
        mut child: RedditCommentNode,
    ) -> Option<RedditCommentNode> {
        for node in forest.iter_mut() {
            if let RedditCommentNode::Comment { comment, replies } = node {
                if format!("t1_{}", comment.id) == parent_fullname {
                    let child_depth = comment.depth.saturating_add(1);
                    set_node_depth(&mut child, child_depth);
                    replies.push(child);
                    return None;
                }
                child = insert_under_parent(replies, parent_fullname, child)?;
            }
        }
        Some(child)
    }

    fn set_node_depth(node: &mut RedditCommentNode, depth: u16) {
        match node {
            RedditCommentNode::Comment { comment, replies } => {
                comment.depth = depth;
                for r in replies {
                    set_node_depth(r, depth.saturating_add(1));
                }
            }
            RedditCommentNode::More(m) => {
                m.depth = depth;
            }
        }
    }

    let mut roots: Vec<RedditCommentNode> = Vec::new();
    for (_fullname, parent_opt, node) in nodes {
        if let Some(parent_id) = parent_opt {
            if let Some(unmatched) = insert_under_parent(&mut roots, &parent_id, node) {
                roots.push(unmatched);
            }
        } else {
            roots.push(node);
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_descendant_count_saturates_without_overflow() {
        let root = RedditCommentNode::Comment {
            comment: RedditComment {
                id: "c1".to_string(),
                fullname: "t1_c1".to_string(),
                parent_id: "t3_post".to_string(),
                author: "alice".to_string(),
                body: "hello".to_string(),
                score: 1,
                created_utc: 0,
                depth: 0,
                is_submitter: false,
                stickied: false,
                distinguished: None,
                author_flair: None,
                permalink: String::new(),
                inline_media: Vec::new(),
            },
            replies: vec![
                RedditCommentNode::More(RedditMoreStub {
                    id: "m1".to_string(),
                    parent_id: "t1_c1".to_string(),
                    depth: 1,
                    count: u64::MAX,
                    children_ids: Vec::new(),
                }),
                RedditCommentNode::More(RedditMoreStub {
                    id: "m2".to_string(),
                    parent_id: "t1_c1".to_string(),
                    depth: 1,
                    count: u64::MAX,
                    children_ids: Vec::new(),
                }),
            ],
        };
        assert!(root.total_descendant_count() >= 2);
    }
}
