//! Toolkit-free inline recursive reply, parent, and quote nesting model & tree projector for
//! `XPlugin`, mirroring `ChanPlugin`'s `NestedReplyPath` workflow (`c` / `C`, `J` / `K`, `d`,
//! clickable `Replies:` backlink pills, and `↩ Replying to @handle` inline expansion).

use std::collections::{HashMap, HashSet};

use crate::core::XTabSession;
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

/// Encodes an X status ID into a `QuoteHoverPreview` lookup key.
pub fn x_quote_hover_key(status_id: u64) -> String {
    format!("x:{status_id}")
}

/// Parses a `QuoteHoverPreview` key previously created by [`x_quote_hover_key`].
pub fn parse_x_quote_hover_key(key: &str) -> Option<u64> {
    key.strip_prefix("x:")?.parse().ok()
}

/// Builds a toolkit-free [`scry_core::QuoteHoverPreviewCard`] for an X post (used when hovering
/// `Replies: @handle` backlink pills in both `iced` and `egui`).
pub fn build_x_quote_hover_preview_card(
    post: &XPost,
    is_you: bool,
    thumb_key: Option<&scry_core::MediaKey>,
    ts_mode: scry_core::TimestampDisplayMode,
) -> scry_core::QuoteHoverPreviewCard {
    let author = if !post.author.name.trim().is_empty() {
        post.author.name.clone()
    } else if !post.author.handle.trim().is_empty() {
        format!("@{}", post.author.handle)
    } else {
        "Unknown".to_string()
    };
    let mut header_meta = Vec::new();
    if !post.author.handle.trim().is_empty() {
        header_meta.push(format!("@{}", post.author.handle));
    }
    if post.created_at_unix > 0 {
        let ts = scry_plugin_sdk::format_post_timestamp(post.created_at_unix, ts_mode, None);
        if !ts.is_empty() {
            header_meta.push(ts);
        }
    }
    let (thumbnail_path, thumbnail_url) = match thumb_key {
        Some(scry_core::MediaKey::Disk(p)) => (Some(p.clone()), None),
        Some(scry_core::MediaKey::Ephemeral(u)) => (None, Some(u.clone())),
        None => (None, None),
    };
    let body_spans: Vec<scry_core::RichTextSpan<()>> = scry_core::tokenize_entities(
        &post.text,
        scry_core::EntityTokenizeOptions {
            urls: true,
            mentions: true,
            hashtags: true,
        },
    )
    .into_iter()
    .map(|tok| match tok {
        scry_core::RawEntityToken::Text(s) => scry_core::RichTextSpan::plain(s),
        scry_core::RawEntityToken::Url { text: s, .. }
        | scry_core::RawEntityToken::Mention { text: s, .. }
        | scry_core::RawEntityToken::Hashtag { text: s, .. } => {
            scry_core::RichTextSpan::styled(s, scry_core::RichTextStyle::Accent)
                .with_underline(true)
        }
    })
    .collect();
    scry_core::QuoteHoverPreviewCard {
        author,
        header_meta,
        is_you,
        is_op: false,
        title: None,
        thumbnail_path,
        thumbnail_url,
        body_spans,
        status: scry_core::QuoteHoverPreviewStatus::Ready,
    }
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
    tab: &XTabSession,
) -> (HashMap<u64, XPost>, HashMap<u64, Vec<XReplyBacklink>>) {
    build_tab_reply_index_filtered(tab, false)
}

pub fn build_tab_reply_index_filtered(
    tab: &XTabSession,
    hide_posts_before_op: bool,
) -> (HashMap<u64, XPost>, HashMap<u64, Vec<XReplyBacklink>>) {
    let pre_op_hidden = if hide_posts_before_op {
        tab.thread()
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

    if let Some(th) = tab.thread() {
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
    if let Some(tl) = tab.timeline() {
        for p in &tl.posts {
            register(p);
        }
    }
    let mut extra_ids: Vec<u64> = tab.inline_resolved_posts().keys().copied().collect();
    extra_ids.sort_unstable();
    for sid in extra_ids {
        if let Some(p) = tab.inline_resolved_posts().get(&sid) {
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
    tab: &XTabSession,
    root_status_id: u64,
    by_id: &HashMap<u64, XPost>,
    backlinks_map: &HashMap<u64, Vec<XReplyBacklink>>,
) -> Vec<ProjectedXNestedNode> {
    let root_path = XNestedPath::root(root_status_id);
    project_children_for_path(tab, root_path, by_id, backlinks_map)
}

fn project_children_for_path(
    tab: &XTabSession,
    parent_path: XNestedPath,
    by_id: &HashMap<u64, XPost>,
    backlinks_map: &HashMap<u64, Vec<XReplyBacklink>>,
) -> Vec<ProjectedXNestedNode> {
    if usize::from(parent_path.len) >= MAX_X_NESTED_DEPTH {
        return Vec::new();
    }
    let child_ids = tab.stream.reply_tree.children_at(parent_path.as_slice());
    let mut out = Vec::with_capacity(child_ids.len());
    for target_sid in child_ids {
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
/// order via [`scry_core::InlineReplyTree::dfs_paths`].
pub fn collect_dfs_nested_paths(tab: &XTabSession, root_status_id: u64) -> Vec<XNestedPath> {
    tab.stream
        .reply_tree
        .dfs_paths(root_status_id)
        .into_iter()
        .filter_map(|p| XNestedPath::from_slice(&p))
        .collect()
}

fn prune_x_nested_prefix(tab: &mut XTabSession, prefix: &[u64]) {
    tab.stream.prune_nested_prefix_state(prefix, |sub| match sub {
        XSubKey::NestedPost { path, .. } => Some(path.as_slice()),
        _ => None,
    });
}

/// Toggles a single `(parent_path, target_status_id)` inline nested post via
/// [`scry_core::InlineReplyTree::toggle_single`].
pub fn toggle_single_nested_target(
    tab: &mut XTabSession,
    parent_path: XNestedPath,
    target_status_id: u64,
) -> bool {
    match tab
        .stream
        .reply_tree
        .toggle_single(parent_path.as_slice().to_vec(), target_status_id)
    {
        scry_core::InlineToggleOutcome::Expanded(_) => true,
        scry_core::InlineToggleOutcome::Collapsed { pruned_prefix } => {
            prune_x_nested_prefix(tab, &pruned_prefix);
            if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
                && path.as_slice().starts_with(&pruned_prefix)
            {
                tab.stream.sub_focus = (parent_path.len > 1).then_some(XSubKey::NestedPost {
                    path: parent_path,
                    media_tile: None,
                });
            }
            false
        }
        scry_core::InlineToggleOutcome::Rejected => false,
    }
}

/// Toggles all direct nestable targets (`in_reply_to`, `quoted_post`, and incoming `Replies:`)
/// beneath `target_path` via [`scry_core::InlineReplyTree`].
pub fn toggle_all_nested_under_path(
    tab: &mut XTabSession,
    target_path: XNestedPath,
) -> (bool, Option<u64>) {
    let target_slice = target_path.as_slice();
    if tab.stream.reply_tree.collapse_subtree(target_slice) {
        let mut to_prune = Vec::new();
        for k in tab.stream.active_attachments.keys() {
            if k.starts_with(target_slice) && k.as_slice() != target_slice {
                to_prune.push(k.clone());
            }
        }
        for p in to_prune {
            prune_x_nested_prefix(tab, &p);
        }
        tab.stream.expanded_media.retain(|k| match k.sub_key {
            Some(XSubKey::NestedPost { path, .. }) => {
                !path.starts_with(&target_path) || path == target_path
            }
            _ => true,
        });
        tab.stream.zoomed_media.retain(|k| match k.sub_key {
            Some(XSubKey::NestedPost { path, .. }) => {
                !path.starts_with(&target_path) || path == target_path
            }
            _ => true,
        });
        if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
            && path != target_path
            && path.starts_with(&target_path)
        {
            tab.stream.sub_focus = (target_path.len > 1).then_some(XSubKey::NestedPost {
                path: target_path,
                media_tile: None,
            });
        }
        return (false, None);
    }

    let (by_id, backlinks_map) = build_tab_reply_index(tab);
    let leaf_sid = target_path.leaf_id();
    let Some(post) = by_id.get(&leaf_sid) else {
        return (false, Some(leaf_sid));
    };

    let targets = direct_nestable_targets_for_post(post, &target_path, &backlinks_map);
    let mut missing_fetch_sid: Option<u64> = None;
    for t_sid in &targets {
        if !by_id.contains_key(t_sid) && missing_fetch_sid.is_none() {
            missing_fetch_sid = Some(*t_sid);
        }
    }
    let added_any = tab
        .stream
        .reply_tree
        .expand_targets(target_slice.to_vec(), targets);

    if post.reply_count > 0 && !backlinks_map.contains_key(&leaf_sid) {
        missing_fetch_sid = Some(leaf_sid);
    }

    (added_any, missing_fetch_sid)
}

/// Closes `target_path` (`target_path.len >= 2`) via [`scry_core::InlineReplyTree::dismiss_at_path`]
/// and advances `tab.stream.sub_focus` to the next sibling, previous sibling, parent nested card,
/// or `None` (`d` behavior).
pub fn unnest_at_path_and_advance_focus(tab: &mut XTabSession, target_path: XNestedPath) -> bool {
    let target_slice = target_path.as_slice();
    let Some(next_opt) = tab.stream.reply_tree.dismiss_at_path(target_slice) else {
        return false;
    };
    prune_x_nested_prefix(tab, target_slice);

    if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
        && path.starts_with(&target_path)
    {
        tab.stream.sub_focus = next_opt
            .and_then(|p| XNestedPath::from_slice(&p))
            .map(|path| XSubKey::NestedPost {
                path,
                media_tile: None,
            });
    }
    true
}

/// Synchronizes automatic nested sub-reply expansions when a `ConversationThread` is displayed in
/// `ConversationDisplayMode::ThreadedTree` ("Nested") vs `FlatChronological` ("Flat") using
/// [`scry_core::InlineReplyTree`].
pub fn sync_threaded_auto_nested_replies(tab: &mut XTabSession, hide_posts_before_op: bool) {
    if tab.thread().is_none() {
        return;
    }
    if tab.display_mode() == ConversationDisplayMode::FlatChronological {
        if tab.stream.reply_tree.clear_auto_seeded()
            && let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
        {
            let still_open = path.parent().is_some_and(|pp| {
                tab.stream
                    .reply_tree
                    .contains_edge(pp.as_slice(), path.leaf_id())
            });
            if !still_open {
                tab.stream.sub_focus = None;
            }
        }
        return;
    }
    let Some(th) = tab.thread() else {
        return;
    };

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
        let _ = tab
            .stream
            .reply_tree
            .seed_auto_edge(p_path.as_slice().to_vec(), child_sid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x_quote_hover_key_and_card_projection() {
        let key = x_quote_hover_key(987654321);
        assert_eq!(parse_x_quote_hover_key(&key), Some(987654321));
        assert_eq!(parse_x_quote_hover_key("invalid"), None);

        let mut post = XPost {
            status_id: 987654321,
            text: "Hello @bob #rust".to_string(),
            ..XPost::default()
        };
        post.author.name = "Alice".to_string();
        post.author.handle = "alice".to_string();
        let thumb = scry_core::MediaKey::ephemeral("https://pbs.twimg.com/media/thumb.jpg");
        let card = build_x_quote_hover_preview_card(
            &post,
            true,
            Some(&thumb),
            scry_core::TimestampDisplayMode::SystemTime,
        );
        assert_eq!(card.status, scry_core::QuoteHoverPreviewStatus::Ready);
        assert_eq!(card.author, "Alice");
        assert!(card.is_you);
        assert!(card.header_meta.iter().any(|m| m == "@alice"));
        assert_eq!(
            card.thumbnail_url.as_deref(),
            Some("https://pbs.twimg.com/media/thumb.jpg")
        );
        assert!(!card.body_spans.is_empty());
    }
}
