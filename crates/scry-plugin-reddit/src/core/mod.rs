//! [`RedditCore`], [`RedditTabSession`], [`RedditMessage`], and [`PluginCore`] implementation.

pub mod card_spec;
pub mod settings_spec;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use scry_core::{
    ArchiveSettings, ArchiveToggleEffect, AuthRecoveryAction, AuthRecoveryState, CardMediaTileKind,
    CardWidthMode, CookieDomainSpec, EphemeralMediaRole, FeedItem, FlatNestedTree,
    FlatTreeNeighbors, MediaExpansionMode, MediaKey, NavAction, NestedStreamCommand,
    NestedStreamOutcome, PluginKeybindSpec, PluginTabStore, RetentionPolicy,
    STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA, STREAM_ACTION_NEXT_ATTACHMENT,
    STREAM_ACTION_OPEN_FILE_EXPLORER, STREAM_ACTION_OPEN_LIGHTBOX, STREAM_ACTION_PREV_ATTACHMENT,
    STREAM_ACTION_SAVE_FOCUSED_MEDIA, STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS,
    STREAM_ACTION_TOGGLE_ARCHIVE_THREAD, StreamCommand, StreamScrollTarget, TabId,
    ThreadArchiveState, TimestampDisplayMode, VirtualStream,
};
use scry_runtime::cookies::SharedCookieStore;
use scry_runtime::plugin::{
    AuthRecoveryRequest, CrossUrlMode, CrossUrlRequest, PluginCore, PluginEvent,
    PluginHeaderContext, PluginOutcome, PluginSnapshot, PluginStateRef, PluginTask,
    PluginUpdateContext, SearchStatus,
};
use scry_runtime::{
    AgentArchiveEntry, AgentArchiveListOptions, AgentDocument, AgentFetchOptions, AgentMediaItem,
    AgentPost, AgentSaveMediaResult, AgentSearchHit, AgentSearchOptions, AgentSearchScope,
    ArchiveSettingsDrafts, FileDialogRequest, LightboxOriginalFetcher, MediaLightboxItem,
    MediaLightboxRequest, PluginContext, PluginHeaderAction, PluginRouteMeta,
    PluginSettingsSection, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot,
    SettingsSectionSpec, StreamScrollerKind, clamp_rolling_age_days, clamp_rolling_size_mib,
    format_last_refreshed_pill, is_cache_stale, open_local_folder, sanitize_saved_media_filename,
    sha256_hex, step_rolling_age_days, step_rolling_size_mib, write_saved_media_to_path,
    write_saved_media_unique,
};

use crate::client::{
    DEFAULT_REDDIT_BASE_URL, RedditClient, RedditClientError, reddit_cookie_domain_specs,
};
use crate::model::comment::{FlatCommentEntry, RedditComment, RedditCommentNode, RedditCommentTree};
use crate::model::route::{
    RedditCommentSort, RedditListingSort, RedditRoute, RedditSearchSort, RedditTimeRange,
    RedditUserTab,
};
use crate::model::settings::{
    RedditFilterAction, RedditSettings, RedditThreadViewMode, parse_reddit_filter_rules_text,
};
use crate::model::submission::{RedditListingPage, RedditMediaKind, RedditSubmission, is_gif_url};
use crate::store::{RedditStore, RedditStoreStats, make_snippet};

use card_spec::{
    RedditCardSpec, RedditLinkTarget, RedditNestedCardNode, project_comment_card,
    project_more_stub_card, project_stub_card, project_submission_card,
};
use settings_spec::reddit_settings_sections;

pub const REDDIT_PLUGIN_ID: &str = "reddit";

/// Deterministic ephemeral [`MediaKey`] for a tab-scoped Reddit image/GIF/thumbnail URL.
pub fn reddit_media_key(tab_id: TabId, is_orig: bool, url: &str) -> MediaKey {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    let digest = hasher.finish();
    let kind = if is_orig { "orig" } else { "thumb" };
    MediaKey::ephemeral(format!("reddit_{tab_id}_{kind}_{digest:016x}"))
}

/// Builds a sanitized suggested `SavedMedia` filename `{subreddit}_{submission_id}_{idx}.{ext}`.
pub fn suggested_media_filename(
    subreddit: &str,
    submission_id: &str,
    idx: usize,
    url: &str,
) -> String {
    let sub_part = subreddit.trim();
    let sub_clean = if sub_part.is_empty() {
        "reddit"
    } else {
        sub_part
    };
    let id_part = submission_id.trim();
    let id_clean = if id_part.is_empty() { "media" } else { id_part };
    let path_only = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url);
    let ext = path_only
        .rsplit('/')
        .next()
        .and_then(|seg| seg.rsplit_once('.').map(|(_, e)| e))
        .filter(|e| !e.is_empty() && e.len() <= 5 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_else(|| "jpg".to_string());
    sanitize_saved_media_filename(&format!("{sub_clean}_{id_clean}_{idx}.{ext}"))
}

/// Per-tab state owned by [`RedditCore`] for an open [`RedditRoute`].
#[derive(Debug, Clone)]
pub struct RedditTabSession {
    pub route: RedditRoute,
    pub listing: Option<RedditListingPage>,
    pub thread: Option<RedditCommentTree>,
    pub archive_state: ThreadArchiveState,
    pub full_media_inflight: usize,
    pub archived_media_urls: HashSet<String>,
    pub last_refreshed_unix: Option<i64>,
    pub loading: bool,
    pub loading_more: bool,
    pub error_message: Option<String>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub filter_query: String,
    pub search_query: String,
    pub search_matches: Vec<usize>,
    pub search_cursor: Option<usize>,
    pub collapsed_comments: HashSet<String>,
    pub revealed_sensitive: HashSet<String>,
    pub revealed_stubs: HashSet<String>,
    pub thread_view_mode: Option<RedditThreadViewMode>,
    pub downloaded_media: HashMap<String, MediaKey>,
    pub inflight_media: HashSet<String>,
    pub saved_media_status: Option<String>,
    pub stream: VirtualStream<String>,
}

impl Default for RedditTabSession {
    fn default() -> Self {
        Self::new(RedditRoute::Subreddit {
            subreddit: "popular".to_string(),
            sort: RedditListingSort::Hot,
            time: None,
        })
    }
}

impl RedditTabSession {
    pub fn new(route: RedditRoute) -> Self {
        Self {
            route,
            listing: None,
            thread: None,
            archive_state: ThreadArchiveState::new(),
            full_media_inflight: 0,
            archived_media_urls: HashSet::new(),
            last_refreshed_unix: None,
            loading: false,
            loading_more: false,
            error_message: None,
            auth_recovery: None,
            filter_query: String::new(),
            search_query: String::new(),
            search_matches: Vec::new(),
            search_cursor: None,
            collapsed_comments: HashSet::new(),
            revealed_sensitive: HashSet::new(),
            revealed_stubs: HashSet::new(),
            thread_view_mode: None,
            downloaded_media: HashMap::new(),
            inflight_media: HashSet::new(),
            saved_media_status: None,
            stream: VirtualStream::new(),
        }
    }

    /// Resolves the effective thread display mode (`Threaded` vs `Flat`) for this tab,
    /// preferring any per-tab toggle over `settings.thread_view_mode`.
    pub fn effective_thread_view_mode(&self, settings: &RedditSettings) -> RedditThreadViewMode {
        self.thread_view_mode.unwrap_or(settings.thread_view_mode)
    }

    /// Resolves the [`MediaKey`] stored in `MediaStore` for a downloaded media URL, if ready.
    pub fn media_key_for_url(&self, url: &str) -> Option<MediaKey> {
        self.downloaded_media.get(url).cloned()
    }

    /// Returns `true` if the open thread has at least one full-media URL not yet verified in
    /// `archived_media_urls`.
    pub fn has_missing_archive_media(&self) -> bool {
        let Some(tree) = &self.thread else {
            return false;
        };
        RedditCore::collect_full_media_urls_for_tree(tree)
            .iter()
            .any(|url| !self.archived_media_urls.contains(url))
    }

    pub fn visible_submission_indices(&self, settings: &RedditSettings) -> Vec<usize> {
        let Some(page) = &self.listing else {
            return Vec::new();
        };
        let q = self.filter_query.trim().to_ascii_lowercase();
        page.submissions
            .iter()
            .enumerate()
            .filter(|(_, sub)| {
                let hidden_by_rule = settings
                    .filter_rules
                    .iter()
                    .any(|r| r.action == RedditFilterAction::Hide && r.matches_submission(sub));
                if hidden_by_rule {
                    return false;
                }
                if !q.is_empty() {
                    return sub.title.to_ascii_lowercase().contains(&q)
                        || sub.author.to_ascii_lowercase().contains(&q)
                        || sub.subreddit.to_ascii_lowercase().contains(&q)
                        || sub.selftext.to_ascii_lowercase().contains(&q);
                }
                true
            })
            .map(|(idx, _)| idx)
            .collect()
    }

    /// Projects all visible cards in this tab (either listing submissions or submission +
    /// flattened comment tree) into [`RedditCardSpec`]s.
    pub fn project_cards(
        &self,
        settings: &RedditSettings,
        timestamp_mode: TimestampDisplayMode,
    ) -> Vec<(String, RedditCardSpec)> {
        let mut out = Vec::new();
        if let Some(tree) = &self.thread {
            let sub_key = format!("sub:{}", tree.submission.id);
            let sub_idx = 0usize;
            let expanded = self.stream.media_expansion_mode(sub_idx as u64, None);
            out.push((
                sub_key,
                project_submission_card(
                    &tree.submission,
                    settings,
                    timestamp_mode,
                    &self.revealed_sensitive,
                    expanded,
                    self.stream.focused_idx == sub_idx,
                    self.stream.is_card_selected(sub_idx as u64),
                    true,
                ),
            ));

            let q = self.filter_query.trim().to_ascii_lowercase();
            if self.effective_thread_view_mode(settings) == RedditThreadViewMode::Flat {
                let chronological = tree.flatten_chronological();
                let mut author_by_id: HashMap<&str, &str> =
                    HashMap::with_capacity(chronological.len());
                let mut reply_counts: HashMap<&str, usize> = HashMap::new();
                for c in &chronological {
                    author_by_id.insert(c.id.as_str(), c.author.as_str());
                    if let Some(pid) = c.parent_id.strip_prefix("t1_") {
                        *reply_counts.entry(pid).or_insert(0) += 1;
                    }
                }
                for comment in chronological {
                    let hidden_by_rule = settings.filter_rules.iter().any(|r| {
                        r.action == RedditFilterAction::Hide
                            && r.matches_comment(&comment.author, &comment.body)
                    });
                    if hidden_by_rule {
                        continue;
                    }
                    if !q.is_empty()
                        && !comment.body.to_ascii_lowercase().contains(&q)
                        && !comment.author.to_ascii_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let key = format!("c:{}", comment.id);
                    let idx = out.len();
                    let stubbed = !self.revealed_stubs.contains(&key)
                        && settings.filter_rules.iter().any(|r| {
                            r.action == RedditFilterAction::Stub
                                && r.matches_comment(&comment.author, &comment.body)
                        });
                    if stubbed {
                        out.push((
                            key.clone(),
                            project_stub_card(
                                &key,
                                format!("u/{} (filtered comment)", comment.author),
                                0,
                                settings,
                                self.stream.focused_idx == idx,
                            ),
                        ));
                    } else {
                        let mut spec = project_comment_card(
                            comment,
                            false,
                            0,
                            settings,
                            timestamp_mode,
                            self.stream.focused_idx == idx,
                            self.stream.is_card_selected(idx as u64),
                        );
                        // Chan-style flat card: zero indentation, parent quote jump link, reply count.
                        spec.nesting_depth = 0;
                        spec.footer_pills.clear();
                        if let Some(parent_cid) = comment.parent_id.strip_prefix("t1_") {
                            let label = match author_by_id.get(parent_cid) {
                                Some(pa) => format!("↳ >>u/{pa} ({parent_cid})"),
                                None => format!("↳ >>{parent_cid}"),
                            };
                            let mut prefixed = vec![
                                scry_core::RichTextSpan::link(
                                    label,
                                    RedditLinkTarget::JumpToComment(parent_cid.to_string()),
                                ),
                                scry_core::RichTextSpan::plain("\n"),
                            ];
                            prefixed.extend(spec.body_spans);
                            spec.body_spans = prefixed;
                        } else {
                            let mut prefixed = vec![
                                scry_core::RichTextSpan::link(
                                    "↳ >>OP".to_string(),
                                    RedditLinkTarget::JumpToComment(String::new()),
                                ),
                                scry_core::RichTextSpan::plain("\n"),
                            ];
                            prefixed.extend(spec.body_spans);
                            spec.body_spans = prefixed;
                        }
                        if let Some(&rc) = reply_counts.get(comment.id.as_str())
                            && rc > 0
                        {
                            spec.footer_pills.push(card_spec::RedditFooterPill {
                                label: format!(
                                    "💬 {rc} {}",
                                    if rc == 1 { "reply" } else { "replies" }
                                ),
                                tone: card_spec::RedditCardTone::Muted,
                                action: None,
                            });
                        }
                        if let Some(grid) = spec.media_grid.as_mut() {
                            grid.subreddit = tree.submission.subreddit.clone();
                            grid.expansion_mode =
                                self.stream.media_expansion_mode(idx as u64, None);
                        }
                        out.push((key, spec));
                    }
                }
            } else {
                let flat = tree.flatten_visible(&self.collapsed_comments);
                for entry in flat {
                    match entry {
                        FlatCommentEntry::Comment {
                            comment,
                            collapsed,
                            hidden_descendants,
                        } => {
                            let hidden_by_rule = settings.filter_rules.iter().any(|r| {
                                r.action == RedditFilterAction::Hide
                                    && r.matches_comment(&comment.author, &comment.body)
                            });
                            if hidden_by_rule {
                                continue;
                            }
                            if !q.is_empty()
                                && !comment.body.to_ascii_lowercase().contains(&q)
                                && !comment.author.to_ascii_lowercase().contains(&q)
                            {
                                continue;
                            }
                            let key = format!("c:{}", comment.id);
                            let idx = out.len();
                            let stubbed = !self.revealed_stubs.contains(&key)
                                && settings.filter_rules.iter().any(|r| {
                                    r.action == RedditFilterAction::Stub
                                        && r.matches_comment(&comment.author, &comment.body)
                                });
                            if stubbed {
                                out.push((
                                    key.clone(),
                                    project_stub_card(
                                        &key,
                                        format!("u/{} (filtered comment)", comment.author),
                                        comment.depth,
                                        settings,
                                        self.stream.focused_idx == idx,
                                    ),
                                ));
                            } else {
                                let mut spec = project_comment_card(
                                    comment,
                                    collapsed,
                                    hidden_descendants,
                                    settings,
                                    timestamp_mode,
                                    self.stream.focused_idx == idx,
                                    self.stream.is_card_selected(idx as u64),
                                );
                                if let Some(grid) = spec.media_grid.as_mut() {
                                    grid.subreddit = tree.submission.subreddit.clone();
                                    grid.expansion_mode =
                                        self.stream.media_expansion_mode(idx as u64, None);
                                }
                                out.push((key, spec));
                            }
                        }
                        FlatCommentEntry::More(stub) => {
                            if !q.is_empty() {
                                continue;
                            }
                            let key = format!("more:{}", stub.id);
                            let idx = out.len();
                            out.push((
                                key,
                                project_more_stub_card(
                                    stub,
                                    settings,
                                    self.stream.focused_idx == idx,
                                ),
                            ));
                        }
                    }
                }
            }
        } else if let Some(page) = &self.listing {
            for sub_idx in self.visible_submission_indices(settings) {
                if let Some(sub) = page.submissions.get(sub_idx) {
                    let key = format!("sub:{}", sub.id);
                    let idx = out.len();
                    let stubbed = !self.revealed_stubs.contains(&key)
                        && settings.filter_rules.iter().any(|r| {
                            r.action == RedditFilterAction::Stub && r.matches_submission(sub)
                        });
                    if stubbed {
                        out.push((
                            key.clone(),
                            project_stub_card(
                                &key,
                                format!("r/{} — {}", sub.subreddit, sub.title),
                                0,
                                settings,
                                self.stream.focused_idx == idx,
                            ),
                        ));
                    } else {
                        let expanded = self.stream.media_expansion_mode(idx as u64, None);
                        out.push((
                            key,
                            project_submission_card(
                                sub,
                                settings,
                                timestamp_mode,
                                &self.revealed_sensitive,
                                expanded,
                                self.stream.focused_idx == idx,
                                self.stream.is_card_selected(idx as u64),
                                false,
                            ),
                        ));
                    }
                }
            }
        }
        out
    }

    pub fn formatted_refreshed_pill(&self, mode: TimestampDisplayMode) -> Option<String> {
        format_last_refreshed_pill(self.last_refreshed_unix, mode)
    }

    /// Projects a thread tab into `(op_submission_card, nested_comment_tree)` where each
    /// [`RedditNestedCardNode`] carries the exact same pre-order `item_key` (`1..=N`) as
    /// [`Self::project_cards`], enabling nested X/Chan-style rendering with 1-to-1 `j`/`k`/`h`/`l`
    /// focus and scroll targeting.
    pub fn project_thread_tree(
        &self,
        settings: &RedditSettings,
        timestamp_mode: TimestampDisplayMode,
    ) -> Option<(RedditCardSpec, Vec<RedditNestedCardNode>)> {
        if self.effective_thread_view_mode(settings) == RedditThreadViewMode::Flat {
            return None;
        }
        let tree = self.thread.as_ref()?;
        let expanded = self.stream.media_expansion_mode(0, None);
        let op_card = project_submission_card(
            &tree.submission,
            settings,
            timestamp_mode,
            &self.revealed_sensitive,
            expanded,
            self.stream.focused_idx == 0,
            self.stream.is_card_selected(0),
            true,
        );
        let q = self.filter_query.trim().to_ascii_lowercase();
        let mut next_idx = 1usize;
        let roots = self.project_comment_nodes_recursive(
            &tree.roots,
            &tree.submission.subreddit,
            settings,
            timestamp_mode,
            &q,
            &mut next_idx,
        );
        Some((op_card, roots))
    }

    #[allow(clippy::too_many_arguments)]
    fn project_comment_nodes_recursive(
        &self,
        nodes: &[RedditCommentNode],
        subreddit: &str,
        settings: &RedditSettings,
        timestamp_mode: TimestampDisplayMode,
        q: &str,
        next_idx: &mut usize,
    ) -> Vec<RedditNestedCardNode> {
        let mut out = Vec::new();
        for node in nodes {
            match node {
                RedditCommentNode::Comment { comment, replies } => {
                    let collapsed = self.collapsed_comments.contains(&comment.id);
                    let hidden_descendants = if collapsed {
                        node.total_descendant_count()
                    } else {
                        0
                    };
                    let hidden_by_rule = settings.filter_rules.iter().any(|r| {
                        r.action == RedditFilterAction::Hide
                            && r.matches_comment(&comment.author, &comment.body)
                    });
                    let matches_q = q.is_empty()
                        || comment.body.to_ascii_lowercase().contains(q)
                        || comment.author.to_ascii_lowercase().contains(q);
                    if hidden_by_rule || !matches_q {
                        if !collapsed {
                            out.extend(self.project_comment_nodes_recursive(
                                replies,
                                subreddit,
                                settings,
                                timestamp_mode,
                                q,
                                next_idx,
                            ));
                        }
                        continue;
                    }
                    let idx = *next_idx;
                    *next_idx += 1;
                    let key = format!("c:{}", comment.id);
                    let stubbed = !self.revealed_stubs.contains(&key)
                        && settings.filter_rules.iter().any(|r| {
                            r.action == RedditFilterAction::Stub
                                && r.matches_comment(&comment.author, &comment.body)
                        });
                    let spec = if stubbed {
                        project_stub_card(
                            &key,
                            format!("u/{} (filtered comment)", comment.author),
                            comment.depth,
                            settings,
                            self.stream.focused_idx == idx,
                        )
                    } else {
                        let mut s = project_comment_card(
                            comment,
                            collapsed,
                            hidden_descendants,
                            settings,
                            timestamp_mode,
                            self.stream.focused_idx == idx,
                            self.stream.is_card_selected(idx as u64),
                        );
                        if let Some(grid) = s.media_grid.as_mut() {
                            grid.subreddit = subreddit.to_string();
                            grid.expansion_mode =
                                self.stream.media_expansion_mode(idx as u64, None);
                        }
                        s
                    };
                    let children = if collapsed {
                        Vec::new()
                    } else {
                        self.project_comment_nodes_recursive(
                            replies,
                            subreddit,
                            settings,
                            timestamp_mode,
                            q,
                            next_idx,
                        )
                    };
                    out.push(RedditNestedCardNode {
                        item_key: idx as u64,
                        card_key: key,
                        raw_depth: comment.depth,
                        spec,
                        children,
                    });
                }
                RedditCommentNode::More(stub) => {
                    if !q.is_empty() {
                        continue;
                    }
                    let idx = *next_idx;
                    *next_idx += 1;
                    let key = format!("more:{}", stub.id);
                    out.push(RedditNestedCardNode {
                        item_key: idx as u64,
                        card_key: key,
                        raw_depth: stub.depth,
                        spec: project_more_stub_card(stub, settings, self.stream.focused_idx == idx),
                        children: Vec::new(),
                    });
                }
            }
        }
        out
    }

    /// Finds parent, first-child, and sibling item keys for `target_item_key` in the visible
    /// nested comment tree.
    pub fn find_comment_nav_neighbors(
        &self,
        settings: &RedditSettings,
        target_item_key: u64,
    ) -> Option<CommentNavNeighbors> {
        let (_, roots) = self.project_thread_tree(settings, TimestampDisplayMode::SystemTime)?;
        if target_item_key == 0 {
            return Some(CommentNavNeighbors {
                parent_key: None,
                first_child_key: roots.first().map(|n| n.item_key),
                prev_sibling_key: None,
                next_sibling_key: None,
                comment_id: None,
            });
        }
        fn walk(
            siblings: &[RedditNestedCardNode],
            parent_key: Option<u64>,
            target: u64,
        ) -> Option<CommentNavNeighbors> {
            for (i, node) in siblings.iter().enumerate() {
                if node.item_key == target {
                    return Some(CommentNavNeighbors {
                        parent_key,
                        first_child_key: node.children.first().map(|c| c.item_key),
                        prev_sibling_key: i
                            .checked_sub(1)
                            .and_then(|pi| siblings.get(pi))
                            .map(|n| n.item_key),
                        next_sibling_key: siblings.get(i + 1).map(|n| n.item_key),
                        comment_id: node.card_key.strip_prefix("c:").map(str::to_string),
                    });
                }
                if let Some(found) = walk(&node.children, Some(node.item_key), target) {
                    return Some(found);
                }
            }
            None
        }
        walk(&roots, Some(0), target_item_key)
    }

    /// Finds the top-level (`depth == 0`) ancestor comment ID containing `target_item_key` in the
    /// visible nested comment tree. Returns `None` for OP (`0`) or top-level `More` stubs.
    pub fn find_top_level_ancestor_comment_id(
        &self,
        settings: &RedditSettings,
        target_item_key: u64,
    ) -> Option<String> {
        if target_item_key == 0 {
            return None;
        }
        let (_, roots) = self.project_thread_tree(settings, TimestampDisplayMode::SystemTime)?;
        fn contains_key(node: &RedditNestedCardNode, target: u64) -> bool {
            node.item_key == target || node.children.iter().any(|c| contains_key(c, target))
        }
        for root in &roots {
            if contains_key(root, target_item_key) {
                return root.card_key.strip_prefix("c:").map(str::to_string);
            }
        }
        None
    }

    /// Resolves the focused comment ID and post-collapse advance target (`card_key`, `is_down`)
    /// for `d` (`close_focused_nested_post`) in priority order:
    /// `next sibling -> prev sibling -> parent comment -> OP (None)`.
    fn find_close_nested_target(
        &self,
        settings: &RedditSettings,
        target_item_key: u64,
    ) -> Option<(String, Option<(String, bool)>)> {
        if target_item_key == 0 {
            return None;
        }
        let (_, roots) = self.project_thread_tree(settings, TimestampDisplayMode::SystemTime)?;
        fn walk(
            siblings: &[RedditNestedCardNode],
            parent_card_key: Option<&str>,
            target: u64,
        ) -> Option<(String, Option<(String, bool)>)> {
            for (i, node) in siblings.iter().enumerate() {
                if node.item_key == target {
                    let comment_id = node.card_key.strip_prefix("c:")?.to_string();
                    let next_target = if let Some(next_sib) = siblings.get(i + 1) {
                        Some((next_sib.card_key.clone(), true))
                    } else if let Some(prev_sib) =
                        i.checked_sub(1).and_then(|pi| siblings.get(pi))
                    {
                        Some((prev_sib.card_key.clone(), false))
                    } else {
                        parent_card_key.map(|pk| (pk.to_string(), false))
                    };
                    return Some((comment_id, next_target));
                }
                if let Some(found) = walk(&node.children, Some(&node.card_key), target) {
                    return Some(found);
                }
            }
            None
        }
        walk(&roots, None, target_item_key)
    }

    /// Toggles collapse of all top-level comments in this thread: if any top-level comment is
    /// expanded, collapses all of them; otherwise expands all of them.
    /// Returns `Some(collapsed_all)` if the thread has at least one top-level comment.
    fn toggle_all_top_level_comments(&mut self) -> Option<bool> {
        let tree = self.thread.as_ref()?;
        let top_ids: Vec<String> = tree
            .roots
            .iter()
            .filter_map(|node| match node {
                RedditCommentNode::Comment { comment, .. } => Some(comment.id.clone()),
                RedditCommentNode::More(_) => None,
            })
            .collect();
        if top_ids.is_empty() {
            return None;
        }
        let any_expanded = top_ids
            .iter()
            .any(|id| !self.collapsed_comments.contains(id));
        if any_expanded {
            for id in top_ids {
                self.collapsed_comments.insert(id);
            }
        } else {
            for id in top_ids {
                self.collapsed_comments.remove(&id);
            }
        }
        Some(any_expanded)
    }
}

fn find_comment_in_nodes<'a>(
    nodes: &'a [RedditCommentNode],
    comment_id: &str,
) -> Option<&'a crate::model::comment::RedditComment> {
    for node in nodes {
        if let RedditCommentNode::Comment { comment, replies } = node {
            if comment.id == comment_id {
                return Some(comment);
            }
            if let Some(found) = find_comment_in_nodes(replies, comment_id) {
                return Some(found);
            }
        }
    }
    None
}

/// Neighbor item keys for `h` / `l` / `J` / `K` navigation inside a nested Reddit comment tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentNavNeighbors {
    pub parent_key: Option<u64>,
    pub first_child_key: Option<u64>,
    pub prev_sibling_key: Option<u64>,
    pub next_sibling_key: Option<u64>,
    pub comment_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum RedditMessage {
    RefreshTab(TabId),
    LoadMoreListing(TabId),
    LoadMoreComments {
        tab_id: TabId,
        stub_id: String,
        children_ids: Vec<String>,
        depth: u16,
    },
    ToggleCollapseComment {
        tab_id: TabId,
        comment_id: String,
    },
    RevealSensitive {
        tab_id: TabId,
        submission_id: String,
    },
    ToggleArchiveThread(TabId),
    ArchiveThreadFullMedia(TabId),
    ArchiveMediaPersisted {
        tab_id: TabId,
        url: String,
        persisted_path: Option<PathBuf>,
    },
    SetFilterQuery {
        tab_id: TabId,
        query: String,
    },
    SelectListingSort {
        tab_id: TabId,
        sort: RedditListingSort,
    },
    SelectTimeRange {
        tab_id: TabId,
        time: RedditTimeRange,
    },
    SelectCommentSort {
        tab_id: TabId,
        sort: RedditCommentSort,
    },
    SelectUserTab {
        tab_id: TabId,
        tab: RedditUserTab,
    },
    SelectSearchSort {
        tab_id: TabId,
        sort: RedditSearchSort,
    },
    OpenLink {
        tab_id: TabId,
        target: RedditLinkTarget,
    },
    OpenInExternalPlayer(String),
    ListingFetched {
        tab_id: TabId,
        route: RedditRoute,
        append: bool,
        result: Result<RedditListingPage, RedditClientError>,
    },
    ThreadFetched {
        tab_id: TabId,
        route: RedditRoute,
        result: Result<Box<RedditCommentTree>, RedditClientError>,
    },
    MoreCommentsFetched {
        tab_id: TabId,
        stub_id: String,
        result: Result<Vec<RedditCommentNode>, RedditClientError>,
    },
    // Settings messages
    SetDefaultSubredditSort(RedditListingSort),
    SetDefaultCommentSort(RedditCommentSort),
    StepMaxCommentIndentDepth(i32),
    SetMaxCommentIndentDepth(u16),
    StepAutoRefreshStaleMins(i32),
    SetAutoRefreshStaleMins(u32),
    ToggleBlurNsfw(bool),
    ToggleBlurSpoiler(bool),
    SetCardWidthMode(CardWidthMode),
    SetMaxCardWidthInput(String),
    CommitMaxCardWidthInput,
    StepMaxCardWidthPx(i32),
    SetMaxCardWidthPx(u32),
    ToggleInheritGlobalArchive(bool),
    SetRetentionPolicy(RetentionPolicy),
    ToggleArchiveDownloadMedia(bool),
    SetRollingMaxAgeDaysInput(String),
    CommitRollingMaxAgeDaysInput,
    StepRollingMaxAgeDays(i32),
    SetRollingMaxAgeDays(u32),
    SetRollingMaxSizeMibInput(String),
    CommitRollingMaxSizeMibInput,
    StepRollingMaxSizeMib(i32),
    SetRollingMaxSizeMib(u32),
    PruneRollingCache,
    StoreStatsLoaded(RedditStoreStats),
    SetCustomDataDirText(String),
    ResetCustomDataDir,
    SetUserAgent(String),
    StepRequestIntervalMs(i64),
    SetRequestIntervalMs(u64),
    ToggleEnforceRateLimits(bool),
    SetFilterRulesText(String),
    RevealStub {
        tab_id: TabId,
        item_key: String,
    },
    AuthRecoveryAction {
        tab_id: TabId,
        action: AuthRecoveryAction,
    },
    SyncViewport {
        tab_id: TabId,
        scroll_y: f32,
        viewport_height: f32,
    },
    MediaFetched {
        tab_id: TabId,
        key: MediaKey,
        url: String,
        is_orig: bool,
        bytes: Option<Vec<u8>>,
    },
    ActivateMediaTile {
        tab_id: TabId,
        item_key: u64,
        full_url: String,
        is_video: bool,
    },
    ToggleMediaZoom {
        tab_id: TabId,
        item_key: u64,
        full_url: String,
    },
    ToggleThreadViewMode(TabId),
    SetDefaultThreadViewMode(RedditThreadViewMode),
    SaveMedia {
        tab_id: TabId,
        url: String,
        suggested_name: String,
        save_as: bool,
    },
    SaveMediaDialogPicked {
        tab_id: TabId,
        url: String,
        dest: Option<PathBuf>,
    },
    SavedMediaComplete {
        tab_id: TabId,
        result: Result<PathBuf, String>,
    },
}

enum SaveMediaDestination {
    UniqueInDir { dir: PathBuf, suggested_name: String },
    ExplicitPath(PathBuf),
}

fn scroll_intent_from_target(
    tab_id: TabId,
    target: StreamScrollTarget<String>,
) -> ScrollIntent {
    match target {
        StreamScrollTarget::SnapStart => ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::SnapTop,
        },
        StreamScrollTarget::SnapEnd => ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::SnapBottom,
        },
        StreamScrollTarget::FocusStep { index, is_down, .. } => ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
        },
        StreamScrollTarget::FocusBody { index, is_down, .. } => ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
        },
        StreamScrollTarget::AlignEdge {
            index, align_top, ..
        } => ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
        },
        StreamScrollTarget::AlignBody {
            index, align_top, ..
        } => ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: index as u64,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
        },
    }
}

fn compute_search_matches(
    sess: &RedditTabSession,
    settings: &RedditSettings,
    query: &str,
) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let cards = sess.project_cards(settings, TimestampDisplayMode::SystemTime);
    cards
        .iter()
        .enumerate()
        .filter(|(_, (_, spec))| {
            spec.header_items.iter().any(|h| match h {
                card_spec::RedditHeaderItem::Badge { label, .. } => {
                    label.to_ascii_lowercase().contains(&q)
                }
                card_spec::RedditHeaderItem::Text { text, .. } => {
                    text.to_ascii_lowercase().contains(&q)
                }
            }) || spec
                .body_spans
                .iter()
                .any(|s| s.text.to_ascii_lowercase().contains(&q))
        })
        .map(|(idx, _)| idx)
        .collect()
}

/// Toolkit-independent [`PluginCore`] for `RedditPlugin`.
pub struct RedditCore {
    pub settings: RedditSettings,
    pub global_archive: ArchiveSettings,
    pub cookies: SharedCookieStore,
    pub client: RedditClient,
    pub store: RedditStore,
    pub cached_store_stats: RedditStoreStats,
    pub max_card_width_draft: String,
    pub archive_drafts: ArchiveSettingsDrafts,
    pub default_data_dir: PathBuf,
    pub rolling_cache_dir: PathBuf,
    pub saved_media_dir: PathBuf,
    pub default_saved_media_dir: PathBuf,
    pub shell_user_agent: Option<String>,
    pub allow_account_cookies_in_private: bool,
    pub is_sandboxed: bool,
    pub default_session: RedditTabSession,
}

impl Default for RedditCore {
    fn default() -> Self {
        Self::new()
    }
}

impl RedditCore {
    pub fn new() -> Self {
        let default_dir = std::env::temp_dir().join("scry-reddit-default");
        let rolling_cache_dir = default_dir.join("rolling_media");
        let saved_media_dir = default_dir.join("saved_media");
        let cookies = SharedCookieStore::in_memory_with_specs(
            "reddit.com",
            &reddit_cookie_domain_specs(),
        );
        let settings = RedditSettings::default();
        let global_archive = ArchiveSettings::default();
        let client = RedditClient::new(
            cookies.clone(),
            settings.request_interval_ms,
            settings.enforce_rate_limits,
        );
        let store =
            RedditStore::new_with_rolling_dir(default_dir.clone(), rolling_cache_dir.clone());
        let archive_drafts =
            ArchiveSettingsDrafts::from_settings(settings.archive_override.settings);
        Self {
            archive_drafts,
            settings,
            global_archive,
            cookies,
            client,
            store,
            cached_store_stats: RedditStoreStats::default(),
            max_card_width_draft: crate::model::settings::DEFAULT_REDDIT_MAX_CARD_WIDTH_PX
                .to_string(),
            default_data_dir: default_dir,
            rolling_cache_dir,
            default_saved_media_dir: saved_media_dir.clone(),
            saved_media_dir,
            shell_user_agent: None,
            allow_account_cookies_in_private: false,
            is_sandboxed: false,
            default_session: RedditTabSession::default(),
        }
    }

    /// Creates a `RedditCore` pointed at a custom base URL (for loopback integration tests).
    pub fn with_base_url(base_url: impl Into<String>, data_dir: PathBuf) -> Self {
        let mut core = Self::new();
        core.default_data_dir = data_dir.clone();
        core.rolling_cache_dir = data_dir.join("rolling_media");
        core.saved_media_dir = data_dir.join("saved_media");
        core.default_saved_media_dir = core.saved_media_dir.clone();
        core.store =
            RedditStore::new_with_rolling_dir(data_dir, core.rolling_cache_dir.clone());
        core.client = RedditClient::with_base_url(
            base_url,
            core.cookies.clone(),
            core.settings.request_interval_ms,
            core.settings.enforce_rate_limits,
        );
        core
    }

    /// Resolves effective [`ArchiveSettings`] for `RedditPlugin`, combining shell defaults
    /// (`self.global_archive`) with any per-plugin override (`self.settings.archive_override`).
    pub fn effective_archive(&self) -> ArchiveSettings {
        self.settings.effective_archive(self.global_archive)
    }

    fn sync_archive_drafts(&mut self) {
        self.archive_drafts
            .sync_from(self.settings.archive_override.settings);
    }

    fn effective_data_dir(&self) -> PathBuf {
        self.settings
            .custom_data_dir
            .clone()
            .unwrap_or_else(|| self.default_data_dir.clone())
    }

    fn refresh_store_path(&mut self) {
        self.store = RedditStore::new_with_rolling_dir(
            self.effective_data_dir(),
            self.rolling_cache_dir.clone(),
        );
    }

    fn spawn_refresh_store_stats(&self) -> PluginTask<RedditMessage> {
        let store = self.store.clone();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || store.stats())
                .await
                .unwrap_or_default();
            RedditMessage::StoreStatsLoaded(stats)
        })
    }

    fn spawn_save_listing(
        &self,
        cache_key: String,
        page: RedditListingPage,
        archive: ArchiveSettings,
        now_unix: i64,
    ) -> PluginTask<RedditMessage> {
        let store = self.store.clone();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || {
                if let Err(e) = store.save_listing(&cache_key, &page, archive, now_unix) {
                    tracing::warn!(target: "scry::reddit", "Failed to cache Reddit listing: {e}");
                }
                store.stats()
            })
            .await
            .unwrap_or_default();
            RedditMessage::StoreStatsLoaded(stats)
        })
    }

    fn spawn_save_thread(
        &self,
        tree: RedditCommentTree,
        archive: ArchiveSettings,
        explicit_archive: bool,
        full_media_archived: bool,
        now_unix: i64,
    ) -> PluginTask<RedditMessage> {
        let store = self.store.clone();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || {
                if let Err(e) = store.save_thread(
                    &tree,
                    archive,
                    explicit_archive,
                    full_media_archived,
                    now_unix,
                ) {
                    tracing::warn!(target: "scry::reddit", "Failed to save Reddit thread: {e}");
                }
                store.stats()
            })
            .await
            .unwrap_or_default();
            RedditMessage::StoreStatsLoaded(stats)
        })
    }

    fn spawn_set_thread_archived(
        &self,
        submission_id: String,
        archived: bool,
    ) -> PluginTask<RedditMessage> {
        let store = self.store.clone();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || {
                if let Err(e) = store.set_thread_archived(&submission_id, archived) {
                    tracing::warn!(target: "scry::reddit", "Failed to update thread archived flag: {e}");
                }
                store.stats()
            })
            .await
            .unwrap_or_default();
            RedditMessage::StoreStatsLoaded(stats)
        })
    }

    fn spawn_delete_thread(&self, submission_id: String) -> PluginTask<RedditMessage> {
        let store = self.store.clone();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || {
                if let Err(e) = store.delete_thread(&submission_id) {
                    tracing::warn!(target: "scry::reddit", "Failed to delete Reddit thread: {e}");
                }
                store.stats()
            })
            .await
            .unwrap_or_default();
            RedditMessage::StoreStatsLoaded(stats)
        })
    }

    fn spawn_prune_rolling_cache(&self, archive: ArchiveSettings, now_unix: i64) -> PluginTask<RedditMessage> {
        let store = self.store.clone();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || {
                if let Err(e) = store.prune_rolling_cache(archive, now_unix) {
                    tracing::warn!(target: "scry::reddit", "Failed to prune Reddit rolling cache: {e}");
                }
                store.stats()
            })
            .await
            .unwrap_or_default();
            RedditMessage::StoreStatsLoaded(stats)
        })
    }

    fn seed_persisted_media_urls(&self, sess: &mut RedditTabSession, tree: &RedditCommentTree) {
        for url in Self::collect_full_media_urls_for_tree(tree) {
            if !sess.archived_media_urls.contains(&url) && self.store.has_persisted_media(&url) {
                sess.archived_media_urls.insert(url);
            }
        }
    }

    /// Resolves the target directory for shared `Open in File Manager` (`Ctrl+e`) without
    /// creating empty permanent folders. Strict no-op (`None`) in `PrivateTab`s.
    pub fn resolve_file_explorer_target(
        &self,
        sess: Option<&RedditTabSession>,
        is_private: bool,
    ) -> Option<PathBuf> {
        if is_private {
            return None;
        }
        if let Some(sess) = sess
            && let Some(tree) = &sess.thread
        {
            if sess.archive_state.is_archived {
                return Some(if self.store.media_dir().is_dir() {
                    self.store.media_dir().to_path_buf()
                } else {
                    self.store.root_dir().to_path_buf()
                });
            }
            if self
                .store
                .load_thread_archive_flags(&tree.submission.id)
                .ok()
                .flatten()
                .is_some()
            {
                return Some(if self.store.rolling_media_dir().is_dir() {
                    self.store.rolling_media_dir().to_path_buf()
                } else {
                    self.store.root_dir().to_path_buf()
                });
            }
        }
        Some(self.saved_media_dir.clone())
    }

    fn spawn_save_media_task(
        &self,
        tab_id: TabId,
        url: String,
        cached_ram_bytes: Option<std::sync::Arc<[u8]>>,
        is_private: bool,
        target: SaveMediaDestination,
    ) -> PluginTask<RedditMessage> {
        let client = self.client.clone();
        let store = self.store.clone();
        let ua = self.effective_user_agent();
        PluginTask::future(async move {
            let bytes_res: Result<Vec<u8>, String> = if let Some(ram) = cached_ram_bytes
                && !ram.is_empty()
            {
                Ok(ram.to_vec())
            } else {
                let disk_bytes = if !is_private {
                    let store_bg = store.clone();
                    let url_bg = url.clone();
                    tokio::task::spawn_blocking(move || {
                        for path in [
                            store_bg.media_path_for_url(&url_bg),
                            store_bg.rolling_media_path_for_url(&url_bg),
                        ] {
                            if path.is_file()
                                && let Ok(b) = std::fs::read(&path)
                                && !b.is_empty()
                            {
                                return Some(b);
                            }
                        }
                        None
                    })
                    .await
                    .ok()
                    .flatten()
                } else {
                    None
                };
                if let Some(b) = disk_bytes {
                    Ok(b)
                } else {
                    client
                        .fetch_media_bytes(&url, &ua)
                        .await
                        .map_err(|e| e.to_string())
                }
            };

            let result = match bytes_res {
                Ok(bytes) => {
                    match scry_runtime::verified_io::verify_media_payload(&bytes, None) {
                        Ok(_) => tokio::task::spawn_blocking(move || match target {
                            SaveMediaDestination::UniqueInDir {
                                dir,
                                suggested_name,
                            } => write_saved_media_unique(&dir, &suggested_name, &bytes),
                            SaveMediaDestination::ExplicitPath(dest) => {
                                write_saved_media_to_path(&dest, &bytes)
                            }
                        })
                        .await
                        .map_err(|e| format!("Save media task join error: {e}"))
                        .and_then(|r| r),
                        Err(e) => Err(e),
                    }
                }
                Err(e) => Err(e),
            };
            RedditMessage::SavedMediaComplete { tab_id, result }
        })
    }

    fn effective_user_agent(&self) -> String {
        self.settings
            .effective_user_agent(self.shell_user_agent.as_deref())
    }

    fn spawn_fetch_route(
        &self,
        tab_id: TabId,
        route: RedditRoute,
        after: Option<String>,
        is_private: bool,
    ) -> PluginTask<RedditMessage> {
        let client = self.client.clone();
        let ua = self.effective_user_agent();
        let allow_priv = self.allow_account_cookies_in_private;
        let append = after.is_some();

        match route {
            RedditRoute::Thread { .. } => {
                let r = route.clone();
                PluginTask::future(async move {
                    let result = client
                        .fetch_thread(&r, &ua, is_private, allow_priv)
                        .await
                        .map(Box::new);
                    RedditMessage::ThreadFetched {
                        tab_id,
                        route: r,
                        result,
                    }
                })
            }
            _ => {
                let r = route.clone();
                PluginTask::future(async move {
                    let result = client
                        .fetch_listing(&r, after.as_deref(), &ua, is_private, allow_priv)
                        .await;
                    RedditMessage::ListingFetched {
                        tab_id,
                        route: r,
                        append,
                        result,
                    }
                })
            }
        }
    }

    fn load_route_for_tab(
        &self,
        tab_id: TabId,
        route: &RedditRoute,
        state: &mut PluginStateRef<'_, RedditRoute, RedditTabSession>,
        is_private: bool,
        force_remote: bool,
    ) -> Option<PluginTask<RedditMessage>> {
        let now = chrono::Utc::now().timestamp();
        let session = state.tab_or_default(tab_id, is_private);
        session.route = route.clone();
        session.error_message = None;
        session.auth_recovery = None;

        if !force_remote && !is_private {
            match route {
                RedditRoute::Thread {
                    submission_id,
                    comment_id,
                    sort,
                    ..
                } => {
                    if comment_id.is_none()
                        && sort.is_none()
                        && let Ok(Some(rec)) = self.store.load_thread(submission_id)
                    {
                        let tree = rec.tree;
                        self.seed_persisted_media_urls(session, &tree);
                        session.thread = Some(tree);
                        session.listing = None;
                        session.archive_state = ThreadArchiveState {
                            is_archived: rec.archived,
                            is_full_media_archived: rec.full_media_archived,
                            full_media_downloading: false,
                            explicitly_unarchived: false,
                        };
                        session.last_refreshed_unix = Some(rec.cached_at_unix);
                        session.loading = false;
                        if !is_cache_stale(
                            rec.cached_at_unix,
                            self.settings.auto_refresh_stale_pages_mins,
                            now,
                        ) {
                            let thumb_urls = Self::collect_thumb_urls_for_session(session);
                            let task = self.spawn_media_downloads(tab_id, session, thumb_urls, false);
                            return Some(task);
                        }
                    }
                }
                _ => {
                    if let Ok(Some(rec)) = self.store.load_listing(&route.cache_key()) {
                        session.listing = Some(rec.page);
                        session.thread = None;
                        session.last_refreshed_unix = Some(rec.cached_at_unix);
                        session.loading = false;
                        if !is_cache_stale(
                            rec.cached_at_unix,
                            self.settings.auto_refresh_stale_pages_mins,
                            now,
                        ) {
                            let thumb_urls = Self::collect_thumb_urls_for_session(session);
                            let task = self.spawn_media_downloads(tab_id, session, thumb_urls, false);
                            return Some(task);
                        }
                    }
                }
            }
        }

        session.loading = true;
        Some(self.spawn_fetch_route(tab_id, route.clone(), None, is_private))
    }

    fn collect_thumb_urls_for_submission(sub: &RedditSubmission, out: &mut Vec<String>) {
        match &sub.media {
            RedditMediaKind::SelfText => {}
            RedditMediaKind::Image { url, thumb_url, .. } => {
                out.push(thumb_url.clone().unwrap_or_else(|| url.clone()));
            }
            RedditMediaKind::Gallery { items } => {
                for item in items.iter().take(4) {
                    out.push(item.thumb_url.clone().unwrap_or_else(|| item.url.clone()));
                }
            }
            RedditMediaKind::Video {
                poster_url: Some(p),
                ..
            } => {
                out.push(p.clone());
            }
            RedditMediaKind::Video { poster_url: None, .. } => {}
            RedditMediaKind::ExternalLink {
                thumb_url: Some(t), ..
            } => {
                out.push(t.clone());
            }
            RedditMediaKind::ExternalLink { thumb_url: None, .. } => {}
        }
    }

    fn collect_comment_media_urls(nodes: &[RedditCommentNode], out: &mut Vec<String>) {
        for node in nodes {
            if let RedditCommentNode::Comment { comment, replies } = node {
                for m in &comment.inline_media {
                    out.push(m.thumb_url.clone().unwrap_or_else(|| m.url.clone()));
                }
                Self::collect_comment_media_urls(replies, out);
            }
        }
    }

    fn collect_thumb_urls_for_session(sess: &RedditTabSession) -> Vec<String> {
        let mut urls = Vec::new();
        if let Some(tree) = &sess.thread {
            Self::collect_thumb_urls_for_submission(&tree.submission, &mut urls);
            Self::collect_comment_media_urls(&tree.roots, &mut urls);
        } else if let Some(page) = &sess.listing {
            for sub in &page.submissions {
                Self::collect_thumb_urls_for_submission(sub, &mut urls);
            }
        }
        urls
    }

    fn spawn_media_downloads(
        &self,
        tab_id: TabId,
        sess: &mut RedditTabSession,
        urls: Vec<String>,
        is_orig: bool,
    ) -> PluginTask<RedditMessage> {
        let mut tasks = Vec::new();
        let ua = self.effective_user_agent();
        for url in urls {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                continue;
            }
            if sess.downloaded_media.contains_key(&url) || !sess.inflight_media.insert(url.clone())
            {
                continue;
            }
            let key = reddit_media_key(tab_id, is_orig, &url);
            let client = self.client.clone();
            let ua_clone = ua.clone();
            tasks.push(PluginTask::future(async move {
                let bytes = client.fetch_media_bytes(&url, &ua_clone).await.ok();
                RedditMessage::MediaFetched {
                    tab_id,
                    key,
                    url,
                    is_orig,
                    bytes,
                }
            }));
        }
        if tasks.is_empty() {
            PluginTask::none()
        } else {
            PluginTask::batch(tasks)
        }
    }

    fn collect_comment_full_media_urls(nodes: &[RedditCommentNode], out: &mut Vec<String>) {
        for node in nodes {
            if let RedditCommentNode::Comment { comment, replies } = node {
                for m in &comment.inline_media {
                    out.push(m.url.clone());
                }
                Self::collect_comment_full_media_urls(replies, out);
            }
        }
    }

    /// Collects all unique HTTP(S) submission and inline comment media URLs for a thread
    /// so `Archive Full` (`FullMediaArchive`) persists complete local copies.
    pub fn collect_full_media_urls_for_tree(tree: &RedditCommentTree) -> Vec<String> {
        let mut raw = Vec::new();
        match &tree.submission.media {
            RedditMediaKind::Image { url, .. } => raw.push(url.clone()),
            RedditMediaKind::Gallery { items } => {
                for item in items {
                    raw.push(item.url.clone());
                }
            }
            RedditMediaKind::Video {
                poster_url: Some(p),
                ..
            } => raw.push(p.clone()),
            RedditMediaKind::ExternalLink {
                thumb_url: Some(t), ..
            } => raw.push(t.clone()),
            _ => {}
        }
        Self::collect_comment_full_media_urls(&tree.roots, &mut raw);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for url in raw {
            if (url.starts_with("http://") || url.starts_with("https://"))
                && seen.insert(url.clone())
            {
                out.push(url);
            }
        }
        out
    }

    fn spawn_full_media_archive_downloads(
        &self,
        tab_id: TabId,
        sess: &mut RedditTabSession,
        tree: &RedditCommentTree,
    ) -> PluginTask<RedditMessage> {
        let urls = Self::collect_full_media_urls_for_tree(tree);
        if urls.is_empty() {
            sess.archive_state.finish_full_media_download(true);
            return PluginTask::none();
        }
        let mut tasks = Vec::new();
        let ua = self.effective_user_agent();
        let submission_id = tree.submission.id.clone();
        for url in urls {
            if sess.archived_media_urls.contains(&url) {
                continue;
            }
            if self.store.has_persisted_media(&url) {
                sess.archived_media_urls.insert(url);
                continue;
            }
            sess.full_media_inflight = sess.full_media_inflight.saturating_add(1);
            let client = self.client.clone();
            let store = self.store.clone();
            let ua_clone = ua.clone();
            let sub_id_clone = submission_id.clone();
            tasks.push(PluginTask::future(async move {
                let persisted_path = match client.fetch_media_bytes(&url, &ua_clone).await {
                    Ok(bytes) => {
                        let store_bg = store.clone();
                        let url_bg = url.clone();
                        let now = chrono::Utc::now().timestamp();
                        match tokio::task::spawn_blocking(move || {
                            store_bg.persist_verified_image_for_submission(
                                Some(&sub_id_clone),
                                &url_bg,
                                &bytes,
                                now,
                            )
                        })
                        .await
                        {
                            Ok(Ok(path)) => Some(path),
                            Ok(Err(e)) => {
                                tracing::warn!(
                                    target: "scry::reddit",
                                    "Archive media persist failed for {url}: {e}"
                                );
                                None
                            }
                            Err(e) => {
                                tracing::warn!(
                                    target: "scry::reddit",
                                    "Archive media task join error: {e}"
                                );
                                None
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            target: "scry::reddit",
                            "Archive media download failed for {url}: {e}"
                        );
                        None
                    }
                };
                RedditMessage::ArchiveMediaPersisted {
                    tab_id,
                    url,
                    persisted_path,
                }
            }));
        }
        if tasks.is_empty() {
            if sess.full_media_inflight == 0 {
                let all_verified = !sess.has_missing_archive_media();
                sess.archive_state.finish_full_media_download(all_verified);
            }
            PluginTask::none()
        } else {
            PluginTask::batch(tasks)
        }
    }
}

impl PluginCore for RedditCore {
    type Route = RedditRoute;
    type TabState = RedditTabSession;
    type Message = RedditMessage;
    type Settings = RedditSettings;

    fn id(&self) -> &'static str {
        REDDIT_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "Reddit"
    }

    fn short_display_name(&self) -> &str {
        "Reddit"
    }

    fn description(&self) -> &'static str {
        "Read-only Reddit (reddit.com / redd.it) browsing, comment trees, and local archiving"
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.default_data_dir = ctx.plugin_data_dir.clone();
        self.rolling_cache_dir = ctx.rolling_cache_dir.clone();
        self.saved_media_dir = ctx.saved_media_dir.clone();
        self.default_saved_media_dir = ctx.saved_media_dir.clone();
        self.is_sandboxed = ctx.is_sandboxed;
        self.shell_user_agent = Some(ctx.default_user_agent.clone());
        self.allow_account_cookies_in_private = ctx.use_account_cookies_in_private_tabs;
        self.cookies = SharedCookieStore::load_from_path(
            ctx.plugin_data_dir.join("cookies.json"),
            "reddit.com",
            &reddit_cookie_domain_specs(),
        );
        self.settings = settings;
        self.max_card_width_draft = self.settings.max_card_width_px.to_string();
        self.sync_archive_drafts();
        self.refresh_store_path();
        self.client = RedditClient::new(
            self.cookies.clone(),
            self.settings.request_interval_ms,
            self.settings.enforce_rate_limits,
        );
        self.spawn_refresh_store_stats()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn apply_settings(
        &mut self,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        self.settings = settings;
        self.max_card_width_draft = self.settings.max_card_width_px.to_string();
        self.sync_archive_drafts();
        self.refresh_store_path();
        self.client.set_rate_limit_config(
            self.settings.request_interval_ms,
            self.settings.enforce_rate_limits,
        );
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.global_archive = settings.archive;
        self.saved_media_dir = settings
            .saved_media_dir_override
            .clone()
            .unwrap_or_else(|| self.default_saved_media_dir.clone());
    }

    fn cookie_store(&self) -> Option<SharedCookieStore> {
        Some(self.cookies.clone())
    }

    fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
        reddit_cookie_domain_specs()
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(route.canonical_url()),
            default_title: route.default_title(),
            display_type: match route {
                RedditRoute::Subreddit { .. } => "Subreddit".to_string(),
                RedditRoute::Thread { .. } => "Thread".to_string(),
                RedditRoute::User { .. } => "User".to_string(),
                RedditRoute::Search { .. } => "Search".to_string(),
            },
            icon: "🔴".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        raw: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let route = RedditRoute::parse(raw)?;
        let title = route.default_title();
        Some((
            NavAction::FocusOrOpen {
                title,
                route,
                focus: true,
            },
            PluginTask::none(),
        ))
    }

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        vec![(
            "r/popular".to_string(),
            RedditRoute::Subreddit {
                subreddit: "popular".to_string(),
                sort: self.settings.default_subreddit_sort,
                time: None,
            },
        )]
    }

    fn sidebar_header_actions(&self, _ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        vec![PluginHeaderAction {
            action_id: "open_popular".to_string(),
            icon: "🔴".to_string(),
            label: "r/popular".to_string(),
            is_active: false,
        }]
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        vec![PluginKeybindSpec::tab(
            "toggle_thread_mode",
            "Toggle Threaded / Flat Chronological View",
            ["v"],
            Some("Reddit"),
        )]
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn update(
        &mut self,
        _ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut out = PluginOutcome::none();
        match msg {
            RedditMessage::RefreshTab(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(route) = state.route(tab_id).cloned()
                    && let Some(task) =
                        self.load_route_for_tab(tab_id, &route, &mut state, is_priv, true)
                {
                    out.tasks = task;
                }
            }
            RedditMessage::LoadMoreListing(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id)
                    && !sess.loading_more
                    && let Some(after) = sess.listing.as_ref().and_then(|l| l.after.clone())
                {
                    let route = sess.route.clone();
                    sess.loading_more = true;
                    out.tasks = self.spawn_fetch_route(tab_id, route, Some(after), is_priv);
                }
            }
            RedditMessage::LoadMoreComments {
                tab_id,
                stub_id,
                children_ids,
                depth,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab(tab_id)
                    && let Some(tree) = &sess.thread
                {
                    let link_fullname = tree.submission.fullname.clone();
                    let client = self.client.clone();
                    let ua = self.effective_user_agent();
                    let allow_priv = self.allow_account_cookies_in_private;
                    out.tasks = PluginTask::future(async move {
                        let result = client
                            .fetch_more_children(
                                &link_fullname,
                                &children_ids,
                                depth,
                                &ua,
                                is_priv,
                                allow_priv,
                            )
                            .await;
                        RedditMessage::MoreCommentsFetched {
                            tab_id,
                            stub_id,
                            result,
                        }
                    });
                }
            }
            RedditMessage::ToggleCollapseComment { tab_id, comment_id } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let was_collapsed = sess.collapsed_comments.remove(&comment_id);
                    if !was_collapsed {
                        sess.collapsed_comments.insert(comment_id.clone());
                    }
                    let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let target_key = format!("c:{comment_id}");
                    if let Some(idx) = cards.iter().position(|(k, _)| k == &target_key) {
                        sess.stream.focused_idx = idx;
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: idx as u64,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: if was_collapsed {
                                    ScrollAlignMode::ExpandedCard
                                } else {
                                    ScrollAlignMode::CollapsedCard
                                },
                            },
                        });
                    }
                }
            }
            RedditMessage::RevealSensitive {
                tab_id,
                submission_id,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.revealed_sensitive.insert(submission_id.clone());
                    let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let target_key = format!("sub:{submission_id}");
                    if let Some(idx) = cards.iter().position(|(k, _)| k == &target_key) {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: idx as u64,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::ExpandedCard,
                            },
                        });
                    }
                }
            }
            RedditMessage::ToggleArchiveThread(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(tree) = sess.thread.clone()
                {
                    let effective = self.effective_archive();
                    let now = chrono::Utc::now().timestamp();
                    if let Some(effect) = sess.archive_state.toggle_archive(is_priv, effective) {
                        match effect {
                            ArchiveToggleEffect::Archive {
                                download_full_media,
                            } => {
                                let save_task = self.spawn_save_thread(
                                    tree.clone(),
                                    effective,
                                    true,
                                    download_full_media,
                                    now,
                                );
                                let media_task = if download_full_media {
                                    self.spawn_full_media_archive_downloads(tab_id, sess, &tree)
                                } else {
                                    PluginTask::none()
                                };
                                out.tasks = PluginTask::batch(vec![save_task, media_task]);
                            }
                            ArchiveToggleEffect::DemoteToRolling => {
                                sess.archived_media_urls.clear();
                                sess.full_media_inflight = 0;
                                out.tasks =
                                    self.spawn_set_thread_archived(tree.submission.id, false);
                            }
                            ArchiveToggleEffect::RemoveFromArchive => {
                                sess.archived_media_urls.clear();
                                sess.full_media_inflight = 0;
                                out.tasks = self.spawn_delete_thread(tree.submission.id);
                            }
                        }
                    }
                }
            }
            RedditMessage::ArchiveThreadFullMedia(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(tree) = sess.thread.clone()
                    && sess.archive_state.request_full_media(is_priv)
                {
                    let effective = self.effective_archive();
                    let now = chrono::Utc::now().timestamp();
                    let save_task = self.spawn_save_thread(tree.clone(), effective, true, true, now);
                    let media_task = self.spawn_full_media_archive_downloads(tab_id, sess, &tree);
                    out.tasks = PluginTask::batch(vec![save_task, media_task]);
                }
            }
            RedditMessage::ArchiveMediaPersisted {
                tab_id,
                url,
                persisted_path,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.full_media_inflight = sess.full_media_inflight.saturating_sub(1);
                    if persisted_path.is_some() {
                        sess.archived_media_urls.insert(url);
                    }
                    if sess.full_media_inflight == 0 {
                        let all_verified = !sess.has_missing_archive_media();
                        sess.archive_state.finish_full_media_download(all_verified);
                        out.tasks = self.spawn_refresh_store_stats();
                    }
                }
            }
            RedditMessage::SetFilterQuery { tab_id, query } => {
                let is_priv = state.is_tab_private(tab_id);
                state.tab_or_default(tab_id, is_priv).filter_query = query;
            }
            RedditMessage::SelectListingSort { tab_id, sort } => {
                if let Some(route) = state.route(tab_id) {
                    let new_route = match route {
                        RedditRoute::Subreddit {
                            subreddit, time, ..
                        } => Some(RedditRoute::Subreddit {
                            subreddit: subreddit.clone(),
                            sort,
                            time: if sort == RedditListingSort::Top {
                                Some(time.unwrap_or_default())
                            } else {
                                None
                            },
                        }),
                        RedditRoute::User {
                            username,
                            tab,
                            time,
                            ..
                        } => Some(RedditRoute::User {
                            username: username.clone(),
                            tab: *tab,
                            sort,
                            time: if sort == RedditListingSort::Top {
                                Some(time.unwrap_or_default())
                            } else {
                                None
                            },
                        }),
                        _ => None,
                    };
                    if let Some(r) = new_route {
                        let title = r.default_title();
                        out.nav_actions
                            .push((Some(tab_id), NavAction::ReplaceActive { title, route: r }));
                    }
                }
            }
            RedditMessage::SelectTimeRange { tab_id, time } => {
                if let Some(route) = state.route(tab_id) {
                    let new_route = match route {
                        RedditRoute::Subreddit {
                            subreddit, sort, ..
                        } => Some(RedditRoute::Subreddit {
                            subreddit: subreddit.clone(),
                            sort: *sort,
                            time: Some(time),
                        }),
                        RedditRoute::User {
                            username,
                            tab,
                            sort,
                            ..
                        } => Some(RedditRoute::User {
                            username: username.clone(),
                            tab: *tab,
                            sort: *sort,
                            time: Some(time),
                        }),
                        RedditRoute::Search {
                            query,
                            subreddit,
                            sort,
                            ..
                        } => Some(RedditRoute::Search {
                            query: query.clone(),
                            subreddit: subreddit.clone(),
                            sort: *sort,
                            time: Some(time),
                        }),
                        RedditRoute::Thread { .. } => None,
                    };
                    if let Some(r) = new_route {
                        let title = r.default_title();
                        out.nav_actions
                            .push((Some(tab_id), NavAction::ReplaceActive { title, route: r }));
                    }
                }
            }
            RedditMessage::SelectCommentSort { tab_id, sort } => {
                if let Some(RedditRoute::Thread {
                    subreddit,
                    submission_id,
                    slug,
                    comment_id,
                    ..
                }) = state.route(tab_id)
                {
                    let r = RedditRoute::Thread {
                        subreddit: subreddit.clone(),
                        submission_id: submission_id.clone(),
                        slug: slug.clone(),
                        comment_id: comment_id.clone(),
                        sort: Some(sort),
                    };
                    let title = r.default_title();
                    out.nav_actions
                        .push((Some(tab_id), NavAction::ReplaceActive { title, route: r }));
                }
            }
            RedditMessage::SelectUserTab { tab_id, tab } => {
                if let Some(RedditRoute::User {
                    username,
                    sort,
                    time,
                    ..
                }) = state.route(tab_id)
                {
                    let r = RedditRoute::User {
                        username: username.clone(),
                        tab,
                        sort: *sort,
                        time: *time,
                    };
                    let title = r.default_title();
                    out.nav_actions
                        .push((Some(tab_id), NavAction::ReplaceActive { title, route: r }));
                }
            }
            RedditMessage::SelectSearchSort { tab_id, sort } => {
                if let Some(RedditRoute::Search {
                    query,
                    subreddit,
                    time,
                    ..
                }) = state.route(tab_id)
                {
                    let r = RedditRoute::Search {
                        query: query.clone(),
                        subreddit: subreddit.clone(),
                        sort,
                        time: *time,
                    };
                    let title = r.default_title();
                    out.nav_actions
                        .push((Some(tab_id), NavAction::ReplaceActive { title, route: r }));
                }
            }
            RedditMessage::OpenLink { tab_id, target } => match target {
                RedditLinkTarget::Route(route) => {
                    let title = route.default_title();
                    out.nav_actions
                        .push((Some(tab_id), NavAction::OpenNew { title, route }));
                }
                RedditLinkTarget::ExternalUrl(url) => {
                    out.cross_url_actions.push(CrossUrlRequest {
                        source_tab: Some(tab_id),
                        url,
                        mode: CrossUrlMode::ForceExternal,
                    });
                }
                RedditLinkTarget::ExternalVideo(url) => {
                    let player = scry_runtime::ExternalMediaPlayer::new();
                    let _ = player.play_url(&url, self.is_sandboxed);
                }
                RedditLinkTarget::ToggleCollapse(comment_id) => {
                    return self.update(
                        _ctx,
                        state,
                        RedditMessage::ToggleCollapseComment { tab_id, comment_id },
                    );
                }
                RedditLinkTarget::LoadMore {
                    stub_id,
                    children_ids,
                    depth,
                    ..
                } => {
                    return self.update(
                        _ctx,
                        state,
                        RedditMessage::LoadMoreComments {
                            tab_id,
                            stub_id,
                            children_ids,
                            depth,
                        },
                    );
                }
                RedditLinkTarget::ToggleArchiveThread(_) => {
                    return self.update(_ctx, state, RedditMessage::ToggleArchiveThread(tab_id));
                }
                RedditLinkTarget::RevealSensitive(submission_id) => {
                    return self.update(
                        _ctx,
                        state,
                        RedditMessage::RevealSensitive {
                            tab_id,
                            submission_id,
                        },
                    );
                }
                RedditLinkTarget::RevealStub(item_key) => {
                    return self.update(
                        _ctx,
                        state,
                        RedditMessage::RevealStub { tab_id, item_key },
                    );
                }
                RedditLinkTarget::JumpToComment(target_cid) => {
                    if let Some(sess) = state.tabs.get_mut(tab_id) {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let target_idx = if target_cid.is_empty() {
                            Some(0usize)
                        } else {
                            let key = format!("c:{target_cid}");
                            cards.iter().position(|(k, _)| k == &key)
                        };
                        if let Some(idx) = target_idx {
                            let prev_idx = sess.stream.focused_idx;
                            if prev_idx != idx {
                                sess.stream
                                    .jump_list
                                    .record_jump(scry_core::StreamJumpEntry::root(
                                        prev_idx as u64,
                                        sess.stream.scroll_y,
                                    ));
                                sess.stream.focused_idx = idx;
                            }
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: idx as u64,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                                },
                            });
                        }
                    }
                }
            },
            RedditMessage::RevealStub { tab_id, item_key } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.revealed_stubs.insert(item_key.clone());
                    let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    if let Some(idx) = cards.iter().position(|(k, _)| k == &item_key) {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: idx as u64,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::ExpandedCard,
                            },
                        });
                    }
                }
            }
            RedditMessage::SyncViewport {
                tab_id,
                scroll_y,
                viewport_height,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.stream.scroll_y = scroll_y.max(0.0);
                    if viewport_height > 0.0 {
                        sess.stream.viewport_height = viewport_height;
                    }
                }
            }
            RedditMessage::MediaFetched {
                tab_id,
                key,
                url,
                is_orig,
                bytes,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.inflight_media.remove(&url);
                    if let Some(raw_bytes) = bytes
                        && !raw_bytes.is_empty()
                    {
                        let role = if is_orig {
                            EphemeralMediaRole::FullOriginal
                        } else {
                            EphemeralMediaRole::Thumbnail
                        };
                        state
                            .media
                            .store_ephemeral_bytes(tab_id, role, is_priv, &key, raw_bytes);
                        if is_orig {
                            state.media.pin_tab_expanded(tab_id, &key);
                        }
                        sess.downloaded_media.insert(url, key);
                    }
                }
            }
            RedditMessage::ActivateMediaTile {
                tab_id,
                item_key,
                full_url,
                is_video,
            } => {
                if is_video {
                    let player = scry_runtime::ExternalMediaPlayer::new();
                    let _ = player.play_url(&full_url, self.is_sandboxed);
                } else if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let cur = sess.stream.media_expansion_mode(item_key, None);
                    let next = if cur == MediaExpansionMode::Thumbnail {
                        MediaExpansionMode::Fit
                    } else {
                        MediaExpansionMode::Thumbnail
                    };
                    sess.stream.set_media_expansion_mode(item_key, None, next);
                    if next != MediaExpansionMode::Thumbnail {
                        if let Some(k) = sess.downloaded_media.get(&full_url) {
                            state.media.pin_tab_expanded(tab_id, k);
                        } else {
                            out.tasks =
                                self.spawn_media_downloads(tab_id, sess, vec![full_url], true);
                        }
                    } else if let Some(k) = sess.downloaded_media.get(&full_url) {
                        state.media.notify_media_collapsed(Some(tab_id), k);
                    }
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: if next != MediaExpansionMode::Thumbnail {
                                ScrollAlignMode::ExpandedCard
                            } else {
                                ScrollAlignMode::CollapsedCard
                            },
                        },
                    });
                }
            }
            RedditMessage::ToggleMediaZoom {
                tab_id,
                item_key,
                full_url,
            } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let cur = sess.stream.media_expansion_mode(item_key, None);
                    let next = if cur == MediaExpansionMode::FullResolution {
                        MediaExpansionMode::Fit
                    } else {
                        MediaExpansionMode::FullResolution
                    };
                    sess.stream.set_media_expansion_mode(item_key, None, next);
                    if let Some(k) = sess.downloaded_media.get(&full_url) {
                        state.media.pin_tab_expanded(tab_id, k);
                    } else {
                        out.tasks =
                            self.spawn_media_downloads(tab_id, sess, vec![full_url], true);
                    }
                }
            }
            RedditMessage::ToggleThreadViewMode(tab_id) => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let next = sess.effective_thread_view_mode(&self.settings).toggle();
                    sess.thread_view_mode = Some(next);
                    sess.stream.focused_idx = 0;
                    sess.stream.scroll_y = 0.0;
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::SnapTop,
                    });
                }
            }
            RedditMessage::SetDefaultThreadViewMode(mode) => {
                self.settings.thread_view_mode = mode;
                out.save_settings = true;
            }
            RedditMessage::SaveMedia {
                tab_id,
                url,
                suggested_name,
                save_as,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let safe_name = sanitize_saved_media_filename(&suggested_name);
                if save_as {
                    let initial = self.saved_media_dir.join(&safe_name);
                    let url_clone = url.clone();
                    out.file_dialogs.push(FileDialogRequest::save_file(
                        "Save Media As…",
                        Some(initial),
                        "Media",
                        std::iter::empty::<&str>(),
                        move |dest| RedditMessage::SaveMediaDialogPicked {
                            tab_id,
                            url: url_clone.clone(),
                            dest,
                        },
                    ));
                } else {
                    let cached_ram_bytes = state
                        .tab(tab_id)
                        .and_then(|sess| sess.media_key_for_url(&url))
                        .and_then(|k| state.media.get_private_bytes(&k));
                    out.tasks = self.spawn_save_media_task(
                        tab_id,
                        url,
                        cached_ram_bytes,
                        is_priv,
                        SaveMediaDestination::UniqueInDir {
                            dir: self.saved_media_dir.clone(),
                            suggested_name: safe_name,
                        },
                    );
                }
            }
            RedditMessage::SaveMediaDialogPicked { tab_id, url, dest } => {
                if let Some(dest_path) = dest {
                    let is_priv = state.is_tab_private(tab_id);
                    let cached_ram_bytes = state
                        .tab(tab_id)
                        .and_then(|sess| sess.media_key_for_url(&url))
                        .and_then(|k| state.media.get_private_bytes(&k));
                    out.tasks = self.spawn_save_media_task(
                        tab_id,
                        url,
                        cached_ram_bytes,
                        is_priv,
                        SaveMediaDestination::ExplicitPath(dest_path),
                    );
                }
            }
            RedditMessage::SavedMediaComplete { tab_id, result } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    match result {
                        Ok(path) => {
                            let label = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("media");
                            tracing::info!(
                                target: "scry::reddit",
                                "Saved Reddit media to {}",
                                path.display()
                            );
                            sess.saved_media_status = Some(format!("Saved {label}"));
                        }
                        Err(err) => {
                            tracing::warn!(
                                target: "scry::reddit",
                                "Failed to save Reddit media: {err}"
                            );
                            sess.saved_media_status = Some(format!("Save failed: {err}"));
                        }
                    }
                }
            }
            RedditMessage::AuthRecoveryAction { tab_id, action } => {
                let is_priv = state.is_tab_private(tab_id);
                let browser_url = state
                    .tab(tab_id)
                    .and_then(|s| s.auth_recovery.as_ref().map(|r| r.browser_url.clone()))
                    .or_else(|| state.route(tab_id).map(|r| r.canonical_url()))
                    .unwrap_or_else(|| "https://www.reddit.com/".to_string());
                out.auth_recovery_requests.push(AuthRecoveryRequest {
                    tab_id: Some(tab_id),
                    sub_key: None,
                    is_private: is_priv,
                    domain: "reddit.com".to_string(),
                    browser_url,
                    action,
                    sandbox_browser_dirs: Vec::new(),
                });
            }
            RedditMessage::OpenInExternalPlayer(url) => {
                let player = scry_runtime::ExternalMediaPlayer::new();
                if let Err(e) = player.play_url(&url, self.is_sandboxed) {
                    tracing::warn!(target: "scry::reddit", "External player failed for {url}: {e}");
                }
            }
            RedditMessage::ListingFetched {
                tab_id,
                route,
                append,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.loading = false;
                sess.loading_more = false;
                match result {
                    Ok(page) => {
                        let now = chrono::Utc::now().timestamp();
                        sess.error_message = None;
                        sess.auth_recovery = None;
                        sess.last_refreshed_unix = Some(now);
                        if append && let Some(existing) = sess.listing.as_mut() {
                            let seen: HashSet<String> = existing
                                .submissions
                                .iter()
                                .map(|s| s.id.clone())
                                .collect();
                            for sub in page.submissions {
                                if !seen.contains(&sub.id) {
                                    existing.submissions.push(sub);
                                }
                            }
                            existing.after = page.after;
                            existing.before = page.before;
                        } else {
                            sess.listing = Some(page);
                            sess.stream.focused_idx = 0;
                            sess.stream.scroll_y = 0.0;
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::SnapTop,
                            });
                        }
                        let save_task = if !is_priv
                            && let Some(cur) = sess.listing.clone()
                        {
                            self.spawn_save_listing(
                                route.cache_key(),
                                cur,
                                self.effective_archive(),
                                now,
                            )
                        } else {
                            PluginTask::none()
                        };
                        let thumb_urls = Self::collect_thumb_urls_for_session(sess);
                        let thumb_task = self.spawn_media_downloads(tab_id, sess, thumb_urls, false);
                        out.tasks = PluginTask::batch(vec![save_task, thumb_task]);
                    }
                    Err(RedditClientError::AuthRecovery(st)) => {
                        sess.auth_recovery = Some(st);
                    }
                    Err(err) => {
                        sess.error_message = Some(err.to_string());
                    }
                }
            }
            RedditMessage::ThreadFetched {
                tab_id,
                route: _,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.loading = false;
                match result {
                    Ok(tree) => {
                        let tree = *tree;
                        let now = chrono::Utc::now().timestamp();
                        sess.error_message = None;
                        sess.auth_recovery = None;
                        sess.last_refreshed_unix = Some(now);
                        let title = tree.submission.title.clone();
                        let effective = self.effective_archive();

                        let (stored_archived, stored_full_media) = if !is_priv {
                            self.seed_persisted_media_urls(sess, &tree);
                            self.store
                                .load_thread_archive_flags(&tree.submission.id)
                                .ok()
                                .flatten()
                                .map(|f| (f.archived, f.full_media_archived))
                                .unwrap_or((false, false))
                        } else {
                            (false, false)
                        };
                        sess.thread = Some(tree);
                        sess.listing = None;
                        sess.stream.focused_idx = 0;
                        sess.stream.scroll_y = 0.0;
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::SnapTop,
                        });

                        let has_missing_media = !is_priv && sess.has_missing_archive_media();
                        let effect = sess.archive_state.on_thread_refreshed(
                            is_priv,
                            effective,
                            stored_archived,
                            stored_full_media,
                            has_missing_media,
                        );

                        let mut save_task = PluginTask::none();
                        let mut archive_media_task = PluginTask::none();
                        if let Some(tree_clone) = sess.thread.clone() {
                            if effect.persist_permanent || effect.persist_rolling {
                                save_task = self.spawn_save_thread(
                                    tree_clone.clone(),
                                    effective,
                                    effect.persist_permanent,
                                    sess.archive_state.is_full_media_archived,
                                    now,
                                );
                            }
                            if effect.download_missing_full_media {
                                archive_media_task = self
                                    .spawn_full_media_archive_downloads(tab_id, sess, &tree_clone);
                            }
                        }
                        let thumb_urls = Self::collect_thumb_urls_for_session(sess);
                        let thumb_task = self.spawn_media_downloads(tab_id, sess, thumb_urls, false);
                        out.tasks =
                            PluginTask::batch(vec![save_task, thumb_task, archive_media_task]);
                        out.title_updates.push((tab_id, title));
                    }
                    Err(RedditClientError::AuthRecovery(st)) => {
                        sess.auth_recovery = Some(st);
                    }
                    Err(err) => {
                        sess.error_message = Some(err.to_string());
                    }
                }
            }
            RedditMessage::MoreCommentsFetched {
                tab_id,
                stub_id,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id) {
                    match result {
                        Ok(nodes) => {
                            let effective = self.effective_archive();
                            if let Some(tree) = sess.thread.as_mut() {
                                tree.replace_more_stub(&stub_id, nodes);
                            }
                            let mut save_task = PluginTask::none();
                            let mut archive_media_task = PluginTask::none();
                            if let Some(tree_clone) = sess.thread.clone() {
                                if !is_priv {
                                    self.seed_persisted_media_urls(sess, &tree_clone);
                                }
                                let has_missing_media =
                                    !is_priv && sess.has_missing_archive_media();
                                let effect = sess.archive_state.on_thread_refreshed(
                                    is_priv,
                                    effective,
                                    sess.archive_state.is_archived,
                                    sess.archive_state.is_full_media_archived,
                                    has_missing_media,
                                );
                                if effect.persist_permanent || effect.persist_rolling {
                                    let now = chrono::Utc::now().timestamp();
                                    save_task = self.spawn_save_thread(
                                        tree_clone.clone(),
                                        effective,
                                        effect.persist_permanent,
                                        sess.archive_state.is_full_media_archived,
                                        now,
                                    );
                                }
                                if effect.download_missing_full_media {
                                    archive_media_task = self.spawn_full_media_archive_downloads(
                                        tab_id,
                                        sess,
                                        &tree_clone,
                                    );
                                }
                            }
                            let thumb_urls = Self::collect_thumb_urls_for_session(sess);
                            let thumb_task =
                                self.spawn_media_downloads(tab_id, sess, thumb_urls, false);
                            out.tasks =
                                PluginTask::batch(vec![save_task, thumb_task, archive_media_task]);
                        }
                        Err(RedditClientError::AuthRecovery(st)) => {
                            sess.auth_recovery = Some(st);
                        }
                        Err(err) => {
                            sess.error_message = Some(err.to_string());
                        }
                    }
                }
            }
            // Settings mutations
            RedditMessage::SetDefaultSubredditSort(s) => {
                self.settings.default_subreddit_sort = s;
                out.save_settings = true;
            }
            RedditMessage::SetDefaultCommentSort(s) => {
                self.settings.default_comment_sort = s;
                out.save_settings = true;
            }
            RedditMessage::StepMaxCommentIndentDepth(delta) => {
                let next = (i32::from(self.settings.max_comment_indent_depth) + delta).clamp(1, 16);
                self.settings.max_comment_indent_depth = next as u16;
                out.save_settings = true;
            }
            RedditMessage::SetMaxCommentIndentDepth(v) => {
                self.settings.max_comment_indent_depth = v.clamp(1, 16);
                out.save_settings = true;
            }
            RedditMessage::StepAutoRefreshStaleMins(delta) => {
                let next =
                    (self.settings.auto_refresh_stale_pages_mins as i32 + delta).clamp(0, 1440);
                self.settings.auto_refresh_stale_pages_mins = next as u32;
                out.save_settings = true;
            }
            RedditMessage::SetAutoRefreshStaleMins(v) => {
                self.settings.auto_refresh_stale_pages_mins = v.min(1440);
                out.save_settings = true;
            }
            RedditMessage::ToggleBlurNsfw(v) => {
                self.settings.blur_nsfw_media = v;
                out.save_settings = true;
            }
            RedditMessage::ToggleBlurSpoiler(v) => {
                self.settings.blur_spoiler_media = v;
                out.save_settings = true;
            }
            RedditMessage::SetCardWidthMode(m) => {
                self.settings.card_width_mode = m;
                out.save_settings = true;
            }
            RedditMessage::SetMaxCardWidthInput(raw) => {
                self.max_card_width_draft = raw;
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>()
                    && (parsed == 0 || parsed >= 240)
                {
                    self.settings.max_card_width_px = parsed;
                    out.save_settings = true;
                }
            }
            RedditMessage::CommitMaxCardWidthInput => {
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>() {
                    let next = if parsed == 0 { 0 } else { parsed.max(240) };
                    self.settings.max_card_width_px = next;
                    self.max_card_width_draft = next.to_string();
                    out.save_settings = true;
                } else {
                    self.max_card_width_draft = self.settings.max_card_width_px.to_string();
                }
            }
            RedditMessage::StepMaxCardWidthPx(delta) => {
                let cur = self.settings.max_card_width_px as i32;
                let next = if cur == 0 && delta > 0 {
                    240
                } else {
                    let sum = cur + delta;
                    if sum < 240 { 0 } else { sum as u32 }
                };
                self.settings.max_card_width_px = next;
                self.max_card_width_draft = next.to_string();
                out.save_settings = true;
            }
            RedditMessage::SetMaxCardWidthPx(v) => {
                let next = if v == 0 { 0 } else { v.max(240) };
                self.settings.max_card_width_px = next;
                self.max_card_width_draft = next.to_string();
                out.save_settings = true;
            }
            RedditMessage::ToggleInheritGlobalArchive(inherit) => {
                if !inherit && self.settings.archive_override.inherit_global {
                    self.settings.archive_override.settings = self.global_archive;
                }
                self.settings.archive_override.inherit_global = inherit;
                self.sync_archive_drafts();
                out.save_settings = true;
            }
            RedditMessage::SetRetentionPolicy(pol) => {
                self.settings.archive_override.inherit_global = false;
                self.settings.archive_override.settings.retention_policy = pol;
                out.save_settings = true;
            }
            RedditMessage::ToggleArchiveDownloadMedia(v) => {
                self.settings.archive_override.inherit_global = false;
                self.settings
                    .archive_override
                    .settings
                    .archive_full_media_by_default = v;
                out.save_settings = true;
            }
            RedditMessage::SetRollingMaxAgeDaysInput(raw) => {
                if let Some(clamped) = self.archive_drafts.update_age_draft(&raw) {
                    self.settings.archive_override.inherit_global = false;
                    self.settings.archive_override.settings.rolling_max_age_days = clamped;
                    out.save_settings = true;
                }
            }
            RedditMessage::CommitRollingMaxAgeDaysInput => {
                self.sync_archive_drafts();
            }
            RedditMessage::StepRollingMaxAgeDays(delta) => {
                let next = step_rolling_age_days(
                    self.settings.archive_override.settings.rolling_max_age_days,
                    delta,
                );
                self.settings.archive_override.inherit_global = false;
                self.settings.archive_override.settings.rolling_max_age_days = next;
                self.sync_archive_drafts();
                out.save_settings = true;
            }
            RedditMessage::SetRollingMaxAgeDays(v) => {
                let next = clamp_rolling_age_days(v);
                self.settings.archive_override.inherit_global = false;
                self.settings.archive_override.settings.rolling_max_age_days = next;
                self.sync_archive_drafts();
                out.save_settings = true;
            }
            RedditMessage::SetRollingMaxSizeMibInput(raw) => {
                if let Some(clamped) = self.archive_drafts.update_size_draft(&raw) {
                    self.settings.archive_override.inherit_global = false;
                    self.settings.archive_override.settings.rolling_max_size_mib = clamped;
                    out.save_settings = true;
                }
            }
            RedditMessage::CommitRollingMaxSizeMibInput => {
                self.sync_archive_drafts();
            }
            RedditMessage::StepRollingMaxSizeMib(delta) => {
                let next = step_rolling_size_mib(
                    self.settings.archive_override.settings.rolling_max_size_mib,
                    delta,
                );
                self.settings.archive_override.inherit_global = false;
                self.settings.archive_override.settings.rolling_max_size_mib = next;
                self.sync_archive_drafts();
                out.save_settings = true;
            }
            RedditMessage::SetRollingMaxSizeMib(v) => {
                let next = clamp_rolling_size_mib(v);
                self.settings.archive_override.inherit_global = false;
                self.settings.archive_override.settings.rolling_max_size_mib = next;
                self.sync_archive_drafts();
                out.save_settings = true;
            }
            RedditMessage::PruneRollingCache => {
                let effective = self.effective_archive();
                let now = chrono::Utc::now().timestamp();
                out.tasks = self.spawn_prune_rolling_cache(effective, now);
            }
            RedditMessage::StoreStatsLoaded(stats) => {
                self.cached_store_stats = stats;
            }
            RedditMessage::SetCustomDataDirText(raw) => {
                let trimmed = raw.trim();
                self.settings.custom_data_dir = if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                };
                self.refresh_store_path();
                out.tasks = self.spawn_refresh_store_stats();
                out.save_settings = true;
            }
            RedditMessage::ResetCustomDataDir => {
                self.settings.custom_data_dir = None;
                self.refresh_store_path();
                out.tasks = self.spawn_refresh_store_stats();
                out.save_settings = true;
            }
            RedditMessage::SetUserAgent(ua) => {
                self.settings.user_agent = ua;
                out.save_settings = true;
            }
            RedditMessage::StepRequestIntervalMs(delta) => {
                let next = (self.settings.request_interval_ms as i64 + delta).clamp(200, 10_000);
                self.settings.request_interval_ms = next as u64;
                self.client.set_rate_limit_config(
                    self.settings.request_interval_ms,
                    self.settings.enforce_rate_limits,
                );
                out.save_settings = true;
            }
            RedditMessage::SetRequestIntervalMs(v) => {
                self.settings.request_interval_ms = v.clamp(200, 10_000);
                self.client.set_rate_limit_config(
                    self.settings.request_interval_ms,
                    self.settings.enforce_rate_limits,
                );
                out.save_settings = true;
            }
            RedditMessage::ToggleEnforceRateLimits(v) => {
                self.settings.enforce_rate_limits = v;
                self.client.set_rate_limit_config(
                    self.settings.request_interval_ms,
                    self.settings.enforce_rate_limits,
                );
                out.save_settings = true;
            }
            RedditMessage::SetFilterRulesText(raw) => {
                self.settings.filter_rules = parse_reddit_filter_rules_text(&raw);
                out.save_settings = true;
            }
        }
        out
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut out = PluginOutcome::none();
        match event {
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => {
                let already_loaded = state.tab(tab_id).is_some_and(|s| {
                    s.route == route && (s.listing.is_some() || s.thread.is_some() || s.loading)
                });
                if !already_loaded
                    && let Some(task) =
                        self.load_route_for_tab(tab_id, &route, &mut state, is_private, false)
                {
                    out.tasks = task;
                }
            }
            PluginEvent::AllPrivateClosed => {
                self.cookies.clear_private_overlay();
            }
            PluginEvent::ProfilePathsChanged(ctx) => {
                self.default_data_dir = ctx.plugin_data_dir.clone();
                self.rolling_cache_dir = ctx.rolling_cache_dir.clone();
                self.saved_media_dir = ctx.saved_media_dir.clone();
                self.default_saved_media_dir = ctx.saved_media_dir.clone();
                self.is_sandboxed = ctx.is_sandboxed;
                self.shell_user_agent = Some(ctx.default_user_agent.clone());
                self.allow_account_cookies_in_private = ctx.use_account_cookies_in_private_tabs;
                self.cookies = SharedCookieStore::load_from_path(
                    ctx.plugin_data_dir.join("cookies.json"),
                    "reddit.com",
                    &reddit_cookie_domain_specs(),
                );
                self.refresh_store_path();
                self.client = RedditClient::new(
                    self.cookies.clone(),
                    self.settings.request_interval_ms,
                    self.settings.enforce_rate_limits,
                );
                out.tasks = self.spawn_refresh_store_stats();
            }
            PluginEvent::AuthRecoveryResolved(res) => {
                if let Some(tab_id) = res.tab_id {
                    if let Some(sess) = state.tab_mut(tab_id)
                        && let Some(rec) = sess.auth_recovery.as_mut()
                    {
                        rec.status_feedback = res.status_feedback.clone();
                    }
                    if (res.imported_count > 0 || res.is_manual_retry)
                        && let Some(route) = state.route(tab_id).cloned()
                        && let Some(task) = self.load_route_for_tab(
                            tab_id,
                            &route,
                            &mut state,
                            res.is_private,
                            true,
                        )
                    {
                        out.tasks = task;
                    }
                }
            }
            PluginEvent::HeaderAction(action_id) => {
                if action_id == "open_popular" {
                    let route = RedditRoute::Subreddit {
                        subreddit: "popular".to_string(),
                        sort: self.settings.default_subreddit_sort,
                        time: None,
                    };
                    out.nav_actions.push((
                        ctx.active_tab,
                        NavAction::FocusOrOpen {
                            title: route.default_title(),
                            route,
                            focus: true,
                        },
                    ));
                }
            }
            PluginEvent::KeybindAction(action_id) => {
                let Some(tab_id) = ctx.active_tab else {
                    return out;
                };
                if action_id == STREAM_ACTION_TOGGLE_ARCHIVE_THREAD {
                    return self.update(ctx, state, RedditMessage::ToggleArchiveThread(tab_id));
                } else if action_id == STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA {
                    return self.update(ctx, state, RedditMessage::ArchiveThreadFullMedia(tab_id));
                } else if action_id == STREAM_ACTION_OPEN_FILE_EXPLORER {
                    let is_priv = state.is_tab_private(tab_id);
                    if let Some(target) =
                        self.resolve_file_explorer_target(state.tab(tab_id), is_priv)
                        && !self.is_sandboxed
                    {
                        let _ = open_local_folder(&target);
                    }
                } else if action_id == STREAM_ACTION_SAVE_FOCUSED_MEDIA
                    || action_id == STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS
                {
                    let save_as = action_id == STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS;
                    let target = state.tab(tab_id).and_then(|sess| {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let focused_idx = sess.stream.focused_idx;
                        let (_, spec) = cards.get(focused_idx)?;
                        let grid = spec.media_grid.as_ref()?;
                        if grid.tiles.is_empty() {
                            return None;
                        }
                        let active_idx = sess
                            .stream
                            .active_root_attachment(focused_idx as u64, grid.tiles.len());
                        let tile = grid.tiles.get(active_idx).or_else(|| grid.tiles.first())?;
                        let url = tile
                            .full_key
                            .clone()
                            .unwrap_or_else(|| tile.thumb_key.clone());
                        let suggested_name = suggested_media_filename(
                            &grid.subreddit,
                            &grid.submission_id,
                            active_idx,
                            &url,
                        );
                        Some((url, suggested_name))
                    });
                    if let Some((url, suggested_name)) = target {
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::SaveMedia {
                                tab_id,
                                url,
                                suggested_name,
                                save_as,
                            },
                        );
                    }
                } else if action_id == STREAM_ACTION_NEXT_ATTACHMENT
                    || action_id == STREAM_ACTION_PREV_ATTACHMENT
                {
                    let forward = action_id == STREAM_ACTION_NEXT_ATTACHMENT;
                    if let Some(sess) = state.tab_mut(tab_id) {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let focused_idx = sess.stream.focused_idx;
                        if let Some(count) = cards
                            .get(focused_idx)
                            .and_then(|(_, spec)| spec.media_grid.as_ref().map(|g| g.tiles.len()))
                            && count > 1
                        {
                            let _ = sess.stream.cycle_attachment_at_path(
                                vec![focused_idx as u64],
                                count,
                                forward,
                            );
                        }
                    }
                } else if let Some(nested_cmd) = NestedStreamCommand::from_action_name(&action_id)
                    && nested_cmd != NestedStreamCommand::JumpToNestedPost
                {
                    struct RedditFlatTreeSnapshot {
                        focused_idx: usize,
                        neighbors: Option<FlatTreeNeighbors>,
                        last_top_level: Option<usize>,
                    }

                    impl FlatNestedTree for RedditFlatTreeSnapshot {
                        fn neighbors(&self, idx: usize) -> Option<FlatTreeNeighbors> {
                            (idx == self.focused_idx).then_some(self.neighbors).flatten()
                        }

                        fn last_top_level_idx(&self) -> Option<usize> {
                            self.last_top_level
                        }
                    }

                    let mut load_more_target: Option<RedditLinkTarget> = None;
                    if let Some(sess) = state.tab_mut(tab_id) {
                        let is_threaded = sess.thread.is_some()
                            && sess.effective_thread_view_mode(&self.settings)
                                == RedditThreadViewMode::Threaded;
                        let use_flat_tree = is_threaded
                            || (sess.thread.is_some()
                                && !matches!(nested_cmd, NestedStreamCommand::Stream(_)));
                        let cards = sess
                            .project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let keys: Vec<u64> = (0..cards.len() as u64).collect();
                        let cur_idx = if keys.is_empty() {
                            0
                        } else {
                            sess.stream.focused_idx.min(keys.len() - 1)
                        };

                        let mut nav_comment_id: Option<String> = None;
                        let mut res: NestedStreamOutcome<String> = if use_flat_tree {
                            let nav_opt = matches!(
                                nested_cmd,
                                NestedStreamCommand::Stream(
                                    StreamCommand::Next | StreamCommand::Prev
                                ) | NestedStreamCommand::NestParent
                                    | NestedStreamCommand::NestChild
                            )
                            .then(|| {
                                sess.find_comment_nav_neighbors(&self.settings, cur_idx as u64)
                            })
                            .flatten();
                            nav_comment_id = nav_opt.as_ref().and_then(|n| n.comment_id.clone());
                            let last_top_level =
                                (nested_cmd == NestedStreamCommand::Stream(StreamCommand::Bottom))
                                    .then(|| {
                                        sess.project_thread_tree(
                                            &self.settings,
                                            TimestampDisplayMode::SystemTime,
                                        )
                                        .and_then(|(_, roots)| {
                                            roots.last().map(|n| n.item_key as usize)
                                        })
                                    })
                                    .flatten();
                            let snap = RedditFlatTreeSnapshot {
                                focused_idx: cur_idx,
                                neighbors: nav_opt.map(|n| FlatTreeNeighbors {
                                    parent_idx: n.parent_key.map(|k| k as usize),
                                    first_child_idx: n.first_child_key.map(|k| k as usize),
                                    prev_sibling_idx: n.prev_sibling_key.map(|k| k as usize),
                                    next_sibling_idx: n.next_sibling_key.map(|k| k as usize),
                                }),
                                last_top_level,
                            };
                            sess.stream
                                .execute_flat_nested_command(nested_cmd, &keys, &snap, 80.0)
                        } else if let NestedStreamCommand::Stream(cmd) = nested_cmd {
                            sess.stream.execute_command(cmd, &keys, 80.0).into()
                        } else {
                            NestedStreamOutcome::default()
                        };

                        // Reddit-specific `l` fallback: uncollapse a collapsed comment and enter
                        // its first child, or expand a focused `more` stub.
                        if nested_cmd == NestedStreamCommand::NestChild && !res.handled {
                            if let Some(cid) = nav_comment_id
                                && sess.collapsed_comments.remove(&cid)
                            {
                                let next_cards = sess.project_cards(
                                    &self.settings,
                                    TimestampDisplayMode::SystemTime,
                                );
                                let next_keys: Vec<u64> = (0..next_cards.len() as u64).collect();
                                let next_nav = sess
                                    .find_comment_nav_neighbors(&self.settings, cur_idx as u64)
                                    .map(|n| FlatTreeNeighbors {
                                        parent_idx: n.parent_key.map(|k| k as usize),
                                        first_child_idx: n.first_child_key.map(|k| k as usize),
                                        prev_sibling_idx: n.prev_sibling_key.map(|k| k as usize),
                                        next_sibling_idx: n.next_sibling_key.map(|k| k as usize),
                                    });
                                let snap = RedditFlatTreeSnapshot {
                                    focused_idx: cur_idx,
                                    neighbors: next_nav,
                                    last_top_level: None,
                                };
                                res = sess.stream.execute_flat_nested_command(
                                    NestedStreamCommand::NestChild,
                                    &next_keys,
                                    &snap,
                                    80.0,
                                );
                            } else {
                                load_more_target = cards.get(cur_idx).and_then(|(_, spec)| {
                                    spec.footer_pills.iter().find_map(|p| {
                                        matches!(p.action, Some(RedditLinkTarget::LoadMore { .. }))
                                            .then(|| p.action.clone())
                                            .flatten()
                                    })
                                });
                            }
                        }

                        if let Some(y) = res.scroll_to_y {
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::ScrollToY(y),
                            });
                        } else if let Some(delta) = res.scroll_delta {
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::ScrollBy(delta),
                            });
                        } else if let Some(target) = res.scroll_target {
                            out.scroll_intents
                                .push(scroll_intent_from_target(tab_id, target));
                        }
                    }
                    if let Some(target) = load_more_target {
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::OpenLink { tab_id, target },
                        );
                    }
                } else if action_id == scry_core::STREAM_ACTION_TOGGLE_INLINE_EXPAND
                    || action_id == scry_core::STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND
                {
                    let media_target = state.tab(tab_id).and_then(|sess| {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let focused_idx = sess.stream.focused_idx;
                        let (_, spec) = cards.get(focused_idx)?;
                        let grid = spec.media_grid.as_ref()?;
                        let tile = grid.tiles.first()?;
                        let full_url = tile
                            .full_key
                            .clone()
                            .unwrap_or_else(|| tile.thumb_key.clone());
                        Some((focused_idx as u64, full_url, tile.is_video))
                    });
                    if let Some((item_key, full_url, is_video)) = media_target {
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::ActivateMediaTile {
                                tab_id,
                                item_key,
                                full_url,
                                is_video,
                            },
                        );
                    }
                } else if action_id == scry_core::STREAM_ACTION_ZOOM_MEDIA {
                    let zoom_target = state.tab(tab_id).and_then(|sess| {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let focused_idx = sess.stream.focused_idx;
                        let (_, spec) = cards.get(focused_idx)?;
                        let grid = spec.media_grid.as_ref()?;
                        let tile = grid.tiles.first()?;
                        if tile.is_video {
                            return None;
                        }
                        let full_url = tile
                            .full_key
                            .clone()
                            .unwrap_or_else(|| tile.thumb_key.clone());
                        Some((focused_idx as u64, full_url))
                    });
                    if let Some((item_key, full_url)) = zoom_target {
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::ToggleMediaZoom {
                                tab_id,
                                item_key,
                                full_url,
                            },
                        );
                    }
                } else if action_id == STREAM_ACTION_OPEN_LIGHTBOX {
                    let is_private = state.is_tab_private(tab_id);
                    let ua = self.effective_user_agent();
                    let req_opt = state.tab(tab_id).and_then(|sess| {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let focused_idx = sess.stream.focused_idx;
                        let mut lb_items: Vec<MediaLightboxItem> = Vec::new();
                        let mut initial_index = 0usize;
                        for (card_i, (_, spec)) in cards.iter().enumerate() {
                            let Some(grid) = spec.media_grid.as_ref() else {
                                continue;
                            };
                            let active_tile = if card_i == focused_idx {
                                sess.stream
                                    .active_root_attachment(card_i as u64, grid.tiles.len())
                            } else {
                                0
                            };
                            let clamped_tile = active_tile.min(grid.tiles.len().saturating_sub(1));
                            for (tile_i, tile) in grid.tiles.iter().enumerate() {
                                let tk = sess.media_key_for_url(&tile.thumb_key);
                                let fk = tile
                                    .full_key
                                    .as_deref()
                                    .and_then(|u| sess.media_key_for_url(u));
                                let kind = if tile.is_video {
                                    CardMediaTileKind::Video
                                } else if tile.is_gif {
                                    CardMediaTileKind::Gif
                                } else {
                                    CardMediaTileKind::Image
                                };
                                let orig_url_opt = tile
                                    .full_key
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|u| {
                                        u.starts_with("http://") || u.starts_with("https://")
                                    })
                                    .map(str::to_string);
                                let (media_key, original_fetcher) = if let Some(full_key) = fk {
                                    (full_key, None)
                                } else if kind != CardMediaTileKind::Video
                                    && let Some(ref orig_url) = orig_url_opt
                                {
                                    let client = self.client.clone();
                                    let url_for_task = orig_url.clone();
                                    let ua_for_task = ua.clone();
                                    let fetcher = LightboxOriginalFetcher::new(move || {
                                        let client = client.clone();
                                        let url = url_for_task.clone();
                                        let ua = ua_for_task.clone();
                                        async move { client.fetch_media_bytes(&url, &ua).await }
                                    });
                                    (
                                        MediaKey::Ephemeral(format!("lightbox:reddit:{orig_url}")),
                                        Some(fetcher),
                                    )
                                } else if let Some(thumb_key) = tk.clone() {
                                    (thumb_key, None)
                                } else {
                                    continue;
                                };
                                if card_i == focused_idx && tile_i == clamped_tile {
                                    initial_index = lb_items.len();
                                }
                                let url = tile
                                    .full_key
                                    .clone()
                                    .unwrap_or_else(|| tile.thumb_key.clone());
                                let suggested_filename = suggested_media_filename(
                                    &grid.subreddit,
                                    &grid.submission_id,
                                    tile_i,
                                    &url,
                                );
                                let dims = tile
                                    .width
                                    .zip(tile.height)
                                    .filter(|&(w, h)| w > 0 && h > 0);
                                let title = format!("r/{}", grid.subreddit);
                                let subtitle = match dims {
                                    Some((w, h)) => {
                                        format!("r/{} · {} · {w}×{h}", grid.subreddit, grid.submission_id)
                                    }
                                    None => format!("r/{} · {}", grid.subreddit, grid.submission_id),
                                };
                                lb_items.push(MediaLightboxItem {
                                    media_key,
                                    fallback_thumbnail: tk,
                                    kind,
                                    title,
                                    subtitle,
                                    suggested_filename,
                                    external_url: (!url.trim().is_empty()).then_some(url),
                                    natural_dims: dims,
                                    original_fetcher,
                                });
                            }
                        }
                        if lb_items.is_empty() {
                            None
                        } else {
                            Some(MediaLightboxRequest {
                                items: lb_items,
                                initial_index,
                                is_private,
                            })
                        }
                    });
                    if let Some(req) = req_opt {
                        return PluginOutcome::none().with_open_lightbox(req);
                    }
                } else if action_id == scry_core::STREAM_ACTION_ACTIVATE {
                    let target_opt = state.tab(tab_id).and_then(|sess| {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let (_, spec) = cards.get(sess.stream.focused_idx)?;
                        spec.footer_pills.iter().find_map(|p| p.action.clone())
                    });
                    if let Some(target) = target_opt {
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::OpenLink { tab_id, target },
                        );
                    }
                } else if action_id == "toggle_thread_mode" {
                    return self.update(ctx, state, RedditMessage::ToggleThreadViewMode(tab_id));
                } else if action_id == scry_core::STREAM_ACTION_REFRESH {
                    return self.update(ctx, state, RedditMessage::RefreshTab(tab_id));
                } else if action_id == scry_core::STREAM_ACTION_TOGGLE_POST_NESTING {
                    // `c`: on OP (0) toggle collapse of all top-level comments;
                    // on any comment (top-level or nested) toggle its top-level (`depth == 0`) ancestor.
                    let action_target = state.tab(tab_id).and_then(|sess| {
                        sess.thread.as_ref()?;
                        let idx = sess.stream.focused_idx;
                        if idx == 0 {
                            Some(None)
                        } else {
                            sess.find_top_level_ancestor_comment_id(&self.settings, idx as u64)
                                .map(Some)
                        }
                    });
                    match action_target {
                        Some(None) => {
                            if let Some(sess) = state.tab_mut(tab_id)
                                && let Some(collapsed_all) = sess.toggle_all_top_level_comments()
                            {
                                sess.stream.focused_idx = 0;
                                out.scroll_intents.push(ScrollIntent {
                                    tab_id,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: 0,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: if collapsed_all {
                                            ScrollAlignMode::CollapsedCard
                                        } else {
                                            ScrollAlignMode::ExpandedCard
                                        },
                                    },
                                });
                            }
                        }
                        Some(Some(top_cid)) => {
                            return self.update(
                                ctx,
                                state,
                                RedditMessage::ToggleCollapseComment {
                                    tab_id,
                                    comment_id: top_cid,
                                },
                            );
                        }
                        None => {}
                    }
                } else if action_id == scry_core::STREAM_ACTION_TOGGLE_SUB_NESTING {
                    // `C`: on OP (0) toggle all top-level comments; on a comment toggle that comment.
                    let action_target = state.tab(tab_id).and_then(|sess| {
                        sess.thread.as_ref()?;
                        let idx = sess.stream.focused_idx;
                        if idx == 0 {
                            Some(None)
                        } else {
                            let cards = sess
                                .project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                            let key = &cards.get(idx)?.0;
                            key.strip_prefix("c:").map(|s| Some(s.to_string()))
                        }
                    });
                    match action_target {
                        Some(None) => {
                            if let Some(sess) = state.tab_mut(tab_id)
                                && let Some(collapsed_all) = sess.toggle_all_top_level_comments()
                            {
                                sess.stream.focused_idx = 0;
                                out.scroll_intents.push(ScrollIntent {
                                    tab_id,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: 0,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: if collapsed_all {
                                            ScrollAlignMode::CollapsedCard
                                        } else {
                                            ScrollAlignMode::ExpandedCard
                                        },
                                    },
                                });
                            }
                        }
                        Some(Some(cid)) => {
                            return self.update(
                                ctx,
                                state,
                                RedditMessage::ToggleCollapseComment {
                                    tab_id,
                                    comment_id: cid,
                                },
                            );
                        }
                        None => {}
                    }
                } else if action_id == scry_core::STREAM_ACTION_CLOSE_NESTED {
                    // `d`: collapse focused comment and advance focus:
                    // next sibling -> prev sibling -> parent comment -> OP (0).
                    if let Some(sess) = state.tab_mut(tab_id)
                        && sess.thread.is_some()
                    {
                        let cur_idx = sess.stream.focused_idx as u64;
                        if let Some((cid, target_opt)) =
                            sess.find_close_nested_target(&self.settings, cur_idx)
                        {
                            sess.collapsed_comments.insert(cid);
                            let (next_idx, is_down) = match target_opt {
                                Some((target_card_key, is_down)) => {
                                    let cards = sess.project_cards(
                                        &self.settings,
                                        TimestampDisplayMode::SystemTime,
                                    );
                                    let idx = cards
                                        .iter()
                                        .position(|(k, _)| k == &target_card_key)
                                        .unwrap_or(0);
                                    (idx, is_down)
                                }
                                None => (0, false),
                            };
                            sess.stream.focused_idx = next_idx;
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: next_idx as u64,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::FocusStep { is_down },
                                },
                            });
                        }
                    }
                } else if action_id == scry_core::STREAM_ACTION_JUMP_TO_NESTED_POST {
                    // `T`: open focused comment's canonical permalink in a child tab.
                    let nav_route = state.tab(tab_id).and_then(|sess| {
                        let tree = sess.thread.as_ref()?;
                        let idx = sess.stream.focused_idx;
                        if idx == 0 {
                            return None;
                        }
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let cid = cards.get(idx)?.0.strip_prefix("c:")?;
                        let comment = find_comment_in_nodes(&tree.roots, cid)?;
                        let permalink = comment.permalink.trim();
                        let url = if permalink.starts_with("http://")
                            || permalink.starts_with("https://")
                        {
                            permalink.to_string()
                        } else if !permalink.is_empty() {
                            if permalink.starts_with('/') {
                                format!("https://www.reddit.com{permalink}")
                            } else {
                                format!("https://www.reddit.com/{permalink}")
                            }
                        } else {
                            format!(
                                "https://www.reddit.com/r/{}/comments/{}/_/{}/",
                                tree.submission.subreddit, tree.submission.id, comment.id
                            )
                        };
                        Some(RedditRoute::parse(&url).unwrap_or_else(|| RedditRoute::Thread {
                            subreddit: tree.submission.subreddit.clone(),
                            submission_id: tree.submission.id.clone(),
                            slug: None,
                            comment_id: Some(comment.id.clone()),
                            sort: None,
                        }))
                    });
                    if let Some(route) = nav_route {
                        let title = route.default_title();
                        out.nav_actions
                            .push((Some(tab_id), NavAction::OpenNew { title, route }));
                    }
                }
            }
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.search_query = query.clone();
                    sess.search_matches = compute_search_matches(sess, &self.settings, &query);
                    if let Some(&first_idx) = sess.search_matches.first() {
                        sess.search_cursor = Some(0);
                        sess.stream.focused_idx = first_idx;
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: first_idx as u64,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    } else {
                        sess.search_cursor = None;
                    }
                }
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    if sess.search_query != query {
                        sess.search_query = query.clone();
                        sess.search_matches =
                            compute_search_matches(sess, &self.settings, &query);
                    }
                    let match_count = sess.search_matches.len();
                    if match_count > 0 {
                        let next_cursor = match sess.search_cursor {
                            Some(cur) if forward => (cur + 1) % match_count,
                            Some(cur) => (cur + match_count - 1) % match_count,
                            None => 0,
                        };
                        sess.search_cursor = Some(next_cursor);
                        if let Some(&card_idx) = sess.search_matches.get(next_cursor) {
                            sess.stream.focused_idx = card_idx;
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: card_idx as u64,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                                },
                            });
                        }
                    }
                }
            }
            PluginEvent::SearchClosed { tab_id } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.search_query.clear();
                    sess.search_matches.clear();
                    sess.search_cursor = None;
                }
            }
            _ => {}
        }
        out
    }

    fn search_status(
        &self,
        tab_id: TabId,
        _query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        snap.tab(tab_id)
            .map(|sess| SearchStatus {
                match_count: sess.search_matches.len(),
                current_match_idx: sess.search_cursor,
            })
            .unwrap_or_default()
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let mut subs: Vec<&RedditSubmission> = Vec::new();
        if let Some(tree) = &sess.thread {
            subs.push(&tree.submission);
        } else if let Some(page) = &sess.listing {
            for idx in sess.visible_submission_indices(&self.settings) {
                if let Some(sub) = page.submissions.get(idx) {
                    subs.push(sub);
                }
            }
        }
        subs.into_iter()
            .map(|sub| FeedItem {
                id: format!("reddit:{}", sub.id),
                plugin_id: REDDIT_PLUGIN_ID.to_string(),
                plugin_badge: "Reddit".to_string(),
                source_tab_id: tab_id,
                source_label: format!("r/{}", sub.subreddit),
                author: Some(format!("u/{}", sub.author)),
                title: Some(sub.title.clone()),
                body_summary: sub.selftext.clone(),
                timestamp_unix: sub.created_utc,
                timestamp_display: String::new(),
                footer_badges: vec![
                    format!("▲ {}", sub.score),
                    format!("💬 {}", sub.num_comments),
                ],
                target_url: sub.full_permalink_url(),
                ..Default::default()
            })
            .collect()
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        reddit_settings_sections()
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        self.build_settings_section_spec(section_id)
    }

    fn claims_cli_url(&self, _ctx: &PluginContext, url: &str) -> bool {
        RedditRoute::parse(url).is_some()
    }

    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &AgentArchiveListOptions,
    ) -> Result<Vec<AgentArchiveEntry>, String> {
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        Ok(store.list_archived_threads(
            opts.query.as_deref(),
            opts.full_media_only,
            opts.limit,
            opts.offset,
        ))
    }

    fn agent_search(
        &self,
        ctx: &PluginContext,
        opts: &AgentSearchOptions,
    ) -> Result<Vec<AgentSearchHit>, String> {
        let query = opts.query.trim();
        if query.is_empty() || opts.limit == 0 {
            return Ok(Vec::new());
        }
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let target_sub = opts
            .target
            .as_deref()
            .map(|t| t.trim().trim_start_matches("r/").trim_matches('/'))
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut hits: Vec<AgentSearchHit> = Vec::new();
        if opts.scope.includes_archive() {
            let mut archive_hits = store.search_archived_threads(query, opts.limit);
            if let Some(ref sub) = target_sub {
                let needle = format!("/r/{}/", sub.to_ascii_lowercase());
                archive_hits.retain(|h| h.url.to_ascii_lowercase().contains(&needle));
            }
            hits.extend(archive_hits);
        }

        let allow_network = !ctx.is_sandboxed || self.client.base_url() != DEFAULT_REDDIT_BASE_URL;
        if opts.scope.includes_live() && allow_network {
            let route = RedditRoute::Search {
                query: query.to_string(),
                subreddit: target_sub,
                sort: RedditSearchSort::Relevance,
                time: None,
            };
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            match run_blocking_async(client.fetch_listing(&route, None, &ua, false, false)) {
                Ok(Ok(page)) => {
                    for sub in page.submissions.into_iter().take(opts.limit) {
                        let snippet = if !sub.selftext.trim().is_empty() {
                            make_snippet(&sub.selftext, 240)
                        } else {
                            format!("r/{} · {}", sub.subreddit, sub.domain)
                        };
                        hits.push(AgentSearchHit {
                            plugin_id: REDDIT_PLUGIN_ID.to_string(),
                            source: "live".to_string(),
                            url: sub.full_permalink_url(),
                            title: sub.title.clone(),
                            snippet,
                            author: Some(sub.author.clone()),
                            timestamp_unix: sub.created_utc,
                            replies_count: Some(sub.num_comments),
                            is_archived: false,
                            is_full_media_archived: false,
                        });
                    }
                }
                Ok(Err(e)) => {
                    if opts.scope == AgentSearchScope::Live || hits.is_empty() {
                        return Err(e.to_string());
                    }
                }
                Err(e) => {
                    if opts.scope == AgentSearchScope::Live || hits.is_empty() {
                        return Err(e);
                    }
                }
            }
        }

        if hits.len() > opts.limit {
            hits.truncate(opts.limit);
        }
        Ok(hits)
    }

    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &AgentFetchOptions,
    ) -> Result<AgentDocument, String> {
        let route =
            RedditRoute::parse(url).ok_or_else(|| format!("Unrecognized Reddit URL: {url}"))?;
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let allow_network = !ctx.is_sandboxed || self.client.base_url() != DEFAULT_REDDIT_BASE_URL;

        match route {
            RedditRoute::Thread {
                ref submission_id, ..
            } => {
                let (tree, is_archived, is_full_media_archived) =
                    if let Some(rec) = store.load_thread(submission_id)? {
                        (rec.tree, rec.archived, rec.full_media_archived)
                    } else if !allow_network {
                        return Err(format!(
                            "Reddit thread '{submission_id}' is not cached locally (sandboxed mode)"
                        ));
                    } else {
                        let client = self.build_agent_client(ctx, &settings);
                        let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                        let fetched =
                            run_blocking_async(client.fetch_thread(&route, &ua, false, false))?
                                .map_err(|e| e.to_string())?;
                        (fetched, false, false)
                    };

                let mut posts = Vec::new();
                posts.push(submission_to_agent_post(&tree.submission, &store, true));
                flatten_comments_for_agent(
                    &tree.roots,
                    &tree.submission.subreddit,
                    &tree.submission.id,
                    &store,
                    &mut posts,
                );
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: REDDIT_PLUGIN_ID.to_string(),
                    route_kind: "thread".to_string(),
                    url: tree.submission.full_permalink_url(),
                    title: tree.submission.title.clone(),
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived,
                    is_full_media_archived,
                })
            }
            RedditRoute::Subreddit { .. }
            | RedditRoute::User { .. }
            | RedditRoute::Search { .. } => {
                let cache_key = route.cache_key();
                let page = if let Some(rec) = store.load_listing(&cache_key)? {
                    rec.page
                } else if !allow_network {
                    return Err(format!(
                        "Reddit listing '{}' is not cached locally (sandboxed mode)",
                        route.canonical_url()
                    ));
                } else {
                    let client = self.build_agent_client(ctx, &settings);
                    let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                    run_blocking_async(client.fetch_listing(&route, None, &ua, false, false))?
                        .map_err(|e| e.to_string())?
                };
                let posts: Vec<AgentPost> = page
                    .submissions
                    .iter()
                    .map(|sub| submission_to_agent_post(sub, &store, true))
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                let route_kind = match route {
                    RedditRoute::Subreddit { .. } => "subreddit",
                    RedditRoute::User { .. } => "user",
                    RedditRoute::Search { .. } => "search",
                    RedditRoute::Thread { .. } => "thread",
                };
                Ok(AgentDocument {
                    plugin_id: REDDIT_PLUGIN_ID.to_string(),
                    route_kind: route_kind.to_string(),
                    url: route.canonical_url(),
                    title: route.default_title(),
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived: false,
                    is_full_media_archived: false,
                })
            }
        }
    }

    fn agent_save_media(
        &self,
        ctx: &PluginContext,
        url: &str,
        post_id: Option<&str>,
        attachment_idx: usize,
        output: Option<&Path>,
    ) -> Result<AgentSaveMediaResult, String> {
        let route =
            RedditRoute::parse(url).ok_or_else(|| format!("Unrecognized Reddit URL: {url}"))?;
        let RedditRoute::Thread {
            ref submission_id, ..
        } = route
        else {
            return Err(format!(
                "Reddit media export requires a thread URL (got '{url}')"
            ));
        };

        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let allow_network = !ctx.is_sandboxed || self.client.base_url() != DEFAULT_REDDIT_BASE_URL;

        let tree = if let Some(rec) = store.load_thread(submission_id)? {
            rec.tree
        } else if !allow_network {
            return Err(format!(
                "Reddit thread '{submission_id}' is not cached locally (sandboxed mode)"
            ));
        } else {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            run_blocking_async(client.fetch_thread(&route, &ua, false, false))?
                .map_err(|e| e.to_string())?
        };

        let target_pid = post_id.map(str::trim).filter(|s| !s.is_empty());
        let media_items = match target_pid {
            None => submission_media_items(&tree.submission, &store),
            Some(pid) if pid == tree.submission.id || pid == tree.submission.fullname => {
                submission_media_items(&tree.submission, &store)
            }
            Some(pid) => {
                let cid = pid.strip_prefix("t1_").unwrap_or(pid);
                let comment = find_comment_in_nodes(&tree.roots, cid).ok_or_else(|| {
                    format!("Comment '{cid}' not found in Reddit thread '{submission_id}'")
                })?;
                comment_media_items(&tree.submission.subreddit, comment, &store)
            }
        };

        let media = media_items.get(attachment_idx).ok_or_else(|| {
            format!(
                "Attachment index {attachment_idx} out of range (found {} attachment(s))",
                media_items.len()
            )
        })?;

        let bytes = if let Some(ref local) = media.local_path
            && local.is_file()
        {
            std::fs::read(local)
                .map_err(|e| format!("Failed to read cached Reddit media {}: {e}", local.display()))?
        } else if !allow_network {
            return Err(format!(
                "Reddit media '{}' is not cached locally (sandboxed mode)",
                media.url
            ));
        } else {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            run_blocking_async(client.fetch_media_bytes(&media.url, &ua))??
        };

        let saved_path = if let Some(dest) = output {
            write_saved_media_to_path(dest, &bytes)?
        } else {
            write_saved_media_unique(&ctx.saved_media_dir, &media.filename, &bytes)?
        };
        let sha256 = sha256_hex(&bytes);
        Ok(AgentSaveMediaResult {
            plugin_id: REDDIT_PLUGIN_ID.to_string(),
            source_url: media.url.clone(),
            saved_path,
            bytes: bytes.len(),
            sha256,
        })
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<scry_runtime::AgentArchiveEntry, String> {
        let route = RedditRoute::parse(url)
            .ok_or_else(|| format!("URL '{url}' is not a supported Reddit route"))?;
        let (subreddit, submission_id) = match route {
            RedditRoute::Thread {
                subreddit,
                submission_id,
                ..
            } => (subreddit, submission_id),
            _ => return Err(format!("URL '{url}' is not a Reddit thread URL")),
        };
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let allow_network = !ctx.is_sandboxed || self.client.base_url().contains("127.0.0.1");
        let tree = if let Ok(Some(cached)) = store.load_thread(&submission_id) {
            cached.tree
        } else if !allow_network {
            return Err(format!(
                "Reddit thread '{submission_id}' is not cached locally (sandboxed mode)"
            ));
        } else {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            let fetch_route = RedditRoute::Thread {
                subreddit: subreddit.clone(),
                submission_id: submission_id.clone(),
                slug: None,
                comment_id: None,
                sort: Some(crate::model::RedditCommentSort::Best),
            };
            scry_runtime::run_agent_async_blocking(async move {
                client.fetch_thread(&fetch_route, &ua, false, false).await
            })?
            .map_err(|e| format!("Failed to fetch Reddit thread '{submission_id}': {e:?}"))?
        };
        let now_unix = scry_runtime::current_unix_timestamp() as i64;
        store.save_thread(
            &tree,
            scry_core::ArchiveSettings::default(),
            true,
            false,
            now_unix,
        )?;
        let _ = store.set_thread_archived(&tree.submission.id, true);
        Ok(scry_runtime::AgentArchiveEntry {
            plugin_id: REDDIT_PLUGIN_ID.to_string(),
            site: "reddit".to_string(),
            container: tree.submission.subreddit.clone(),
            thread_id: tree.submission.id.clone(),
            url: format!(
                "https://www.reddit.com/r/{}/comments/{}/",
                tree.submission.subreddit, tree.submission.id
            ),
            title: tree.submission.title.clone(),
            author: Some(tree.submission.author.clone()),
            timestamp_unix: tree.submission.created_utc,
            replies_count: tree.submission.num_comments as u64,
            is_full_media_archived: false,
            folder_path: Some(store.root_dir().to_path_buf()),
        })
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        _site: &str,
        _container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        store.delete_thread(thread_id)
    }

    fn archive_runner(&self) -> Option<std::sync::Arc<dyn scry_runtime::PluginArchiveRunner>> {
        Some(std::sync::Arc::new(RedditArchiveRunner))
    }
}

struct RedditArchiveRunner;

impl scry_runtime::PluginArchiveRunner for RedditArchiveRunner {
    fn list_archives(
        &self,
        ctx: &PluginContext,
        opts: &AgentArchiveListOptions,
    ) -> Result<Vec<AgentArchiveEntry>, String> {
        let core = RedditCore::new();
        core.agent_list_archives(ctx, opts)
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        site: &str,
        container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        let core = RedditCore::new();
        core.delete_archive_entry(ctx, site, container, thread_id)
    }
}

impl RedditCore {
    fn load_agent_settings(&self, ctx: &PluginContext) -> RedditSettings {
        if let Ok(raw) = std::fs::read_to_string(&ctx.config_file)
            && let Ok(parsed) = serde_json::from_str::<RedditSettings>(&raw)
        {
            return parsed;
        }
        self.settings.clone()
    }

    fn open_agent_store(&self, ctx: &PluginContext, settings: &RedditSettings) -> RedditStore {
        let data_dir = settings
            .custom_data_dir
            .clone()
            .unwrap_or_else(|| ctx.plugin_data_dir.clone());
        RedditStore::new_with_rolling_dir(data_dir, ctx.rolling_cache_dir.clone())
    }

    fn build_agent_client(&self, ctx: &PluginContext, settings: &RedditSettings) -> RedditClient {
        let cookies = SharedCookieStore::load_from_path(
            ctx.plugin_data_dir.join("cookies.json"),
            "reddit.com",
            &reddit_cookie_domain_specs(),
        );
        RedditClient::with_base_url(
            self.client.base_url(),
            cookies,
            settings.request_interval_ms,
            settings.enforce_rate_limits,
        )
    }
}

fn run_blocking_async<F, T>(fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::scope(|s| {
            let handle = s.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("Failed to create async runtime: {e}"))?;
                Ok::<T, String>(rt.block_on(fut))
            });
            match handle.join() {
                Ok(res) => res,
                Err(_) => Err("Background async worker thread failed".to_string()),
            }
        })
    } else {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to create async runtime: {e}"))?;
        Ok(rt.block_on(fut))
    }
}

fn local_media_path(store: &RedditStore, url: &str) -> Option<PathBuf> {
    let arch = store.media_path_for_url(url);
    if arch.is_file() {
        return Some(arch);
    }
    let roll = store.rolling_media_path_for_url(url);
    if roll.is_file() {
        return Some(roll);
    }
    None
}

fn submission_media_items(sub: &RedditSubmission, store: &RedditStore) -> Vec<AgentMediaItem> {
    match &sub.media {
        RedditMediaKind::SelfText | RedditMediaKind::ExternalLink { .. } => Vec::new(),
        RedditMediaKind::Image {
            url, width, height, ..
        } => vec![AgentMediaItem {
            url: url.clone(),
            filename: suggested_media_filename(&sub.subreddit, &sub.id, 0, url),
            kind: if is_gif_url(url) {
                "gif".to_string()
            } else {
                "image".to_string()
            },
            width: *width,
            height: *height,
            local_path: local_media_path(store, url),
        }],
        RedditMediaKind::Gallery { items } => items
            .iter()
            .enumerate()
            .map(|(idx, item)| AgentMediaItem {
                url: item.url.clone(),
                filename: suggested_media_filename(&sub.subreddit, &sub.id, idx, &item.url),
                kind: if is_gif_url(&item.url) {
                    "gif".to_string()
                } else {
                    "image".to_string()
                },
                width: item.width,
                height: item.height,
                local_path: local_media_path(store, &item.url),
            })
            .collect(),
        RedditMediaKind::Video {
            fallback_url,
            width,
            height,
            ..
        } => vec![AgentMediaItem {
            url: fallback_url.clone(),
            filename: suggested_media_filename(&sub.subreddit, &sub.id, 0, fallback_url),
            kind: "video".to_string(),
            width: *width,
            height: *height,
            local_path: local_media_path(store, fallback_url),
        }],
    }
}

fn comment_media_items(
    subreddit: &str,
    comment: &RedditComment,
    store: &RedditStore,
) -> Vec<AgentMediaItem> {
    comment
        .inline_media
        .iter()
        .enumerate()
        .map(|(idx, m)| AgentMediaItem {
            url: m.url.clone(),
            filename: suggested_media_filename(subreddit, &comment.id, idx, &m.url),
            kind: if m.is_gif || is_gif_url(&m.url) {
                "gif".to_string()
            } else {
                "image".to_string()
            },
            width: m.width,
            height: m.height,
            local_path: local_media_path(store, &m.url),
        })
        .collect()
}

fn submission_to_agent_post(
    sub: &RedditSubmission,
    store: &RedditStore,
    is_op: bool,
) -> AgentPost {
    let text = if !sub.selftext.is_empty() {
        sub.selftext.clone()
    } else if let RedditMediaKind::ExternalLink { ref url, .. } = sub.media {
        url.clone()
    } else {
        String::new()
    };
    AgentPost {
        id: sub.id.clone(),
        parent_id: None,
        reply_to_ids: Vec::new(),
        author: sub.author.clone(),
        subject: Some(sub.title.clone()),
        text,
        raw_html: None,
        timestamp_unix: sub.created_utc,
        url: Some(sub.full_permalink_url()),
        media: submission_media_items(sub, store),
        is_op,
        score: Some(sub.score),
    }
}

fn flatten_comments_for_agent(
    nodes: &[RedditCommentNode],
    subreddit: &str,
    submission_id: &str,
    store: &RedditStore,
    out: &mut Vec<AgentPost>,
) {
    for node in nodes {
        if let RedditCommentNode::Comment { comment, replies } = node {
            let parent = comment
                .parent_id
                .strip_prefix("t1_")
                .or_else(|| comment.parent_id.strip_prefix("t3_"))
                .unwrap_or(comment.parent_id.as_str())
                .trim();
            let parent_id = if parent.is_empty() {
                Some(submission_id.to_string())
            } else {
                Some(parent.to_string())
            };
            let reply_to_ids = parent_id.clone().into_iter().collect();

            let permalink = comment.permalink.trim();
            let comment_url =
                if permalink.starts_with("http://") || permalink.starts_with("https://") {
                    permalink.to_string()
                } else if !permalink.is_empty() {
                    if permalink.starts_with('/') {
                        format!("https://www.reddit.com{permalink}")
                    } else {
                        format!("https://www.reddit.com/{permalink}")
                    }
                } else {
                    format!(
                        "https://www.reddit.com/r/{subreddit}/comments/{submission_id}/_/{}/",
                        comment.id
                    )
                };

            out.push(AgentPost {
                id: comment.id.clone(),
                parent_id,
                reply_to_ids,
                author: comment.author.clone(),
                subject: None,
                text: comment.body.clone(),
                raw_html: None,
                timestamp_unix: comment.created_utc,
                url: Some(comment_url),
                media: comment_media_items(subreddit, comment, store),
                is_op: false,
                score: Some(comment.score),
            });
            flatten_comments_for_agent(replies, subreddit, submission_id, store, out);
        }
    }
}
