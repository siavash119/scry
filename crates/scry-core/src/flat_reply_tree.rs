//! Generic inline flat-mode reply expansion (`FlatReplyTree<Id>`) and recursive nested card
//! projection (`NestedCardNode<T>`) shared by standard site plugins (`Forum`, `HN`, `Reddit`, ...).
//!
//! Each plugin supplies its own identifier type (`u64` for HN/Forum, `String` for Reddit) and
//! card specification `T`, while `scry-core` owns:
//! - path-keyed expand/collapse state with automatic descendant pruning,
//! - bounded cycle-safe full-subtree BFS expansion (`L`),
//! - deterministic order-independent cache invalidation hashing,
//! - pre-order `(item_key, raw_depth, T)` forest folding into `NestedCardNode<T>`, and
//! - bottom-up nested card width resolution via `scry_core::compute_nested_card_outer_width`.

use std::collections::{HashSet, VecDeque};
use std::hash::{Hash, Hasher};

use crate::{
    CardPadding, CardWidthMode, DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES,
    DEFAULT_MAX_INLINE_REPLY_DEPTH, NestedCardWidthTree, child_nested_avail_width,
    compute_nested_card_outer_width,
};

/// Result of toggling inline replies at a single path in [`FlatReplyTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlatReplyToggleOutcome {
    /// Replies beneath the target path are now expanded.
    Expanded,
    /// Replies beneath the target path (and any expanded descendants) were collapsed.
    Collapsed,
    /// No state changed (empty path, depth cap reached, or target had no expandable replies).
    Unchanged,
}

impl FlatReplyToggleOutcome {
    /// Returns `true` when the path is now expanded.
    pub fn is_expanded(self) -> bool {
        self == Self::Expanded
    }

    /// Returns `true` when the tree's expanded set changed (either expanded or collapsed).
    pub fn changed(self) -> bool {
        self != Self::Unchanged
    }
}

/// Generic path-keyed inline reply expansion tree for Flat comment/post views.
///
/// Tracks which ancestor chains (`Vec<Id>`) currently have their direct replies expanded inline
/// beneath the parent card (`c`, `C`, `L`). Works identically with integer IDs (`u64`) and string
/// IDs (`String`).
#[derive(Debug, Clone)]
pub struct FlatReplyTree<Id: Eq + Hash + Clone> {
    expanded: HashSet<Vec<Id>>,
    max_depth: usize,
}

impl<Id: Eq + Hash + Clone> Default for FlatReplyTree<Id> {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_INLINE_REPLY_DEPTH)
    }
}

impl<Id: Eq + Hash + Clone> FlatReplyTree<Id> {
    /// Creates an empty [`FlatReplyTree`] with the given maximum nesting path length.
    pub fn new(max_depth: usize) -> Self {
        Self {
            expanded: HashSet::new(),
            max_depth: max_depth.max(1),
        }
    }

    /// Returns the configured maximum inline nesting depth.
    pub fn max_depth(&self) -> usize {
        self.max_depth
    }

    /// Returns `true` when no inline reply paths are expanded.
    pub fn is_empty(&self) -> bool {
        self.expanded.is_empty()
    }

    /// Returns the number of expanded inline reply paths.
    pub fn len(&self) -> usize {
        self.expanded.len()
    }

    /// Collapses all expanded inline reply paths.
    pub fn clear(&mut self) {
        self.expanded.clear();
    }

    /// Returns `true` if `path` currently has its direct replies expanded.
    pub fn is_expanded(&self, path: &[Id]) -> bool {
        self.expanded.contains(path)
    }

    /// Alias for [`Self::is_expanded`] for ergonomic set-style lookups.
    pub fn contains(&self, path: &[Id]) -> bool {
        self.expanded.contains(path)
    }

    /// Inserts `path` into the expanded set, returning `true` if it was newly inserted.
    pub fn insert(&mut self, path: Vec<Id>) -> bool {
        if path.is_empty() || path.len() >= self.max_depth {
            return false;
        }
        self.expanded.insert(path)
    }

    /// Removes `path` and any deeper descendant paths beneath `path`.
    /// Returns `true` if `path` was previously expanded.
    pub fn collapse_path(&mut self, path: &[Id]) -> bool {
        if self.expanded.remove(path) {
            self.expanded
                .retain(|p| !(p.len() > path.len() && p.starts_with(path)));
            true
        } else {
            false
        }
    }

    /// Iterates over all currently expanded paths.
    pub fn iter(&self) -> impl Iterator<Item = &Vec<Id>> {
        self.expanded.iter()
    }

    /// Returns a deterministic, iteration-order-independent hash of all expanded paths for
    /// frontend view-cache invalidation.
    pub fn state_hash(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.expanded.len().hash(&mut h);
        let xor: u64 = self.expanded.iter().fold(0u64, |acc, path| {
            let mut ph = std::collections::hash_map::DefaultHasher::new();
            path.hash(&mut ph);
            acc ^ ph.finish()
        });
        xor.hash(&mut h);
        h.finish()
    }

    /// Toggles inline replies at `path` (`c`).
    ///
    /// - If `path` is already expanded, removes `path` and prunes all deeper expanded descendants
    ///   beneath `path`, returning [`FlatReplyToggleOutcome::Collapsed`].
    /// - Otherwise invokes `can_expand(&path)`; if `true`, inserts `path` and returns
    ///   [`FlatReplyToggleOutcome::Expanded`].
    pub fn toggle_at_path(
        &mut self,
        path: Vec<Id>,
        can_expand: impl FnOnce(&[Id]) -> bool,
    ) -> FlatReplyToggleOutcome {
        if path.is_empty() || path.len() >= self.max_depth {
            return FlatReplyToggleOutcome::Unchanged;
        }
        if self.collapse_path(&path) {
            return FlatReplyToggleOutcome::Collapsed;
        }
        if !can_expand(&path) {
            return FlatReplyToggleOutcome::Unchanged;
        }
        self.expanded.insert(path);
        FlatReplyToggleOutcome::Expanded
    }

    /// Collapses all expanded inline replies if any are open (`C`); otherwise expands direct
    /// replies on every root ID in `root_ids`.
    ///
    /// Returns `true` if roots were expanded, `false` if collapsed (or `root_ids` was empty).
    pub fn toggle_all_roots(&mut self, root_ids: impl IntoIterator<Item = Id>) -> bool {
        if !self.expanded.is_empty() {
            self.expanded.clear();
            return false;
        }
        let mut expanded_any = false;
        for id in root_ids {
            if self.insert(vec![id]) {
                expanded_any = true;
            }
        }
        expanded_any
    }

    /// Recursively expands all locally-loaded replies beneath `start_path` (`L`), bounded by
    /// `self.max_depth` and `DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES`, and immune to reference
    /// cycles (`!path.contains(&child_id)`).
    ///
    /// `children_of(&path)` returns the direct expandable child IDs for `path` (or an empty `Vec`
    /// if the node has no visible replies or is stubbed).
    ///
    /// Returns the number of newly expanded reply nodes/paths added.
    pub fn expand_full_subtree(
        &mut self,
        start_path: Vec<Id>,
        mut children_of: impl FnMut(&[Id]) -> Vec<Id>,
    ) -> usize {
        if start_path.is_empty() || start_path.len() >= self.max_depth {
            return 0;
        }
        let mut queue: VecDeque<Vec<Id>> = VecDeque::new();
        let mut seen_child_ids: HashSet<Id> = HashSet::new();
        queue.push_back(start_path);
        let mut newly_added = 0usize;

        while let Some(path) = queue.pop_front() {
            if newly_added >= DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES {
                break;
            }
            if path.len() >= self.max_depth {
                continue;
            }
            let children = children_of(&path);
            if children.is_empty() {
                continue;
            }
            let was_new_parent = self.expanded.insert(path.clone());
            for child_id in children {
                if newly_added >= DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES {
                    break;
                }
                if path.contains(&child_id) {
                    continue;
                }
                if was_new_parent && seen_child_ids.insert(child_id.clone()) {
                    newly_added = newly_added.saturating_add(1);
                }
                let mut child_path = path.clone();
                child_path.push(child_id);
                queue.push_back(child_path);
            }
        }
        newly_added
    }
}

/// Generic recursive nested card node rendered inside its parent card's nested reply rail in
/// frontend views.
///
/// Preserves each node's exact pre-order `card_idx` and `item_key` so keyboard focus (`j`/`k`),
/// jump-back, selection, and click-to-focus remain 1-to-1 with the flat card list.
#[derive(Debug, Clone)]
pub struct NestedCardNode<T> {
    pub item_key: u64,
    pub card_idx: usize,
    pub spec: T,
    pub raw_depth: u16,
    pub children: Vec<NestedCardNode<T>>,
}

impl<T> NestedCardNode<T> {
    /// Maximum descendant nesting depth beneath this node (`0` for a leaf card).
    pub fn max_descendant_depth(&self) -> u16 {
        self.children
            .iter()
            .map(|c| 1u16.saturating_add(c.max_descendant_depth()))
            .max()
            .unwrap_or(0)
    }

    /// Total number of nodes in this subtree including `self`.
    pub fn total_node_count(&self) -> usize {
        1 + self
            .children
            .iter()
            .map(Self::total_node_count)
            .sum::<usize>()
    }
}

/// Folds pre-order `(card_idx, item_key, raw_depth, spec)` tuples into a recursive forest of
/// [`NestedCardNode<T>`], preserving every card's exact `card_idx` and `item_key`.
pub fn build_nested_card_tree<T>(
    cards: impl IntoIterator<Item = (usize, u64, u16, T)>,
) -> Vec<NestedCardNode<T>> {
    let mut roots: Vec<NestedCardNode<T>> = Vec::new();
    let mut stack: Vec<NestedCardNode<T>> = Vec::new();

    for (card_idx, item_key, raw_depth, spec) in cards {
        let node = NestedCardNode {
            item_key,
            card_idx,
            spec,
            raw_depth,
            children: Vec::new(),
        };
        while let Some(top) = stack.last() {
            if top.raw_depth >= node.raw_depth {
                if let Some(finished) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            } else {
                break;
            }
        }
        stack.push(node);
    }

    while let Some(finished) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }
    roots
}

/// Resolves outer card widths bottom-up for a recursive [`NestedCardNode<T>`] subtree so parent
/// cards automatically expand to enclose their widest indented nested child card while respecting
/// `Expand`, `Fixed`, and `Tight` modes.
#[allow(clippy::too_many_arguments)]
pub fn resolve_nested_card_tree_widths<T>(
    root: &NestedCardNode<T>,
    stream_avail_w: f32,
    max_visual_depth: u16,
    root_padding: CardPadding,
    nested_padding: CardPadding,
    root_rail_overhead: f32,
    nested_rail_overhead: f32,
    width_mode_of: &impl Fn(&T) -> CardWidthMode,
    max_width_of: &impl Fn(&T) -> f32,
    measure_tight: &impl Fn(&T, CardPadding, f32) -> f32,
) -> NestedCardWidthTree {
    #[allow(clippy::too_many_arguments)]
    fn resolve_rec<T>(
        node: &NestedCardNode<T>,
        visual_depth: u16,
        max_visual_depth: u16,
        avail_w: f32,
        root_padding: CardPadding,
        nested_padding: CardPadding,
        root_rail_overhead: f32,
        nested_rail_overhead: f32,
        width_mode_of: &impl Fn(&T) -> CardWidthMode,
        max_width_of: &impl Fn(&T) -> f32,
        measure_tight: &impl Fn(&T, CardPadding, f32) -> f32,
    ) -> NestedCardWidthTree {
        let is_nested = visual_depth > 0;
        let padding = if is_nested {
            nested_padding
        } else {
            root_padding
        };
        let rail_overhead = if is_nested {
            nested_rail_overhead
        } else {
            root_rail_overhead
        };
        let can_indent = visual_depth < max_visual_depth;
        let child_avail = if can_indent {
            child_nested_avail_width(avail_w, rail_overhead)
        } else {
            avail_w
        };
        let children: Vec<NestedCardWidthTree> = if can_indent {
            node.children
                .iter()
                .map(|c| {
                    resolve_rec(
                        c,
                        visual_depth.saturating_add(1),
                        max_visual_depth,
                        child_avail,
                        root_padding,
                        nested_padding,
                        root_rail_overhead,
                        nested_rail_overhead,
                        width_mode_of,
                        max_width_of,
                        measure_tight,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let max_child_outer = children
            .iter()
            .map(|c| c.outer_width)
            .fold(0.0_f32, f32::max);
        let width_mode = width_mode_of(&node.spec);
        let own_tight_w = if width_mode == CardWidthMode::Tight {
            measure_tight(&node.spec, padding, avail_w)
        } else {
            0.0
        };
        let own_max = max_width_of(&node.spec);
        let child_overhead = if children.is_empty() {
            0.0
        } else {
            rail_overhead
        };
        let child_needed = if max_child_outer > 0.0 && !children.is_empty() {
            max_child_outer + child_overhead
        } else {
            0.0
        };
        let eff_max = if own_max > 0.0 && child_needed > own_max {
            child_needed
        } else {
            own_max
        };
        let outer_width = compute_nested_card_outer_width(
            width_mode,
            eff_max,
            avail_w,
            own_tight_w,
            max_child_outer,
            child_overhead,
        );
        NestedCardWidthTree {
            outer_width,
            children,
        }
    }

    resolve_rec(
        root,
        0,
        max_visual_depth,
        stream_avail_w,
        root_padding,
        nested_padding,
        root_rail_overhead,
        nested_rail_overhead,
        width_mode_of,
        max_width_of,
        measure_tight,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_prunes_descendants_and_respects_depth_cap() {
        let mut tree: FlatReplyTree<u64> = FlatReplyTree::new(4);
        assert!(tree.is_empty());

        // Expand [1], then [1, 2], then [1, 2, 3].
        assert_eq!(
            tree.toggle_at_path(vec![1], |_| true),
            FlatReplyToggleOutcome::Expanded
        );
        assert_eq!(
            tree.toggle_at_path(vec![1, 2], |_| true),
            FlatReplyToggleOutcome::Expanded
        );
        assert_eq!(
            tree.toggle_at_path(vec![1, 2, 3], |_| true),
            FlatReplyToggleOutcome::Expanded
        );
        // Depth 4 hits max_depth == 4 -> Unchanged.
        assert_eq!(
            tree.toggle_at_path(vec![1, 2, 3, 4], |_| true),
            FlatReplyToggleOutcome::Unchanged
        );
        assert_eq!(tree.len(), 3);

        // Collapsing [1] must also prune [1, 2] and [1, 2, 3].
        assert_eq!(
            tree.toggle_at_path(vec![1], |_| true),
            FlatReplyToggleOutcome::Collapsed
        );
        assert!(tree.is_empty());
    }

    #[test]
    fn state_hash_is_order_independent() {
        let mut a: FlatReplyTree<String> = FlatReplyTree::new(8);
        a.insert(vec!["c1".to_string()]);
        a.insert(vec!["c2".to_string(), "c3".to_string()]);

        let mut b: FlatReplyTree<String> = FlatReplyTree::new(8);
        b.insert(vec!["c2".to_string(), "c3".to_string()]);
        b.insert(vec!["c1".to_string()]);

        assert_eq!(a.state_hash(), b.state_hash());
    }

    #[test]
    fn expand_full_subtree_prevents_cycles_and_enforces_cap() {
        let mut tree: FlatReplyTree<u64> = FlatReplyTree::new(8);
        // Cycle: 1 -> 2 -> 1
        let added = tree.expand_full_subtree(vec![1], |path| match path.last() {
            Some(1) => vec![2],
            Some(2) => vec![1],
            _ => vec![],
        });
        assert_eq!(added, 1);
        assert!(tree.is_expanded(&[1]));
        assert!(!tree.is_expanded(&[1, 2, 1]));

        // Wide fanout exceeding DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES.
        let mut wide: FlatReplyTree<u64> = FlatReplyTree::new(8);
        let added_wide = wide.expand_full_subtree(vec![1000], |path| {
            if path.len() == 1 {
                (1..=500).collect()
            } else {
                vec![]
            }
        });
        assert_eq!(added_wide, DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES);
    }

    #[test]
    fn build_nested_card_tree_folds_depths_and_resolves_widths() {
        let flat = vec![
            (0usize, 1u64, 0u16, 300.0_f32),
            (1, 2, 1, 500.0),
            (2, 3, 2, 260.0),
            (3, 4, 0, 280.0),
        ];
        let roots = build_nested_card_tree(flat);
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0].card_idx, 0);
        assert_eq!(roots[0].children.len(), 1);
        assert_eq!(roots[0].children[0].card_idx, 1);
        assert_eq!(roots[0].children[0].children.len(), 1);
        assert_eq!(roots[0].children[0].children[0].card_idx, 2);
        assert_eq!(roots[0].max_descendant_depth(), 2);
        assert_eq!(roots[0].total_node_count(), 3);
        assert_eq!(roots[1].card_idx, 3);

        let widths = resolve_nested_card_tree_widths(
            &roots[0],
            1200.0,
            6,
            CardPadding::default(),
            CardPadding::default(),
            36.0,
            32.0,
            &|_| CardWidthMode::Tight,
            &|_| 900.0,
            &|&tight_w, _, _| tight_w,
        );
        // Root must expand to enclose its 500px child + 36px rail overhead.
        assert!(widths.outer_width >= 536.0, "got {}", widths.outer_width);
    }
}
