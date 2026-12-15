//! Hacker News comment tree (`HnComment`, `HnCommentNode`, `HnCommentTree`) and projection helpers.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::route::HnThreadSort;
use super::story::HnStory;

/// A single Hacker News comment node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnComment {
    pub id: u64,
    pub parent_id: u64,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub created_utc: u64,
    #[serde(default)]
    pub text_html: String,
    #[serde(default)]
    pub dead: bool,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub depth: u16,
}

impl HnComment {
    /// Returns `true` if this comment is marked dead, flagged, or deleted.
    pub fn is_dead_or_deleted(&self) -> bool {
        self.dead || self.deleted || self.text_html.trim() == "[dead]" || self.text_html.trim() == "[flagged]"
    }

    /// Canonical Hacker News permalink for this comment.
    pub fn permalink_url(&self) -> String {
        format!("https://news.ycombinator.com/item?id={}", self.id)
    }
}

/// Recursive tree node pairing an [`HnComment`] with its ordered child replies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnCommentNode {
    pub comment: HnComment,
    #[serde(default)]
    pub children: Vec<HnCommentNode>,
}

impl HnCommentNode {
    /// Total number of descendant replies beneath this node.
    pub fn descendant_count(&self) -> usize {
        self.children
            .iter()
            .map(|c| 1 + c.descendant_count())
            .sum()
    }
}

/// Complete Hacker News discussion thread rooted at an [`HnStory`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnCommentTree {
    pub story: HnStory,
    #[serde(default)]
    pub roots: Vec<HnCommentNode>,
    pub fetched_at_unix: u64,
    /// `"algolia"` when hydrated in 1 request from Algolia, or `"firebase"` when hydrated via fallback.
    #[serde(default = "default_source")]
    pub source: String,
}

fn default_source() -> String {
    "algolia".to_string()
}

/// One projected comment row ready for `Flat` or `Threaded` stream rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HnFlatCommentRow {
    pub comment: HnComment,
    /// Visual nesting depth (`0` in `Flat` mode, clamped `depth` in `Threaded` mode).
    pub visual_depth: u16,
    /// ID of the immediate parent comment (`None` if replying directly to the story).
    pub parent_comment_id: Option<u64>,
    /// Author of the immediate parent comment (for `^ parent` pill display).
    pub parent_author: Option<String>,
    /// ID of the top-level root comment in this branch (`None` if this is itself a root comment).
    pub root_comment_id: Option<u64>,
    /// Number of hidden descendant comments when collapsed (or total children count).
    pub descendant_count: usize,
    /// Whether this comment is currently collapsed.
    pub is_collapsed: bool,
    /// Direct child comment IDs (for quick inline reply counts).
    pub child_ids: Vec<u64>,
}

impl HnCommentTree {
    /// Total number of comments in the tree (including nested replies).
    pub fn total_comment_count(&self) -> usize {
        fn count_nodes(nodes: &[HnCommentNode]) -> usize {
            nodes.iter().map(|n| 1 + count_nodes(&n.children)).sum()
        }
        count_nodes(&self.roots)
    }

    /// Projects the comment tree into an ordered list of [`HnFlatCommentRow`]s according to
    /// `flat_mode` (`Flat` vs `Threaded`), `sort`, `hide_dead`, and `collapsed_ids`.
    pub fn project_rows(
        &self,
        flat_mode: bool,
        sort: HnThreadSort,
        hide_dead: bool,
        collapsed_ids: &HashSet<u64>,
        max_indent_depth: u16,
    ) -> Vec<HnFlatCommentRow> {
        let mut author_by_id: HashMap<u64, String> = HashMap::new();
        fn index_authors(nodes: &[HnCommentNode], map: &mut HashMap<u64, String>) {
            for node in nodes {
                map.insert(node.comment.id, node.comment.author.clone());
                index_authors(&node.children, map);
            }
        }
        index_authors(&self.roots, &mut author_by_id);

        if flat_mode {
            let mut rows = Vec::new();
            #[allow(clippy::too_many_arguments)]
            fn collect_flat(
                nodes: &[HnCommentNode],
                story_id: u64,
                root_id: Option<u64>,
                hide_dead: bool,
                collapsed_ids: &HashSet<u64>,
                author_by_id: &HashMap<u64, String>,
                out: &mut Vec<HnFlatCommentRow>,
            ) {
                for node in nodes {
                    let is_root = root_id.is_none();
                    let branch_root = root_id.unwrap_or(node.comment.id);
                    let is_collapsed = collapsed_ids.contains(&node.comment.id);
                    if !(hide_dead && node.comment.is_dead_or_deleted()) {
                        let parent_comment_id = if node.comment.parent_id == story_id
                            || node.comment.parent_id == 0
                        {
                            None
                        } else {
                            Some(node.comment.parent_id)
                        };
                        let parent_author = parent_comment_id
                            .and_then(|pid| author_by_id.get(&pid).cloned())
                            .filter(|a| !a.is_empty());
                        let child_ids: Vec<u64> = node
                            .children
                            .iter()
                            .filter(|c| !(hide_dead && c.comment.is_dead_or_deleted()))
                            .map(|c| c.comment.id)
                            .collect();
                        out.push(HnFlatCommentRow {
                            comment: node.comment.clone(),
                            visual_depth: 0,
                            parent_comment_id,
                            parent_author,
                            root_comment_id: if is_root { None } else { Some(branch_root) },
                            descendant_count: node.descendant_count(),
                            is_collapsed,
                            child_ids,
                        });
                    }
                    if !is_collapsed {
                        collect_flat(
                            &node.children,
                            story_id,
                            Some(branch_root),
                            hide_dead,
                            collapsed_ids,
                            author_by_id,
                            out,
                        );
                    }
                }
            }
            collect_flat(
                &self.roots,
                self.story.id,
                None,
                hide_dead,
                collapsed_ids,
                &author_by_id,
                &mut rows,
            );
            match sort {
                HnThreadSort::HnOrder => {
                    // Chronological in Flat mode when HN Order is active? No — in Flat mode,
                    // Oldest is chronological ascending, Newest is descending, HN Order preserves
                    // tree DFS order (or we default Flat to Oldest? Let's keep HN Order = DFS,
                    // Oldest = created_utc asc, Newest = created_utc desc — and note user can switch!).
                    // Actually, Q9 specified: "Flat chronological default + Threaded toggle (v),
                    // toolbar sort (HN Order / Oldest / Newest)". So in Flat mode, Oldest sorts
                    // by created_utc asc, Newest by desc, HN Order by HN tree order (or created_utc asc when default).
                    // Keep explicit: HN Order = HN API order, Oldest = created_utc asc, Newest = created_utc desc.
                }
                HnThreadSort::Oldest => {
                    rows.sort_by_key(|r| (r.comment.created_utc, r.comment.id));
                }
                HnThreadSort::Newest => {
                    rows.sort_by(|a, b| {
                        b.comment
                            .created_utc
                            .cmp(&a.comment.created_utc)
                            .then_with(|| b.comment.id.cmp(&a.comment.id))
                    });
                }
            }
            rows
        } else {
            let mut rows = Vec::new();
            #[allow(clippy::too_many_arguments)]
            fn walk_threaded(
                nodes: &[HnCommentNode],
                story_id: u64,
                depth: u16,
                root_id: Option<u64>,
                sort: HnThreadSort,
                hide_dead: bool,
                collapsed_ids: &HashSet<u64>,
                max_indent_depth: u16,
                author_by_id: &HashMap<u64, String>,
                out: &mut Vec<HnFlatCommentRow>,
            ) {
                let mut indices: Vec<usize> = (0..nodes.len()).collect();
                match sort {
                    HnThreadSort::HnOrder => {}
                    HnThreadSort::Oldest => {
                        indices.sort_by_key(|&i| (nodes[i].comment.created_utc, nodes[i].comment.id));
                    }
                    HnThreadSort::Newest => {
                        indices.sort_by(|&a, &b| {
                            nodes[b]
                                .comment
                                .created_utc
                                .cmp(&nodes[a].comment.created_utc)
                                .then_with(|| nodes[b].comment.id.cmp(&nodes[a].comment.id))
                        });
                    }
                }
                for idx in indices {
                    let node = &nodes[idx];
                    if hide_dead && node.comment.is_dead_or_deleted() {
                        continue;
                    }
                    let is_root = root_id.is_none();
                    let branch_root = root_id.unwrap_or(node.comment.id);
                    let is_collapsed = collapsed_ids.contains(&node.comment.id);
                    let parent_comment_id = if node.comment.parent_id == story_id
                        || node.comment.parent_id == 0
                    {
                        None
                    } else {
                        Some(node.comment.parent_id)
                    };
                    let parent_author = parent_comment_id
                        .and_then(|pid| author_by_id.get(&pid).cloned())
                        .filter(|a| !a.is_empty());
                    let child_ids: Vec<u64> = node
                        .children
                        .iter()
                        .filter(|c| !(hide_dead && c.comment.is_dead_or_deleted()))
                        .map(|c| c.comment.id)
                        .collect();
                    out.push(HnFlatCommentRow {
                        comment: node.comment.clone(),
                        visual_depth: depth.min(max_indent_depth),
                        parent_comment_id,
                        parent_author,
                        root_comment_id: if is_root { None } else { Some(branch_root) },
                        descendant_count: node.descendant_count(),
                        is_collapsed,
                        child_ids,
                    });
                    if !is_collapsed {
                        walk_threaded(
                            &node.children,
                            story_id,
                            depth.saturating_add(1),
                            Some(branch_root),
                            sort,
                            hide_dead,
                            collapsed_ids,
                            max_indent_depth,
                            author_by_id,
                            out,
                        );
                    }
                }
            }
            walk_threaded(
                &self.roots,
                self.story.id,
                0,
                None,
                sort,
                hide_dead,
                collapsed_ids,
                max_indent_depth,
                &author_by_id,
                &mut rows,
            );
            rows
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tree() -> HnCommentTree {
        HnCommentTree {
            story: HnStory {
                id: 100,
                title: "Test Story".to_string(),
                author: "op".to_string(),
                score: 42,
                descendants: 3,
                created_utc: 1000,
                url: Some("https://example.com".to_string()),
                domain: Some("example.com".to_string()),
                text_html: None,
                item_type: "story".to_string(),
                dead: false,
                deleted: false,
                kids: vec![101, 103],
            },
            roots: vec![
                HnCommentNode {
                    comment: HnComment {
                        id: 101,
                        parent_id: 100,
                        author: "alice".to_string(),
                        created_utc: 1020,
                        text_html: "Root comment".to_string(),
                        dead: false,
                        deleted: false,
                        depth: 0,
                    },
                    children: vec![HnCommentNode {
                        comment: HnComment {
                            id: 102,
                            parent_id: 101,
                            author: "bob".to_string(),
                            created_utc: 1030,
                            text_html: "Child reply".to_string(),
                            dead: false,
                            deleted: false,
                            depth: 1,
                        },
                        children: Vec::new(),
                    }],
                },
                HnCommentNode {
                    comment: HnComment {
                        id: 103,
                        parent_id: 100,
                        author: "deaduser".to_string(),
                        created_utc: 1010,
                        text_html: "[dead]".to_string(),
                        dead: true,
                        deleted: false,
                        depth: 0,
                    },
                    children: Vec::new(),
                },
            ],
            fetched_at_unix: 2000,
            source: "algolia".to_string(),
        }
    }

    #[test]
    fn projects_flat_and_threaded_with_dead_filter_and_collapse() {
        let tree = sample_tree();
        let empty = HashSet::new();

        // Hide dead = true -> 2 rows
        let flat = tree.project_rows(true, HnThreadSort::Oldest, true, &empty, 8);
        assert_eq!(flat.len(), 2);
        assert_eq!(flat[0].comment.id, 101);
        assert_eq!(flat[1].comment.id, 102);
        assert_eq!(flat[1].parent_comment_id, Some(101));
        assert_eq!(flat[1].parent_author.as_deref(), Some("alice"));
        assert_eq!(flat[1].root_comment_id, Some(101));
        assert_eq!(flat[1].visual_depth, 0);

        // Hide dead = false -> 3 rows, Oldest puts 103 (1010) first
        let flat_all = tree.project_rows(true, HnThreadSort::Oldest, false, &empty, 8);
        assert_eq!(flat_all.len(), 3);
        assert_eq!(flat_all[0].comment.id, 103);

        // Threaded with 101 collapsed -> only 101 visible
        let mut collapsed = HashSet::new();
        collapsed.insert(101);
        let threaded = tree.project_rows(false, HnThreadSort::HnOrder, true, &collapsed, 8);
        assert_eq!(threaded.len(), 1);
        assert!(threaded[0].is_collapsed);
        assert_eq!(threaded[0].descendant_count, 1);
    }
}
