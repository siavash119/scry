//! Toolkit-free inline recursive reply, parent, and quote nesting model & tree projector for
//! `XPlugin`, mirroring `ChanPlugin`'s `NestedReplyPath` workflow (`c` / `C`, `J` / `K`, `d`,
//! clickable `Replies:` backlink pills, and `↩ Replying to @handle` inline expansion).

use std::collections::{HashMap, HashSet};

use crate::core::XTabState;
use crate::model::post::{
    ConversationDisplayMode, ConversationThreadData, MAX_X_NESTED_DEPTH, XNestedPath, XPost,
    XSubKey,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XReplyBacklink {
    pub status_id: u64,
    pub author_handle: String,
    pub is_quote: bool,
}

#[derive(Debug, Clone)]
pub struct ProjectedXNestedNode {
    pub parent_path: XNestedPath,
    pub path: XNestedPath,
    pub status_id: u64,
    pub post: Option<XPost>,
    pub is_loading: bool,
    pub backlinks: Vec<XReplyBacklink>,
    pub children: Vec<ProjectedXNestedNode>,
}

/// Collects all reply status IDs in `thread` that were written strictly before the OP (along with
/// any transitive replies to those pre-OP platform ad posts).
pub fn collect_pre_op_hidden_ids(thread: &ConversationThreadData) -> HashSet<u64> {
    let mut hidden = HashSet::new();
    for (rep, _) in &thread.replies {
        if thread.is_post_written_before_op(rep) {
            hidden.insert(rep.status_id);
        }
    }
    if hidden.is_empty() {
        return hidden;
    }
    loop {
        let mut grew = false;
        for (rep, _) in &thread.replies {
            if !hidden.contains(&rep.status_id)
                && rep
                    .in_reply_to_status_id
                    .is_some_and(|pid| hidden.contains(&pid))
            {
                hidden.insert(rep.status_id);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    hidden
}

/// Collects every known [`XPost`] in `tab` (`thread`, `timeline`, `inline_resolved_posts`, and
/// embedded `quoted_post`s) keyed by `status_id`, plus an ordered backlink map
/// `target_status_id -> Vec<XReplyBacklink>`.
pub fn build_tab_reply_index(
    tab: &XTabState,
) -> (HashMap<u64, XPost>, HashMap<u64, Vec<XReplyBacklink>>) {
    build_tab_reply_index_filtered(tab, false)
}

pub fn build_tab_reply_index_filtered(
    tab: &XTabState,
    hide_posts_before_op: bool,
) -> (HashMap<u64, XPost>, HashMap<u64, Vec<XReplyBacklink>>) {
    let pre_op_hidden = if hide_posts_before_op {
        tab.thread
            .as_ref()
            .map(collect_pre_op_hidden_ids)
            .unwrap_or_default()
    } else {
        HashSet::new()
    };
    let mut by_id: HashMap<u64, XPost> = HashMap::new();
    let mut ordered_posts: Vec<XPost> = Vec::new();

    let mut register = |p: &XPost| {
        if p.status_id != 0
            && !p.is_tombstone
            && !pre_op_hidden.contains(&p.status_id)
            && !by_id.contains_key(&p.status_id)
        {
            by_id.insert(p.status_id, p.clone());
            ordered_posts.push(p.clone());
        }
        if let Some(ref qp) = p.quoted_post
            && qp.status_id != 0
            && !qp.is_tombstone
            && !by_id.contains_key(&qp.status_id)
        {
            by_id.insert(qp.status_id, (**qp).clone());
            ordered_posts.push((**qp).clone());
        }
    };

    if let Some(ref th) = tab.thread {
        for anc in &th.ancestors {
            register(anc);
        }
        if let Some(ref fp) = th.focal_post {
            register(fp);
        }
        for (rp, _) in &th.replies {
            register(rp);
        }
    }
    if let Some(ref tl) = tab.timeline {
        for p in &tl.posts {
            register(p);
        }
    }
    let mut extra_ids: Vec<u64> = tab.inline_resolved_posts.keys().copied().collect();
    extra_ids.sort_unstable();
    for sid in extra_ids {
        if let Some(p) = tab.inline_resolved_posts.get(&sid) {
            register(p);
        }
    }

    ordered_posts.sort_by(|a, b| {
        a.created_at_unix
            .cmp(&b.created_at_unix)
            .then_with(|| a.status_id.cmp(&b.status_id))
    });

    let mut backlinks: HashMap<u64, Vec<XReplyBacklink>> = HashMap::new();
    for post in &ordered_posts {
        if let Some(parent_id) = post.in_reply_to_status_id
            && parent_id != 0
            && parent_id != post.status_id
        {
            let entry = backlinks.entry(parent_id).or_default();
            if !entry.iter().any(|b| b.status_id == post.status_id) {
                entry.push(XReplyBacklink {
                    status_id: post.status_id,
                    author_handle: post.author.handle.clone(),
                    is_quote: false,
                });
            }
        }
        if let Some(ref qp) = post.quoted_post
            && qp.status_id != 0
            && qp.status_id != post.status_id
        {
            let entry = backlinks.entry(qp.status_id).or_default();
            if !entry.iter().any(|b| b.status_id == post.status_id) {
                entry.push(XReplyBacklink {
                    status_id: post.status_id,
                    author_handle: post.author.handle.clone(),
                    is_quote: true,
                });
            }
        }
    }

    (by_id, backlinks)
}

/// Returns all direct nestable status IDs for `post` at `path` (outgoing `in_reply_to_status_id`,
/// outgoing `quoted_post`, plus incoming `Replies:` backlinks), excluding any IDs already on `path`.
pub fn direct_nestable_targets_for_post(
    post: &XPost,
    path: &XNestedPath,
    backlinks_map: &HashMap<u64, Vec<XReplyBacklink>>,
) -> Vec<u64> {
    if usize::from(path.len) >= MAX_X_NESTED_DEPTH {
        return Vec::new();
    }
    let mut targets = Vec::new();
    let mut seen = HashSet::new();

    if let Some(parent_id) = post.in_reply_to_status_id
        && parent_id != 0
        && !path.contains(parent_id)
        && seen.insert(parent_id)
    {
        targets.push(parent_id);
    }
    if let Some(ref qp) = post.quoted_post
        && qp.status_id != 0
        && !path.contains(qp.status_id)
        && seen.insert(qp.status_id)
    {
        targets.push(qp.status_id);
    }
    if let Some(incoming) = backlinks_map.get(&post.status_id) {
        for bl in incoming {
            if bl.status_id != 0 && !path.contains(bl.status_id) && seen.insert(bl.status_id) {
                targets.push(bl.status_id);
            }
        }
    }
    targets
}

/// Recursively projects the active inline nested reply tree rooted at `root_status_id`.
pub fn project_x_nested_replies(
    tab: &XTabState,
    root_status_id: u64,
    by_id: &HashMap<u64, XPost>,
    backlinks_map: &HashMap<u64, Vec<XReplyBacklink>>,
) -> Vec<ProjectedXNestedNode> {
    let root_path = XNestedPath::root(root_status_id);
    project_children_for_path(tab, root_path, by_id, backlinks_map)
}

fn project_children_for_path(
    tab: &XTabState,
    parent_path: XNestedPath,
    by_id: &HashMap<u64, XPost>,
    backlinks_map: &HashMap<u64, Vec<XReplyBacklink>>,
) -> Vec<ProjectedXNestedNode> {
    if usize::from(parent_path.len) >= MAX_X_NESTED_DEPTH {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen_at_level = HashSet::new();
    for &(ref p_path, target_sid) in &tab.nested_expansions {
        if *p_path != parent_path || !seen_at_level.insert(target_sid) {
            continue;
        }
        let Some(child_path) = parent_path.push(target_sid) else {
            continue;
        };
        let post_opt = by_id.get(&target_sid).cloned();
        let is_loading = post_opt.is_none()
            && (tab.loading_inline_threads.contains(&target_sid)
                || tab.loading_inline_threads.contains(&parent_path.leaf_id()));
        let child_backlinks = backlinks_map.get(&target_sid).cloned().unwrap_or_default();
        let children = project_children_for_path(tab, child_path, by_id, backlinks_map);
        out.push(ProjectedXNestedNode {
            parent_path,
            path: child_path,
            status_id: target_sid,
            post: post_opt,
            is_loading,
            backlinks: child_backlinks,
            children,
        });
    }
    out
}

/// Collects all expanded [`XNestedPath`]s under `root_status_id` in pre-order depth-first traversal
/// order for `J` / `K` keyboard stepping.
pub fn collect_dfs_nested_paths(tab: &XTabState, root_status_id: u64) -> Vec<XNestedPath> {
    fn walk(
        parent_path: XNestedPath,
        expansions: &[(XNestedPath, u64)],
        out: &mut Vec<XNestedPath>,
    ) {
        if usize::from(parent_path.len) >= MAX_X_NESTED_DEPTH {
            return;
        }
        let mut seen = HashSet::new();
        for &(ref p, target_sid) in expansions {
            if *p == parent_path
                && seen.insert(target_sid)
                && let Some(child_path) = parent_path.push(target_sid)
            {
                out.push(child_path);
                walk(child_path, expansions, out);
            }
        }
    }

    let mut out = Vec::new();
    walk(
        XNestedPath::root(root_status_id),
        &tab.nested_expansions,
        &mut out,
    );
    out
}

/// Toggles a single `(parent_path, target_status_id)` inline nested post. Returns `true` if newly
/// expanded, or `false` if collapsed (removing any deeper descendants under `child_path`).
pub fn toggle_single_nested_target(
    tab: &mut XTabState,
    parent_path: XNestedPath,
    target_status_id: u64,
) -> bool {
    let Some(child_path) = parent_path.push(target_status_id) else {
        return false;
    };
    let exists = tab
        .nested_expansions
        .iter()
        .any(|&(p, sid)| p == parent_path && sid == target_status_id);
    if exists {
        tab.user_collapsed_nested
            .insert((parent_path, target_status_id));
        tab.nested_expansions.retain(|&(p, sid)| {
            !((p == parent_path && sid == target_status_id) || p.starts_with(&child_path))
        });
        if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
            && path.starts_with(&child_path)
        {
            tab.stream.sub_focus = if parent_path.len > 1 {
                Some(XSubKey::NestedPost {
                    path: parent_path,
                    media_tile: None,
                })
            } else {
                None
            };
        }
        false
    } else {
        tab.user_collapsed_nested
            .remove(&(parent_path, target_status_id));
        tab.nested_expansions.push((parent_path, target_status_id));
        true
    }
}

/// Toggles all direct nestable targets (`in_reply_to`, `quoted_post`, and incoming `Replies:`)
/// beneath `target_path`. Returns `(expanded_any, needs_remote_fetch_for_status_id)`.
pub fn toggle_all_nested_under_path(
    tab: &mut XTabState,
    target_path: XNestedPath,
) -> (bool, Option<u64>) {
    let (by_id, backlinks_map) = build_tab_reply_index(tab);
    let leaf_sid = target_path.leaf_id();
    let existing_children: Vec<u64> = tab
        .nested_expansions
        .iter()
        .filter(|&&(p, _)| p == target_path)
        .map(|&(_, sid)| sid)
        .collect();

    if !existing_children.is_empty() {
        for &sid in &existing_children {
            tab.user_collapsed_nested.insert((target_path, sid));
        }
        tab.nested_expansions
            .retain(|&(p, _)| !p.starts_with(&target_path));
        if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
            && path != target_path
            && path.starts_with(&target_path)
        {
            tab.stream.sub_focus = if target_path.len > 1 {
                Some(XSubKey::NestedPost {
                    path: target_path,
                    media_tile: None,
                })
            } else {
                None
            };
        }
        return (false, None);
    }

    let Some(post) = by_id.get(&leaf_sid) else {
        return (false, Some(leaf_sid));
    };

    let targets = direct_nestable_targets_for_post(post, &target_path, &backlinks_map);
    let mut added_any = false;
    let mut missing_fetch_sid: Option<u64> = None;

    for t_sid in &targets {
        if target_path.push(*t_sid).is_some() {
            tab.user_collapsed_nested.remove(&(target_path, *t_sid));
            tab.nested_expansions.push((target_path, *t_sid));
            added_any = true;
            if !by_id.contains_key(t_sid) && missing_fetch_sid.is_none() {
                missing_fetch_sid = Some(*t_sid);
            }
        }
    }

    if post.reply_count > 0 && !backlinks_map.contains_key(&leaf_sid) {
        missing_fetch_sid = Some(leaf_sid);
    }

    (added_any, missing_fetch_sid)
}

/// Closes `target_path` (where `target_path.len >= 2`) and advances `tab.stream.sub_focus` to the
/// next sibling, previous sibling, parent nested card, or `None` (`ChanPlugin` `d` behavior).
pub fn unnest_at_path_and_advance_focus(tab: &mut XTabState, target_path: XNestedPath) -> bool {
    let Some(parent_path) = target_path.parent() else {
        return false;
    };
    let leaf_sid = target_path.leaf_id();
    let siblings: Vec<u64> = tab
        .nested_expansions
        .iter()
        .filter(|&&(p, _)| p == parent_path)
        .map(|&(_, sid)| sid)
        .collect();
    let Some(sib_pos) = siblings.iter().position(|&sid| sid == leaf_sid) else {
        return false;
    };

    tab.user_collapsed_nested.insert((parent_path, leaf_sid));
    tab.nested_expansions.retain(|&(p, sid)| {
        !((p == parent_path && sid == leaf_sid) || p.starts_with(&target_path))
    });

    let next_focus = if sib_pos + 1 < siblings.len() {
        parent_path
            .push(siblings[sib_pos + 1])
            .map(|path| XSubKey::NestedPost {
                path,
                media_tile: None,
            })
    } else if sib_pos > 0 {
        parent_path
            .push(siblings[sib_pos - 1])
            .map(|path| XSubKey::NestedPost {
                path,
                media_tile: None,
            })
    } else if parent_path.len > 1 {
        Some(XSubKey::NestedPost {
            path: parent_path,
            media_tile: None,
        })
    } else {
        None
    };

    if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
        && path.starts_with(&target_path)
    {
        tab.stream.sub_focus = next_focus;
    }
    true
}

/// Synchronizes automatic nested sub-reply expansions when a `ConversationThread` is displayed in
/// `ConversationDisplayMode::ThreadedTree` ("Nested") vs `FlatChronological` ("Flat"):
/// - In `ThreadedTree`, sub-replies (`depth >= 2` whose parent is another reply in `thread.replies`)
///   are omitted from the root stream and automatically nested inside their parent reply card
///   (unless manually collapsed by the user).
/// - In `FlatChronological`, auto-seeded expansions are cleared so all posts appear flat at root.
pub fn sync_threaded_auto_nested_replies(tab: &mut XTabState, hide_posts_before_op: bool) {
    let Some(ref th) = tab.thread else {
        return;
    };
    if tab.display_mode == ConversationDisplayMode::FlatChronological {
        if !tab.auto_seeded_nested.is_empty() {
            let auto_set = tab.auto_seeded_nested.clone();
            tab.nested_expansions
                .retain(|pair| !auto_set.contains(pair));
            tab.auto_seeded_nested.clear();
            if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus {
                let still_open = path.parent().is_some_and(|pp| {
                    tab.nested_expansions
                        .iter()
                        .any(|&(p, sid)| p == pp && sid == path.leaf_id())
                });
                if !still_open {
                    tab.stream.sub_focus = None;
                }
            }
        }
        return;
    }

    let hidden = if hide_posts_before_op {
        collect_pre_op_hidden_ids(th)
    } else {
        HashSet::new()
    };
    let reply_parent_map: HashMap<u64, Option<u64>> = th
        .replies
        .iter()
        .filter(|(r, _)| !hidden.contains(&r.status_id))
        .map(|(r, _)| (r.status_id, r.in_reply_to_status_id))
        .collect();
    let focal_id = th.focal_status_id;

    let mut path_for_reply: HashMap<u64, XNestedPath> = HashMap::new();
    for (r, d) in &th.replies {
        if hidden.contains(&r.status_id) {
            continue;
        }
        let nested_under_reply = *d >= 2
            && r.in_reply_to_status_id
                .is_some_and(|pid| pid != focal_id && reply_parent_map.contains_key(&pid));
        if !nested_under_reply {
            path_for_reply.insert(r.status_id, XNestedPath::root(r.status_id));
        }
    }

    // Multi-pass resolution for deeper chains (`root_reply -> depth2 -> depth3 -> ...`)
    let mut to_seed: Vec<(XNestedPath, u64)> = Vec::new();
    for _pass in 0..MAX_X_NESTED_DEPTH {
        let mut progressed = false;
        for (r, d) in &th.replies {
            if hidden.contains(&r.status_id) || path_for_reply.contains_key(&r.status_id) {
                continue;
            }
            if *d >= 2
                && let Some(pid) = r.in_reply_to_status_id
                && let Some(&p_path) = path_for_reply.get(&pid)
                && let Some(child_path) = p_path.push(r.status_id)
            {
                path_for_reply.insert(r.status_id, child_path);
                to_seed.push((p_path, r.status_id));
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }

    for (p_path, child_sid) in to_seed {
        if tab.user_collapsed_nested.contains(&(p_path, child_sid)) {
            continue;
        }
        if !tab
            .nested_expansions
            .iter()
            .any(|&(p, s)| p == p_path && s == child_sid)
        {
            tab.nested_expansions.push((p_path, child_sid));
            tab.auto_seeded_nested.insert((p_path, child_sid));
        }
    }
}
