//! [`RedditCore`], [`RedditTabSession`], [`RedditMessage`], and [`PluginCore`] implementation.

mod agent_bridge;
pub mod card_spec;
mod keybinds;
pub mod page_spec;
pub mod settings_spec;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use scry_core::{
    ArchiveSettings, ArchiveToggleEffect, AuthRecoveryAction, AuthRecoveryState, CardWidthMode,
    CookieDomainSpec, CustomColors, EphemeralMediaRole, FeedItem, MediaExpansionMode, MediaKey,
    NavAction, PluginKeybindSpec, PluginTabStore, ScreenshotCaptureScope,
    ScreenshotFilenameContext, TabId, ThreadArchiveState, TimestampDisplayMode, VirtualStream,
};
use scry_plugin_sdk::cookies::SharedCookieStore;
use scry_plugin_sdk::plugin::{
    CrossUrlMode, CrossUrlRequest, PluginCore, PluginEvent,
    PluginHeaderContext, PluginOutcome, PluginSnapshot, PluginStateRef, PluginTask,
    PluginUpdateContext, PreparedStreamScreenshot, SearchStatus,
};
use scry_plugin_sdk::{
    ArchiveSettingsAction, ArchiveSettingsDrafts, MediaBytesFetcher, PluginContext,
    PluginHeaderAction, PluginRouteMeta, PluginSettingsSection, SavedMediaExportRequest,
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, SettingsSectionSpec,
    StreamScreenshotIntent, StreamScrollerKind,
    format_last_refreshed_pill, is_cache_stale, sanitize_saved_media_filename,
};

use crate::client::{RedditClient, RedditClientError, reddit_cookie_domain_specs};
use crate::model::comment::{FlatCommentEntry, RedditCommentNode, RedditCommentTree};
use crate::model::route::{
    RedditCommentSort, RedditListingSort, RedditRoute, RedditSearchSort, RedditTimeRange,
    RedditUserTab,
};
use crate::model::settings::{
    RedditFilterAction, RedditSettings, RedditThreadViewMode, parse_reddit_filter_rules_text,
};
use crate::model::submission::{RedditListingPage, RedditMediaKind, RedditSubmission};
use crate::store::{RedditStore, RedditStoreStats};

use card_spec::{
    RedditCardSpec, RedditLinkTarget, RedditNestedCardNode, project_comment_card,
    project_more_stub_card, project_stub_card, project_submission_card,
};
use settings_spec::reddit_settings_sections;

pub const REDDIT_PLUGIN_ID: &str = "reddit";

/// Deterministic stable `u64` stream key for a Reddit card key (`"sub:{id}"`, `"c:{id}"`,
/// `"more:{id}"`), used by `VirtualStream` `StreamSelection` and jump-list tracking so selections
/// remain stable across filtering, collapsing, and selected-only mode.
pub fn reddit_card_stream_key(card_key: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in card_key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn expanded_media_scroll_intent(tab_id: TabId, item_key: u64, is_expanded: bool) -> ScrollIntent {
    ScrollIntent {
        tab_id,
        scroller: StreamScrollerKind::Primary,
        op: ScrollOp::AlignItem {
            item_key,
            sub_path: None,
            slot: ScrollSlot::Media,
            mode: ScrollAlignMode::ExpandedMedia {
                is_expanded,
                is_selected: true,
            },
        },
    }
}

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
    let ext = if crate::model::submission::is_streaming_video_manifest_url(url) {
        "mp4".to_string()
    } else {
        path_only
            .rsplit('/')
            .next()
            .and_then(|seg| seg.rsplit_once('.').map(|(_, e)| e))
            .filter(|e| {
                !e.is_empty() && e.len() <= 5 && e.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_else(|| "jpg".to_string())
    };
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
    pub load_gen: u64,
    pub error_message: Option<String>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub filter_query: String,
    pub search_query: String,
    pub search_matches: Vec<usize>,
    pub search_cursor: Option<usize>,
    pub collapsed_comments: HashSet<String>,
    /// Comment paths (`[root_id]` or `[root_id, child_id, ...]`) whose direct replies are expanded
    /// inline underneath the card in Chan-style `RedditThreadViewMode::Flat` mode.
    pub flat_expanded_replies: scry_core::FlatReplyTree<String>,
    pub revealed_sensitive: HashSet<String>,
    pub revealed_stubs: HashSet<String>,
    pub thread_view_mode: Option<RedditThreadViewMode>,
    pub listing_view_mode: Option<scry_core::ListingViewMode>,
    pub catalog_navigation_mode_override: Option<scry_core::CatalogNavigationMode>,
    pub media_only: bool,
    pub downloaded_media: HashMap<String, MediaKey>,
    pub inflight_media: HashSet<String>,
    pub stream: VirtualStream<String>,
}

struct FlatProjectionCtx<'a> {
    subreddit: &'a str,
    author_by_id: &'a HashMap<&'a str, &'a str>,
    children_by_parent: &'a HashMap<&'a str, Vec<&'a crate::model::comment::RedditComment>>,
    settings: &'a RedditSettings,
    timestamp_mode: TimestampDisplayMode,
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
            load_gen: 0,
            error_message: None,
            auth_recovery: None,
            filter_query: String::new(),
            search_query: String::new(),
            search_matches: Vec::new(),
            search_cursor: None,
            collapsed_comments: HashSet::new(),
            flat_expanded_replies: scry_core::FlatReplyTree::new(Self::MAX_FLAT_INLINE_NESTED_DEPTH),
            revealed_sensitive: HashSet::new(),
            revealed_stubs: HashSet::new(),
            thread_view_mode: None,
            listing_view_mode: None,
            catalog_navigation_mode_override: None,
            media_only: false,
            downloaded_media: HashMap::new(),
            inflight_media: HashSet::new(),
            stream: VirtualStream::new(),
        }
    }

    /// Resolves the effective thread display mode (`Threaded` vs `Flat`) for this tab,
    /// preferring any per-tab toggle over `settings.thread_view_mode`.
    pub fn effective_thread_view_mode(&self, settings: &RedditSettings) -> RedditThreadViewMode {
        self.thread_view_mode.unwrap_or(settings.thread_view_mode)
    }

    /// Resolves the effective listing display mode (`Stream` vs `Catalog`) for this tab.
    /// Always returns `ListingViewMode::Stream` on `RedditRoute::Thread`.
    pub fn effective_listing_view_mode(
        &self,
        settings: &RedditSettings,
    ) -> scry_core::ListingViewMode {
        if !self.route.supports_catalog_view() {
            return scry_core::ListingViewMode::Stream;
        }
        self.listing_view_mode
            .unwrap_or(settings.default_listing_view_mode)
    }

    pub fn effective_catalog_navigation_mode(
        &self,
        settings: &RedditSettings,
    ) -> scry_core::CatalogNavigationMode {
        self.catalog_navigation_mode_override
            .unwrap_or(settings.catalog_navigation_mode)
    }

    /// Projects visible listing submissions into `(thread_route, CatalogTileSpec)` pairs for
    /// the shared `CatalogGrid` renderer.
    pub fn project_catalog_tiles(
        &self,
        settings: &RedditSettings,
        timestamp_mode: TimestampDisplayMode,
        match_set: &HashSet<usize>,
    ) -> Vec<(RedditRoute, scry_core::CatalogTileSpec)> {
        let Some(page) = &self.listing else {
            return Vec::new();
        };
        let mut entries: Vec<(RedditRoute, &crate::model::submission::RedditSubmission, u64)> =
            Vec::new();
        for sub_idx in self.visible_submission_indices(settings) {
            if let Some(sub) = page.submissions.get(sub_idx) {
                let key = format!("sub:{}", sub.id);
                let item_key = reddit_card_stream_key(&key);
                if self.stream.is_selected_only() && !self.stream.is_card_selected(item_key) {
                    continue;
                }
                let route = RedditRoute::Thread {
                    subreddit: sub.subreddit.clone(),
                    submission_id: sub.id.clone(),
                    slug: None,
                    comment_id: None,
                    sort: None,
                };
                entries.push((route, sub, item_key));
            }
        }
        let has_load_more = page.after.is_some();
        let focused_idx = if entries.is_empty()
            || (has_load_more && self.stream.focused_idx == entries.len())
        {
            None
        } else {
            Some(self.stream.focused_idx.min(entries.len() - 1))
        };
        entries
            .into_iter()
            .enumerate()
            .map(|(idx, (route, sub, item_key))| {
                let media_key = crate::core::card_spec::submission_catalog_thumb_url(sub)
                    .and_then(|u| self.media_key_for_url(u));
                let is_selected = self.stream.is_card_selected(item_key);
                let tile = crate::core::card_spec::build_reddit_catalog_tile_spec(
                    sub,
                    item_key,
                    media_key,
                    settings,
                    timestamp_mode,
                    &self.revealed_sensitive,
                    focused_idx == Some(idx),
                    match_set.contains(&idx),
                    is_selected,
                );
                (route, tile)
            })
            .collect()
    }

    /// Resolves the [`MediaKey`] stored in `MediaStore` for a downloaded media URL, if ready.
    pub fn media_key_for_url(&self, url: &str) -> Option<MediaKey> {
        self.downloaded_media.get(url).cloned()
    }

    /// Returns `true` when this tab has at least one currently expanded inline animated GIF
    /// (submission `.gif`/Giphy or comment inline GIF) so the `iced` frontend keeps its frame
    /// animation tick subscription active. Runs in O(expanded) / zero markdown allocation.
    pub fn has_expanded_gif(&self, settings: &RedditSettings) -> bool {
        if self.stream.expanded_media.is_empty() {
            return false;
        }
        let submission_attachment_is_gif = |sub: &RedditSubmission, att_idx: usize| match &sub.media
        {
            RedditMediaKind::Image { url, .. } => {
                att_idx == 0 && crate::model::submission::is_gif_url(url)
            }
            RedditMediaKind::Gallery { items } => items
                .get(att_idx)
                .is_some_and(|it| crate::model::submission::is_gif_url(&it.url)),
            _ => false,
        };
        if let Some(ref tree) = self.thread {
            let op_has_expanded_gif = self.stream.expanded_media.iter().any(|k| {
                k.item_key == 0 && submission_attachment_is_gif(&tree.submission, k.attachment_idx)
            });
            if op_has_expanded_gif {
                return true;
            }
            // Any non-OP expanded media item in a thread is an inline comment attachment;
            // check if any comment in the tree carries a GIF (without projecting markdown).
            let any_non_op_expanded = self
                .stream
                .expanded_media
                .iter()
                .any(|k| k.item_key != 0);
            if any_non_op_expanded {
                fn tree_has_comment_gif(
                    nodes: &[crate::model::comment::RedditCommentNode],
                ) -> bool {
                    nodes.iter().any(|n| match n {
                        crate::model::comment::RedditCommentNode::Comment { comment, replies } => {
                            comment.inline_media.iter().any(|m| m.is_gif)
                                || tree_has_comment_gif(replies)
                        }
                        crate::model::comment::RedditCommentNode::More(_) => false,
                    })
                }
                return tree_has_comment_gif(&tree.roots);
            }
            return false;
        }
        if let Some(ref page) = self.listing {
            let visible = self.visible_submission_indices(settings);
            if self.stream.is_selected_only() {
                let selected_visible: Vec<usize> = visible
                    .into_iter()
                    .filter(|&raw_idx| {
                        page.submissions.get(raw_idx).is_some_and(|sub| {
                            self.stream.is_card_selected(reddit_card_stream_key(&format!(
                                "sub:{}",
                                sub.id
                            )))
                        })
                    })
                    .collect();
                return self.stream.expanded_media.iter().any(|k| {
                    selected_visible
                        .get(k.item_key as usize)
                        .and_then(|&raw_idx| page.submissions.get(raw_idx))
                        .is_some_and(|sub| submission_attachment_is_gif(sub, k.attachment_idx))
                });
            }
            return self.stream.expanded_media.iter().any(|k| {
                visible
                    .get(k.item_key as usize)
                    .and_then(|&raw_idx| page.submissions.get(raw_idx))
                    .is_some_and(|sub| submission_attachment_is_gif(sub, k.attachment_idx))
            });
        }
        false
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
                if self.media_only
                    && matches!(
                        sub.media,
                        crate::model::submission::RedditMediaKind::SelfText
                    )
                {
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
    /// flattened comment tree) into [`RedditCardSpec`]s, applying `StreamSelection`
    /// `selected_only` filtering when active.
    pub fn project_cards(
        &self,
        settings: &RedditSettings,
        timestamp_mode: TimestampDisplayMode,
    ) -> Vec<(String, RedditCardSpec)> {
        let mut cards = self.project_cards_unfiltered_by_selection(settings, timestamp_mode);
        if self.stream.is_selected_only() {
            cards.retain(|(k, _)| self.stream.is_card_selected(reddit_card_stream_key(k)));
            let clamped_focus = if cards.is_empty() {
                0
            } else {
                self.stream.focused_idx.min(cards.len() - 1)
            };
            for (idx, (_, spec)) in cards.iter_mut().enumerate() {
                spec.is_focused = idx == clamped_focus;
                if let Some(grid) = spec.media_grid.as_mut() {
                    self.sync_grid_stream_state(idx as u64, grid);
                }
            }
        }
        cards
    }

    /// Populates `grid.active_attachment`, `grid.tile_expansion_modes`, and the summary
    /// `grid.expansion_mode` from `self.stream` for the projected card at `item_key`.
    fn sync_grid_stream_state(&self, item_key: u64, grid: &mut card_spec::RedditMediaGrid) {
        let count = grid.tiles.len();
        grid.active_attachment = self.stream.active_root_attachment(item_key, count);
        grid.tile_expansion_modes = (0..count)
            .map(|ti| self.stream.root_attachment_expansion_mode(item_key, ti))
            .collect();
        grid.expansion_mode = grid
            .tile_expansion_modes
            .iter()
            .copied()
            .find(|m| *m != MediaExpansionMode::Thumbnail)
            .unwrap_or(MediaExpansionMode::Thumbnail);
    }

    /// Projects all visible cards in this tab before `StreamSelection` `selected_only` filtering.
    pub fn project_cards_unfiltered_by_selection(
        &self,
        settings: &RedditSettings,
        timestamp_mode: TimestampDisplayMode,
    ) -> Vec<(String, RedditCardSpec)> {
        let mut out = Vec::new();
        if let Some(tree) = &self.thread {
            let sub_key = format!("sub:{}", tree.submission.id);
            let sub_idx = 0usize;
            let expanded = self.stream.media_expansion_mode(sub_idx as u64, None);
            let sub_selected = self
                .stream
                .is_card_selected(reddit_card_stream_key(&sub_key));
            let mut op_spec = project_submission_card(
                &tree.submission,
                settings,
                timestamp_mode,
                &self.revealed_sensitive,
                expanded,
                self.stream.focused_idx == sub_idx,
                sub_selected,
                true,
            );
            if let Some(grid) = op_spec.media_grid.as_mut() {
                self.sync_grid_stream_state(sub_idx as u64, grid);
            }
            out.push((sub_key, op_spec));

            let q = self.filter_query.trim().to_ascii_lowercase();
            if self.effective_thread_view_mode(settings) == RedditThreadViewMode::Flat {
                let mut next_idx = 1usize;
                let flat_nodes = self.project_flat_thread_nodes(
                    tree,
                    settings,
                    timestamp_mode,
                    &q,
                    &mut next_idx,
                );
                fn flatten_flat_nodes(
                    nodes: Vec<RedditNestedCardNode>,
                    out: &mut Vec<(String, RedditCardSpec)>,
                ) {
                    for node in nodes {
                        out.push((node.card_key, node.spec));
                        flatten_flat_nodes(node.children, out);
                    }
                }
                flatten_flat_nodes(flat_nodes, &mut out);
            } else {
                let flat = tree.flatten_visible(&self.collapsed_comments);
                for entry in flat {
                    match entry {
                        FlatCommentEntry::Comment {
                            comment,
                            collapsed,
                            hidden_descendants,
                            has_replies,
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
                                    has_replies,
                                    settings,
                                    timestamp_mode,
                                    self.stream.focused_idx == idx,
                                    self.stream.is_card_selected(reddit_card_stream_key(&key)),
                                );
                                if let Some(grid) = spec.media_grid.as_mut() {
                                    grid.subreddit = tree.submission.subreddit.clone();
                                    self.sync_grid_stream_state(idx as u64, grid);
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
                        let is_selected =
                            self.stream.is_card_selected(reddit_card_stream_key(&key));
                        let mut spec = project_submission_card(
                            sub,
                            settings,
                            timestamp_mode,
                            &self.revealed_sensitive,
                            expanded,
                            self.stream.focused_idx == idx,
                            is_selected,
                            false,
                        );
                        if let Some(grid) = spec.media_grid.as_mut() {
                            self.sync_grid_stream_state(idx as u64, grid);
                        }
                        out.push((key, spec));
                    }
                }
            }
        }
        for (key, spec) in &mut out {
            let sk = reddit_card_stream_key(key);
            if self.stream.is_spoiler_revealed(sk) {
                scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut spec.body_spans);
                if self.stream.reveal_all_spoilers
                    && let Some(grid) = spec.media_grid.as_mut()
                {
                    grid.sensitive_blurred = false;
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
        if self.stream.is_selected_only() {
            return None;
        }
        let is_flat = self.effective_thread_view_mode(settings) == RedditThreadViewMode::Flat;
        if is_flat && self.flat_expanded_replies.is_empty() {
            return None;
        }
        let tree = self.thread.as_ref()?;
        let expanded = self.stream.media_expansion_mode(0, None);
        let sub_key = format!("sub:{}", tree.submission.id);
        let mut op_card = project_submission_card(
            &tree.submission,
            settings,
            timestamp_mode,
            &self.revealed_sensitive,
            expanded,
            self.stream.focused_idx == 0,
            self.stream
                .is_card_selected(reddit_card_stream_key(&sub_key)),
            true,
        );
        if let Some(grid) = op_card.media_grid.as_mut() {
            self.sync_grid_stream_state(0, grid);
        }
        let q = self.filter_query.trim().to_ascii_lowercase();
        let mut next_idx = 1usize;
        let roots = if is_flat {
            self.project_flat_thread_nodes(tree, settings, timestamp_mode, &q, &mut next_idx)
        } else {
            self.project_comment_nodes_recursive(
                &tree.roots,
                &tree.submission.subreddit,
                settings,
                timestamp_mode,
                &q,
                &mut next_idx,
            )
        };
        Some((op_card, roots))
    }

    /// Maximum inline reply nesting depth in Chan-style `RedditThreadViewMode::Flat` mode.
    pub const MAX_FLAT_INLINE_NESTED_DEPTH: usize = 6;

    /// Builds the canonical card key for a flat-mode comment at `path` (`[id]` -> `"c:<id>"`,
    /// nested inline `[root, child, ...]` -> `"flat_inline:<root>/<child>/..."`).
    pub fn flat_card_key_for_path(path: &[String]) -> String {
        if path.len() == 1 {
            format!("c:{}", path[0])
        } else {
            format!("flat_inline:{}", path.join("/"))
        }
    }

    /// Parses a flat-mode comment path from a card key (`"c:<id>"` or `"flat_inline:<p0>/<p1>/..."`).
    pub fn parse_flat_comment_path(card_key: &str) -> Option<Vec<String>> {
        if let Some(cid) = card_key.strip_prefix("c:") {
            if cid.is_empty() {
                None
            } else {
                Some(vec![cid.to_string()])
            }
        } else if let Some(rest) = card_key.strip_prefix("flat_inline:") {
            let parts: Vec<String> = rest
                .split('/')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            (!parts.is_empty()).then_some(parts)
        } else {
            None
        }
    }

    /// Returns a deterministic order-independent hash of `self.flat_expanded_replies` for
    /// Iced and egui view-cache invalidation.
    pub fn flat_expanded_replies_hash(&self) -> u64 {
        self.flat_expanded_replies.state_hash()
    }

    fn is_comment_hidden_by_filter(
        comment: &crate::model::comment::RedditComment,
        settings: &RedditSettings,
    ) -> bool {
        settings.filter_rules.iter().any(|r| {
            r.action == RedditFilterAction::Hide && r.matches_comment(&comment.author, &comment.body)
        })
    }

    fn is_comment_stubbed_by_filter(
        &self,
        card_key: &str,
        comment: &crate::model::comment::RedditComment,
        settings: &RedditSettings,
    ) -> bool {
        !self.revealed_stubs.contains(card_key)
            && settings.filter_rules.iter().any(|r| {
                r.action == RedditFilterAction::Stub
                    && r.matches_comment(&comment.author, &comment.body)
            })
    }

    /// Returns `true` if `comment_id` has at least one visible (non-`Hide`-filtered) direct reply
    /// in the loaded thread.
    pub fn flat_comment_has_replies(&self, comment_id: &str, settings: &RedditSettings) -> bool {
        let Some(ref tree) = self.thread else {
            return false;
        };
        let target_parent = format!("t1_{comment_id}");
        tree.flatten_chronological().into_iter().any(|c| {
            c.parent_id == target_parent && !Self::is_comment_hidden_by_filter(c, settings)
        })
    }

    /// Toggles inline expansion of direct replies at `path` in Flat mode.
    /// Collapsing `path` also prunes any deeper expanded descendants beneath `path`.
    /// Returns `true` if `path` is now expanded, `false` if collapsed (or if the comment is
    /// stubbed or has no visible direct replies).
    pub fn toggle_flat_replies_at_path(
        &mut self,
        path: Vec<String>,
        settings: &RedditSettings,
    ) -> bool {
        let can_expand = if path.is_empty() {
            false
        } else {
            let leaf_id = path.last().map(String::as_str).unwrap_or("");
            let card_key = Self::flat_card_key_for_path(&path);
            let blocked_by_filter = self
                .thread
                .as_ref()
                .and_then(|tree| {
                    tree.flatten_chronological()
                        .into_iter()
                        .find(|c| c.id == leaf_id)
                })
                .is_some_and(|comment| {
                    Self::is_comment_hidden_by_filter(comment, settings)
                        || self.is_comment_stubbed_by_filter(&card_key, comment, settings)
                });
            !blocked_by_filter && self.flat_comment_has_replies(leaf_id, settings)
        };
        self.flat_expanded_replies
            .toggle_at_path(path, |_| can_expand)
            .is_expanded()
    }

    /// Recursively expands all already-loaded direct/descendant replies beneath `start_path` in
    /// Flat mode (`L` / `stream_nest_expand_subtree`), bounded by `MAX_FLAT_INLINE_NESTED_DEPTH`
    /// and `DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES`. Strictly local-only (zero network calls).
    pub fn expand_full_flat_subtree_at_path(
        &mut self,
        start_path: Vec<String>,
        settings: &RedditSettings,
    ) -> usize {
        let Some(ref tree) = self.thread else {
            return 0;
        };
        let all_comments = tree.flatten_chronological();
        let mut children_by_parent: HashMap<&str, Vec<&crate::RedditComment>> = HashMap::new();
        for c in &all_comments {
            if let Some(pid) = c.parent_id.strip_prefix("t1_")
                && !Self::is_comment_hidden_by_filter(c, settings)
            {
                children_by_parent.entry(pid).or_default().push(c);
            }
        }
        let revealed_stubs = &self.revealed_stubs;
        self.flat_expanded_replies
            .expand_full_subtree(start_path, |path| {
                let Some(leaf_id) = path.last() else {
                    return Vec::new();
                };
                let card_key = Self::flat_card_key_for_path(path);
                let is_stubbed = !revealed_stubs.contains(&card_key)
                    && all_comments
                        .iter()
                        .find(|c| c.id == *leaf_id)
                        .is_some_and(|comment| {
                            settings.filter_rules.iter().any(|r| {
                                r.action == RedditFilterAction::Stub
                                    && r.matches_comment(&comment.author, &comment.body)
                            })
                        });
                if is_stubbed {
                    return Vec::new();
                }
                children_by_parent
                    .get(leaf_id.as_str())
                    .map(|kids| kids.iter().map(|c| c.id.clone()).collect())
                    .unwrap_or_default()
            })
    }

    /// Recursively uncollapses all already-loaded collapsed descendants of `root_comment_id` in
    /// Threaded mode (`L` / `stream_nest_expand_subtree`), capped at
    /// `DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES`. Strictly local-only (never fetches `more` stubs).
    pub fn uncollapse_full_subtree(&mut self, root_comment_id: &str) -> usize {
        let Some(ref tree) = self.thread else {
            return 0;
        };
        let mut target_ids: Vec<String> = Vec::new();
        let mut queue: std::collections::VecDeque<(&crate::RedditComment, &[RedditCommentNode])> =
            std::collections::VecDeque::new();
        fn find_comment<'a>(
            nodes: &'a [RedditCommentNode],
            target: &str,
        ) -> Option<(&'a crate::RedditComment, &'a [RedditCommentNode])> {
            for node in nodes {
                if let RedditCommentNode::Comment { comment, replies } = node {
                    if comment.id == target {
                        return Some((comment, replies.as_slice()));
                    }
                    if let Some(found) = find_comment(replies, target) {
                        return Some(found);
                    }
                }
            }
            None
        }
        if let Some(root_c) = find_comment(&tree.roots, root_comment_id) {
            queue.push_back(root_c);
        }
        while let Some((c, replies)) = queue.pop_front() {
            if target_ids.len() >= scry_core::DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES {
                break;
            }
            target_ids.push(c.id.clone());
            for child in replies {
                if let RedditCommentNode::Comment {
                    comment: cc,
                    replies: cc_replies,
                } = child
                {
                    queue.push_back((cc, cc_replies.as_slice()));
                }
            }
        }
        let mut uncollapsed = 0usize;
        for id in target_ids {
            if self.collapsed_comments.remove(&id) {
                uncollapsed = uncollapsed.saturating_add(1);
            }
        }
        uncollapsed
    }

    /// Collapses all expanded inline replies in Flat mode if any are open; otherwise expands all
    /// visible, non-stubbed top-level comments that have visible direct replies.
    /// Returns `true` if expanded, `false` if collapsed.
    pub fn toggle_all_flat_replies(&mut self, settings: &RedditSettings) -> bool {
        if !self.flat_expanded_replies.is_empty() {
            self.flat_expanded_replies.clear();
            return false;
        }
        let Some(ref tree) = self.thread else {
            return false;
        };
        let visible: Vec<&crate::model::comment::RedditComment> = tree
            .flatten_chronological()
            .into_iter()
            .filter(|c| !Self::is_comment_hidden_by_filter(c, settings))
            .collect();
        let mut has_children: HashSet<&str> = HashSet::new();
        for c in &visible {
            if let Some(pid) = c.parent_id.strip_prefix("t1_") {
                has_children.insert(pid);
            }
        }
        let to_expand: Vec<String> = visible
            .iter()
            .filter(|c| {
                has_children.contains(c.id.as_str())
                    && !self.is_comment_stubbed_by_filter(&format!("c:{}", c.id), c, settings)
            })
            .map(|c| c.id.clone())
            .collect();
        self.flat_expanded_replies.toggle_all_roots(to_expand)
    }

    fn project_flat_thread_nodes(
        &self,
        tree: &RedditCommentTree,
        settings: &RedditSettings,
        timestamp_mode: TimestampDisplayMode,
        q: &str,
        next_idx: &mut usize,
    ) -> Vec<RedditNestedCardNode> {
        let chronological = tree.flatten_chronological();
        let mut author_by_id: HashMap<&str, &str> = HashMap::with_capacity(chronological.len());
        let mut children_by_parent: HashMap<&str, Vec<&crate::model::comment::RedditComment>> =
            HashMap::new();
        for &c in &chronological {
            author_by_id.insert(c.id.as_str(), c.author.as_str());
            if !Self::is_comment_hidden_by_filter(c, settings)
                && let Some(pid) = c.parent_id.strip_prefix("t1_")
            {
                children_by_parent.entry(pid).or_default().push(c);
            }
        }
        let fctx = FlatProjectionCtx {
            subreddit: &tree.submission.subreddit,
            author_by_id: &author_by_id,
            children_by_parent: &children_by_parent,
            settings,
            timestamp_mode,
        };

        let mut out = Vec::new();
        for comment in chronological {
            if Self::is_comment_hidden_by_filter(comment, settings) {
                continue;
            }
            if !q.is_empty()
                && !comment.body.to_ascii_lowercase().contains(q)
                && !comment.author.to_ascii_lowercase().contains(q)
            {
                continue;
            }
            let path = vec![comment.id.clone()];
            out.push(self.build_flat_comment_node(comment, path, &fctx, next_idx));
        }
        out
    }

    fn build_flat_comment_node(
        &self,
        comment: &crate::model::comment::RedditComment,
        path: Vec<String>,
        fctx: &FlatProjectionCtx<'_>,
        next_idx: &mut usize,
    ) -> RedditNestedCardNode {
        let key = Self::flat_card_key_for_path(&path);
        let idx = *next_idx;
        *next_idx += 1;
        let depth = path.len().saturating_sub(1);
        if self.is_comment_stubbed_by_filter(&key, comment, fctx.settings) {
            return RedditNestedCardNode {
                item_key: idx as u64,
                card_key: key.clone(),
                raw_depth: depth as u16,
                spec: project_stub_card(
                    &key,
                    format!("u/{} (filtered comment)", comment.author),
                    0,
                    fctx.settings,
                    self.stream.focused_idx == idx,
                ),
                children: Vec::new(),
            };
        }

        let mut spec = project_comment_card(
            comment,
            false,
            0,
            false,
            fctx.settings,
            fctx.timestamp_mode,
            self.stream.focused_idx == idx,
            self.stream.is_card_selected(reddit_card_stream_key(&key)),
        );
        // Chan-style flat card: zero indentation, parent quote jump link, interactive reply pill.
        spec.nesting_depth = 0;
        spec.footer_pills.clear();
        if let Some(parent_cid) = comment.parent_id.strip_prefix("t1_") {
            let label = match fctx.author_by_id.get(parent_cid) {
                Some(pa) => format!("↳ >>u/{pa} ({parent_cid})"),
                None => format!("↳ >>{parent_cid}"),
            };
            let mut prefixed = vec![
                scry_core::RichTextSpan::link(
                    label,
                    RedditLinkTarget::JumpToComment(parent_cid.to_string()),
                )
                .with_style(scry_core::RichTextStyle::QuoteLink),
                scry_core::RichTextSpan::plain("\n"),
            ];
            prefixed.extend(spec.body_spans);
            spec.body_spans = prefixed;
        } else {
            let mut prefixed = vec![
                scry_core::RichTextSpan::link(
                    "↳ >>OP".to_string(),
                    RedditLinkTarget::JumpToComment(String::new()),
                )
                .with_style(scry_core::RichTextStyle::QuoteLink),
                scry_core::RichTextSpan::plain("\n"),
            ];
            prefixed.extend(spec.body_spans);
            spec.body_spans = prefixed;
        }

        let direct_replies = fctx
            .children_by_parent
            .get(comment.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let is_expanded = self.flat_expanded_replies.contains(&path);
        if !direct_replies.is_empty() {
            let rc = direct_replies.len();
            let can_nest = path.len() < Self::MAX_FLAT_INLINE_NESTED_DEPTH;
            spec.footer_pills.push(card_spec::RedditFooterPill {
                label: if is_expanded {
                    format!("▾ {rc} {}", if rc == 1 { "reply" } else { "replies" })
                } else {
                    format!("💬 {rc} {}", if rc == 1 { "reply" } else { "replies" })
                },
                tone: if is_expanded {
                    card_spec::RedditCardTone::Accent
                } else {
                    card_spec::RedditCardTone::Muted
                },
                action: can_nest.then(|| RedditLinkTarget::ToggleFlatReplies(path.clone())),
            });
        }
        if depth > 0 {
            let parent_path = path[..path.len() - 1].to_vec();
            spec.footer_pills.push(card_spec::RedditFooterPill {
                label: "Close".to_string(),
                tone: card_spec::RedditCardTone::Muted,
                action: Some(RedditLinkTarget::ToggleFlatReplies(parent_path)),
            });
        }
        if let Some(grid) = spec.media_grid.as_mut() {
            grid.subreddit = fctx.subreddit.to_string();
            self.sync_grid_stream_state(idx as u64, grid);
        }

        let mut children = Vec::new();
        if is_expanded && path.len() < Self::MAX_FLAT_INLINE_NESTED_DEPTH {
            for &child in direct_replies {
                let mut child_path = path.clone();
                child_path.push(child.id.clone());
                children.push(self.build_flat_comment_node(child, child_path, fctx, next_idx));
            }
        }

        RedditNestedCardNode {
            item_key: idx as u64,
            card_key: key,
            raw_depth: depth as u16,
            spec,
            children,
        }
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
                            !replies.is_empty(),
                            settings,
                            timestamp_mode,
                            self.stream.focused_idx == idx,
                            self.stream.is_card_selected(reddit_card_stream_key(&key)),
                        );
                        if let Some(grid) = s.media_grid.as_mut() {
                            grid.subreddit = subreddit.to_string();
                            self.sync_grid_stream_state(idx as u64, grid);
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
        walk(&roots, None, target_item_key)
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

/// Toolkit-free offscreen capture snapshot for a [`RedditCore`] stream or CLI screenshot job.
#[derive(Debug, Clone)]
pub struct RedditScreenshotJob {
    pub tab_id: TabId,
    pub tab_state: RedditTabSession,
    pub captured_cards: Vec<(String, RedditCardSpec)>,
    pub settings: RedditSettings,
    pub is_private: bool,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
}

impl RedditScreenshotJob {
    /// Projects this job into the canonical [`scry_core::StandardScreenshotJob`] rendered by
    /// `standard_screenshot_renderer()`.
    pub fn to_standard_screenshot_job(&self) -> scry_core::StandardScreenshotJob {
        let cards = crate::core::page_spec::project_reddit_screenshot_cards(
            self.tab_id,
            &self.captured_cards,
            &self.tab_state,
        )
        .into_iter()
        .map(scry_core::StreamCardSpec::into_unit)
        .collect();
        scry_core::StandardScreenshotJob {
            plugin_prefix: "reddit",
            cards,
            max_visual_depth: 6,
            width_mode: self.settings.card_width_mode,
            max_card_width: self.settings.max_card_width_px as f32,
            render_width: self.render_width.max(240.0),
            font_scale: self.font_scale.clamp(0.5, 3.0),
            crop_to_content_width: self.crop_to_content_width,
            effective_theme: self.effective_theme.clone(),
        }
    }
}

/// Builds the canonical [`ScreenshotFilenameContext`] for a Reddit stream or thread capture
/// (shared between interactive GUI screenshots and headless CLI screenshots).
pub fn build_screenshot_filename_context(
    route: &RedditRoute,
    sess: &RedditTabSession,
    settings: &RedditSettings,
    title: String,
    scope: ScreenshotCaptureScope,
    captured_cards: &[(String, RedditCardSpec)],
) -> ScreenshotFilenameContext {
    let item_ids: Vec<u64> = captured_cards
        .iter()
        .map(|(k, _)| reddit_card_filename_item_id(k))
        .collect();

    let author = sess
        .thread
        .as_ref()
        .map(|t| t.submission.author.clone())
        .or_else(|| {
            sess.listing
                .as_ref()
                .and_then(|p| p.submissions.first().map(|s| s.author.clone()))
        })
        .unwrap_or_default();

    let (collection, stream_slug) = match route {
        RedditRoute::Subreddit {
            subreddit, sort, ..
        } => (subreddit.clone(), sort.slug().to_string()),
        RedditRoute::Thread {
            subreddit,
            submission_id,
            ..
        } => (subreddit.clone(), submission_id.clone()),
        RedditRoute::User { username, tab, .. } => {
            ("user".to_string(), format!("{username}_{}", tab.slug()))
        }
        RedditRoute::Search {
            query, subreddit, ..
        } => (
            subreddit.clone().unwrap_or_else(|| "search".to_string()),
            scry_core::sanitize_filename_slug(query),
        ),
    };

    let mode_slug = if sess.thread.is_some() {
        match sess.effective_thread_view_mode(settings) {
            RedditThreadViewMode::Threaded => "threaded",
            RedditThreadViewMode::Flat => "flat",
        }
    } else {
        "listing"
    };

    ScreenshotFilenameContext {
        plugin: REDDIT_PLUGIN_ID.to_string(),
        site: "reddit".to_string(),
        collection,
        stream: stream_slug,
        author,
        title,
        mode: mode_slug.to_string(),
        scope,
        item_ids,
        is_container: false,
    }
}

/// Maps a Reddit card key (`"sub:{id}"`, `"c:{id}"`, `"more:{id}"`) to a deterministic numeric
/// item ID for [`ScreenshotFilenameContext::item_ids`].
pub fn reddit_card_filename_item_id(card_key: &str) -> u64 {
    let raw = card_key
        .strip_prefix("sub:")
        .or_else(|| card_key.strip_prefix("c:"))
        .or_else(|| card_key.strip_prefix("more:"))
        .unwrap_or(card_key);
    u64::from_str_radix(raw, 36).unwrap_or_else(|_| reddit_card_stream_key(card_key))
}

#[derive(Debug, Clone)]
pub struct RedditCacheHydrated {
    pub tab_id: TabId,
    pub route: RedditRoute,
    pub load_gen: u64,
    pub thread: Option<crate::store::CachedThreadRecord>,
    pub listing: Option<crate::store::CachedListingRecord>,
    pub downloaded_media: HashMap<String, MediaKey>,
    pub archived_media_urls: HashSet<String>,
}

#[derive(Debug, Clone)]
pub struct RedditDiskMediaRehydrated {
    pub tab_id: TabId,
    pub route: RedditRoute,
    pub evicted_urls: Vec<(String, PathBuf)>,
    pub downloaded_media: HashMap<String, MediaKey>,
    pub archived_media_urls: HashSet<String>,
}

#[derive(Debug, Clone)]
pub enum RedditMessage {
    Noop,
    RefreshTab(TabId),
    SubredditInfoLoaded {
        subreddit_lower: String,
        is_private: bool,
        private_gen: u64,
        result: Result<crate::model::RedditSubredditInfo, String>,
    },
    CacheHydrated(Box<RedditCacheHydrated>),
    DiskMediaRehydrated(Box<RedditDiskMediaRehydrated>),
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
    ToggleFlatReplies {
        tab_id: TabId,
        path: Vec<String>,
    },
    RevealSensitive {
        tab_id: TabId,
        submission_id: String,
    },
    ToggleArchiveThread(TabId),
    LinkEmbedAction {
        tab_id: TabId,
        action: scry_plugin_sdk::LinkEmbedAction,
    },
    LinkEmbedResolved(scry_plugin_sdk::LinkEmbedResolvedEvent),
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
    ArchiveSettings(ArchiveSettingsAction),
    PruneRollingCache,
    StoreStatsLoaded {
        stats_gen: u64,
        stats: RedditStoreStats,
    },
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
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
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
        attachment_idx: usize,
        full_url: String,
        is_video: bool,
    },
    ToggleMediaZoom {
        tab_id: TabId,
        item_key: u64,
        attachment_idx: usize,
        full_url: String,
    },
    ToggleThreadViewMode(TabId),
    SetDefaultThreadViewMode(RedditThreadViewMode),
    ToggleListingViewMode(TabId),
    ToggleMediaOnly(TabId),
    SetDefaultListingViewMode(scry_core::ListingViewMode),
    CardLayoutSettings(scry_plugin_sdk::CardLayoutSettingsAction),
    OpenSubmissionThread {
        tab_id: TabId,
        route: RedditRoute,
        background: bool,
    },
    SaveMedia {
        tab_id: TabId,
        url: String,
        suggested_name: String,
        save_as: bool,
    },
    ToggleSelectedOnly(TabId),
    ClearSelection(TabId),
    ScreenshotSelected(TabId),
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
    pub global_card_layout: scry_core::CardLayoutSettings,
    last_content_size: Option<(f32, f32)>,
    pub cookies: SharedCookieStore,
    pub client: RedditClient,
    pub store_coord: scry_plugin_sdk::StoreCoordinator<RedditStore>,
    pub cached_store_stats: RedditStoreStats,
    pub max_card_width_draft: String,
    pub archive_drafts: ArchiveSettingsDrafts,
    pub default_data_dir: PathBuf,
    pub rolling_cache_dir: PathBuf,
    pub saved_media_dir: PathBuf,
    pub default_saved_media_dir: PathBuf,
    pub shell_user_agent: Option<String>,
    pub allow_account_cookies_in_private: bool,
    pub external_player_command: String,
    pub yt_dlp_command: String,
    pub is_sandboxed: bool,
    pub default_session: RedditTabSession,
    pub pending_open_tab_focus: HashMap<TabId, u64>,
    pub subreddit_info_cache: HashMap<String, crate::model::SubredditInfoCacheEntry>,
    pub private_subreddit_info_cache: HashMap<String, crate::model::SubredditInfoCacheEntry>,
    pub private_subreddit_info_gen: u64,
    pub link_embeds: scry_plugin_sdk::PluginLinkEmbedHost,
}

impl Default for RedditCore {
    fn default() -> Self {
        Self::new()
    }
}

impl RedditCore {
    pub(super) fn build_media_player(&self) -> scry_plugin_sdk::ExternalMediaPlayer {
        let cmd = self.external_player_command.trim();
        let player = if cmd.is_empty() {
            scry_plugin_sdk::ExternalMediaPlayer::new()
        } else {
            scry_plugin_sdk::ExternalMediaPlayer::with_command(cmd)
        };
        player.with_proxy_policy(self.client.proxy_policy())
    }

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
            global_card_layout: scry_core::CardLayoutSettings::default(),
            last_content_size: None,
            cookies,
            client,
            store_coord: scry_plugin_sdk::StoreCoordinator::new(store),
            cached_store_stats: RedditStoreStats::default(),
            max_card_width_draft: crate::model::settings::DEFAULT_REDDIT_MAX_CARD_WIDTH_PX
                .to_string(),
            default_data_dir: default_dir,
            rolling_cache_dir,
            default_saved_media_dir: saved_media_dir.clone(),
            saved_media_dir,
            shell_user_agent: None,
            allow_account_cookies_in_private: false,
            external_player_command: scry_core::DEFAULT_EXTERNAL_PLAYER_COMMAND.to_string(),
            yt_dlp_command: scry_core::DEFAULT_YT_DLP_COMMAND.to_string(),
            is_sandboxed: false,
            default_session: RedditTabSession::default(),
            pending_open_tab_focus: HashMap::new(),
            subreddit_info_cache: HashMap::new(),
            private_subreddit_info_cache: HashMap::new(),
            private_subreddit_info_gen: 0,
            link_embeds: scry_plugin_sdk::PluginLinkEmbedHost::new(),
        }
    }

    fn push_task(tasks: &mut PluginTask<RedditMessage>, task: PluginTask<RedditMessage>) {
        let prev = std::mem::replace(tasks, PluginTask::none());
        *tasks = PluginTask::batch([prev, task]);
    }

    pub(crate) fn schedule_autoload_link_embeds_for_tab(
        &mut self,
        tab_id: TabId,
        is_private: bool,
        sess: &RedditTabSession,
    ) -> PluginTask<RedditMessage> {
        if self.link_embeds.effective_mode(is_private) != scry_core::LinkEmbedMode::AutoLoad {
            return PluginTask::none();
        }
        let cards = sess.project_cards(&self.settings, TimestampDisplayMode::Relative);
        let keys: Vec<scry_core::LinkEmbedKey> = cards
            .iter()
            .flat_map(|(_, spec)| {
                scry_core::extract_embed_keys_in_order(&spec.body_spans)
                    .into_iter()
                    .map(|(k, _)| k)
            })
            .collect();
        self.link_embeds.schedule_autoload_for_keys(
            tab_id,
            is_private,
            keys,
            RedditMessage::LinkEmbedResolved,
        )
    }

    /// Creates a `RedditCore` pointed at a custom base URL (for loopback integration tests).
    pub fn with_base_url(base_url: impl Into<String>, data_dir: PathBuf) -> Self {
        let mut core = Self::new();
        core.default_data_dir = data_dir.clone();
        core.rolling_cache_dir = data_dir.join("rolling_media");
        core.saved_media_dir = data_dir.join("saved_media");
        core.default_saved_media_dir = core.saved_media_dir.clone();
        core.store_coord
            .replace_store(RedditStore::new_with_rolling_dir(
                data_dir,
                core.rolling_cache_dir.clone(),
            ));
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

    pub fn store(&self) -> &RedditStore {
        self.store_coord.store()
    }

    fn refresh_store_path(&mut self) {
        let next = RedditStore::new_with_rolling_dir(
            self.effective_data_dir(),
            self.rolling_cache_dir.clone(),
        );
        self.store_coord.replace_store(next);
    }

    fn spawn_refresh_store_stats(&mut self) -> PluginTask<RedditMessage> {
        self.store_coord.spawn_stats(
            |store| store.stats(),
            |stats_gen, stats| RedditMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    fn spawn_save_listing(
        &mut self,
        cache_key: String,
        page: RedditListingPage,
        archive: ArchiveSettings,
        now_unix: i64,
    ) -> PluginTask<RedditMessage> {
        self.store_coord.spawn_stats(
            move |store| {
                if let Err(e) = store.save_listing(&cache_key, &page, archive, now_unix) {
                    tracing::warn!(target: "scry::reddit", "Failed to cache Reddit listing: {e}");
                }
                store.stats()
            },
            |stats_gen, stats| RedditMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    fn spawn_save_thread(
        &mut self,
        tree: RedditCommentTree,
        archive: ArchiveSettings,
        explicit_archive: bool,
        full_media_archived: bool,
        now_unix: i64,
    ) -> PluginTask<RedditMessage> {
        self.store_coord.spawn_stats(
            move |store| {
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
            },
            |stats_gen, stats| RedditMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    fn spawn_set_thread_archived(
        &mut self,
        submission_id: String,
        archived: bool,
    ) -> PluginTask<RedditMessage> {
        self.store_coord.spawn_stats(
            move |store| {
                if let Err(e) = store.set_thread_archived(&submission_id, archived) {
                    tracing::warn!(target: "scry::reddit", "Failed to update thread archived flag: {e}");
                }
                store.stats()
            },
            |stats_gen, stats| RedditMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    fn spawn_delete_thread(&mut self, submission_id: String) -> PluginTask<RedditMessage> {
        self.store_coord.spawn_stats(
            move |store| {
                if let Err(e) = store.delete_thread(&submission_id) {
                    tracing::warn!(target: "scry::reddit", "Failed to delete Reddit thread: {e}");
                }
                store.stats()
            },
            |stats_gen, stats| RedditMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    fn spawn_prune_rolling_cache(
        &mut self,
        archive: ArchiveSettings,
        now_unix: i64,
    ) -> PluginTask<RedditMessage> {
        self.store_coord.spawn_stats(
            move |store| {
                if let Err(e) = store.prune_rolling_cache(archive, now_unix) {
                    tracing::warn!(target: "scry::reddit", "Failed to prune Reddit rolling cache: {e}");
                }
                store.stats()
            },
            |stats_gen, stats| RedditMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    pub(crate) fn prune_evicted_downloaded_media(
        sess: &mut RedditTabSession,
        media: &scry_plugin_sdk::MediaStore,
    ) {
        scry_plugin_sdk::media_hydration::prune_evicted_media_keys(&mut sess.downloaded_media, media);
    }

    fn seed_persisted_disk_media_for_thread(
        store: &RedditStore,
        tree: &RedditCommentTree,
        downloaded_media: &mut HashMap<String, MediaKey>,
        archived_media_urls: &mut HashSet<String>,
    ) {
        let mut urls = Self::collect_full_media_urls_for_tree(tree);
        Self::collect_thumb_urls_for_submission(&tree.submission, &mut urls);
        Self::collect_comment_media_urls(&tree.roots, &mut urls);
        scry_plugin_sdk::media_hydration::seed_persisted_disk_media_urls(
            false,
            urls.iter().map(String::as_str),
            |u| store.media_path_for_url(u),
            |u| store.rolling_media_path_for_url(u),
            downloaded_media,
            archived_media_urls,
        );
    }

    fn seed_persisted_disk_media_for_listing(
        store: &RedditStore,
        page: &RedditListingPage,
        downloaded_media: &mut HashMap<String, MediaKey>,
        archived_media_urls: &mut HashSet<String>,
    ) {
        let mut urls = Vec::new();
        for sub in &page.submissions {
            Self::collect_thumb_urls_for_submission(sub, &mut urls);
        }
        scry_plugin_sdk::media_hydration::seed_persisted_disk_media_urls(
            false,
            urls.iter().map(String::as_str),
            |u| store.media_path_for_url(u),
            |u| store.rolling_media_path_for_url(u),
            downloaded_media,
            archived_media_urls,
        );
    }

    fn seed_persisted_media_urls(
        &self,
        is_private: bool,
        sess: &mut RedditTabSession,
        tree: &RedditCommentTree,
    ) {
        if is_private {
            return;
        }
        Self::seed_persisted_disk_media_for_thread(
            self.store(),
            tree,
            &mut sess.downloaded_media,
            &mut sess.archived_media_urls,
        );
    }

    fn ensure_expanded_media_resident(
        &self,
        tab_id: TabId,
        sess: &mut RedditTabSession,
        media: &scry_plugin_sdk::MediaStore,
        full_url: String,
    ) -> PluginTask<RedditMessage> {
        let resident_key = sess
            .downloaded_media
            .get(&full_url)
            .filter(|k| media.is_key_resident(k))
            .cloned();
        if let Some(k) = resident_key {
            media.pin_tab_expanded(tab_id, &k);
            PluginTask::none()
        } else {
            sess.downloaded_media.remove(&full_url);
            self.spawn_media_downloads(tab_id, sess, vec![full_url], true)
        }
    }

    fn collect_expanded_full_media_urls(&self, sess: &RedditTabSession) -> Vec<String> {
        if sess.stream.expanded_media.is_empty() {
            return Vec::new();
        }
        let cards = sess.project_cards(&self.settings, TimestampDisplayMode::Relative);
        let mut urls = Vec::new();
        for (idx, (_, spec)) in cards.iter().enumerate() {
            let Some(ref grid) = spec.media_grid else {
                continue;
            };
            if !sess
                .stream
                .is_any_item_attachment_expanded(idx as u64, None, grid.tiles.len())
            {
                continue;
            }
            for (tile_idx, tile) in grid.tiles.iter().enumerate() {
                if sess
                    .stream
                    .root_attachment_expansion_mode(idx as u64, tile_idx)
                    == MediaExpansionMode::Thumbnail
                {
                    continue;
                }
                let url = tile
                    .full_key
                    .clone()
                    .unwrap_or_else(|| tile.thumb_key.clone());
                if !url.is_empty() {
                    urls.push(url);
                }
            }
        }
        urls
    }

    fn rehydrate_missing_tab_media(
        &self,
        tab_id: TabId,
        sess: &mut RedditTabSession,
        media: &scry_plugin_sdk::MediaStore,
        is_private: bool,
    ) -> PluginTask<RedditMessage> {
        scry_plugin_sdk::media_hydration::prune_evicted_ephemeral_media_keys(
            &mut sess.downloaded_media,
            media,
        );
        let thumb_urls = Self::collect_thumb_urls_for_session(sess);
        let orig_urls = self.collect_expanded_full_media_urls(sess);
        if is_private {
            let thumb_task = self.spawn_media_downloads(tab_id, sess, thumb_urls, false);
            let orig_task = self.spawn_media_downloads(tab_id, sess, orig_urls, true);
            return PluginTask::batch(vec![thumb_task, orig_task]);
        }
        // Check both evicted disk keys and missing URLs off the UI thread so warm tab switches
        // never perform synchronous filesystem `stat()` syscalls.
        let disk_entries = scry_plugin_sdk::media_hydration::collect_disk_media_entries(
            &sess.downloaded_media,
        );
        let mut missing_urls: Vec<String> = thumb_urls
            .iter()
            .chain(orig_urls.iter())
            .filter(|u| !sess.downloaded_media.contains_key(u.as_str()))
            .cloned()
            .collect();
        missing_urls.sort();
        missing_urls.dedup();
        if disk_entries.is_empty() && missing_urls.is_empty() {
            return PluginTask::none();
        }
        let store = self.store().clone();
        let route = sess.route.clone();
        PluginTask::future(async move {
            let (evicted_urls, downloaded_media, archived_media_urls) =
                tokio::task::spawn_blocking(move || {
                    let evicted =
                        scry_plugin_sdk::media_hydration::find_missing_disk_media_entries(
                            disk_entries,
                        );
                    let mut downloaded = HashMap::new();
                    let mut archived = HashSet::new();
                    scry_plugin_sdk::media_hydration::seed_persisted_disk_media_urls(
                        false,
                        missing_urls
                            .iter()
                            .map(String::as_str)
                            .chain(evicted.iter().map(|(u, _)| u.as_str())),
                        |u| store.media_path_for_url(u),
                        |u| store.rolling_media_path_for_url(u),
                        &mut downloaded,
                        &mut archived,
                    );
                    (evicted, downloaded, archived)
                })
                .await
                .unwrap_or_else(|_| (Vec::new(), HashMap::new(), HashSet::new()));
            RedditMessage::DiskMediaRehydrated(Box::new(RedditDiskMediaRehydrated {
                tab_id,
                route,
                evicted_urls,
                downloaded_media,
                archived_media_urls,
            }))
        })
    }

    fn rehydrate_tab_if_ready(
        &self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, RedditRoute, RedditTabSession>,
        is_private: bool,
    ) -> PluginTask<RedditMessage> {
        let media_ref = state.media.shallow_static_clone();
        if let Some(sess) = state.tab_mut(tab_id)
            && !sess.loading
        {
            self.rehydrate_missing_tab_media(tab_id, sess, &media_ref, is_private)
        } else {
            PluginTask::none()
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
                return Some(if self.store().media_dir().is_dir() {
                    self.store().media_dir().to_path_buf()
                } else {
                    self.store().root_dir().to_path_buf()
                });
            }
            if self
                .store()
                .load_thread_archive_flags(&tree.submission.id)
                .ok()
                .flatten()
                .is_some()
            {
                return Some(if self.store().rolling_media_dir().is_dir() {
                    self.store().rolling_media_dir().to_path_buf()
                } else {
                    self.store().root_dir().to_path_buf()
                });
            }
        }
        Some(self.saved_media_dir.clone())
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
        let media_ref = state.media.shallow_static_clone();
        let session = state.tab_or_default(tab_id, is_private);
        if session.route != *route {
            session.inflight_media.clear();
        }
        session.load_gen = session.load_gen.wrapping_add(1);
        let load_gen = session.load_gen;
        scry_plugin_sdk::media_hydration::prune_evicted_ephemeral_media_keys(
            &mut session.downloaded_media,
            &media_ref,
        );
        session.route = route.clone();
        session.error_message = None;
        session.auth_recovery = None;

        let is_uncached_thread_variant = matches!(
            route,
            RedditRoute::Thread {
                comment_id: Some(_),
                ..
            } | RedditRoute::Thread { sort: Some(_), .. }
        );
        if !force_remote && !is_private && !is_uncached_thread_variant {
            session.loading = true;
            let store = self.store().clone();
            let cache_route = route.clone();
            return Some(PluginTask::future(async move {
                let r_for_blocking = cache_route.clone();
                let (thread, listing, downloaded_media, archived_media_urls) =
                    tokio::task::spawn_blocking(move || {
                        let mut downloaded = HashMap::new();
                        let mut archived = HashSet::new();
                        match &r_for_blocking {
                            RedditRoute::Thread {
                                submission_id,
                                comment_id,
                                sort,
                                ..
                            } if comment_id.is_none() && sort.is_none() => {
                                let rec = store.load_thread(submission_id).ok().flatten();
                                if let Some(ref r) = rec {
                                    Self::seed_persisted_disk_media_for_thread(
                                        &store,
                                        &r.tree,
                                        &mut downloaded,
                                        &mut archived,
                                    );
                                }
                                (rec, None, downloaded, archived)
                            }
                            RedditRoute::Thread { .. } => (None, None, downloaded, archived),
                            _ => {
                                let rec = store
                                    .load_listing(&r_for_blocking.cache_key())
                                    .ok()
                                    .flatten();
                                if let Some(ref r) = rec {
                                    Self::seed_persisted_disk_media_for_listing(
                                        &store,
                                        &r.page,
                                        &mut downloaded,
                                        &mut archived,
                                    );
                                }
                                (None, rec, downloaded, archived)
                            }
                        }
                    })
                    .await
                    .unwrap_or_else(|_| (None, None, HashMap::new(), HashSet::new()));
                RedditMessage::CacheHydrated(Box::new(RedditCacheHydrated {
                    tab_id,
                    route: cache_route,
                    load_gen,
                    thread,
                    listing,
                    downloaded_media,
                    archived_media_urls,
                }))
            }));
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
                let bytes = match client.fetch_media_bytes(&url, &ua_clone).await {
                    Ok(b) => Some(b),
                    Err(err) => {
                        tracing::warn!(url = %url, is_orig, "reddit media fetch failed: {err}");
                        None
                    }
                };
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
            if self.store().has_persisted_media(&url) {
                sess.archived_media_urls.insert(url.clone());
                sess.downloaded_media
                    .insert(url.clone(), MediaKey::Disk(self.store().media_path_for_url(&url)));
                continue;
            }
            sess.full_media_inflight = sess.full_media_inflight.saturating_add(1);
            let client = self.client.clone();
            let store = self.store().clone();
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
        self.external_player_command = ctx.external_player_command.clone();
        self.yt_dlp_command = ctx.yt_dlp_command.clone();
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
        self.client.set_sandboxed(ctx.is_sandboxed);
        self.on_proxy_policy_changed(&ctx.proxy_policy);
        self.link_embeds.sync_from_context(ctx);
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
        let data_dir_changed = self.settings.custom_data_dir != settings.custom_data_dir;
        self.settings = settings;
        self.max_card_width_draft = self.settings.max_card_width_px.to_string();
        self.sync_archive_drafts();
        if data_dir_changed {
            self.refresh_store_path();
            self.cached_store_stats = RedditStoreStats::default();
        }
        self.client.set_rate_limit_config(
            self.settings.request_interval_ms,
            self.settings.enforce_rate_limits,
        );
    }

    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy) {
        self.link_embeds.sync_proxy_policy(policy);
        if let Err(err) = self.client.set_proxy_policy(policy) {
            tracing::warn!(
                plugin = "reddit",
                proxy = %policy.redacted_display(),
                error = %err,
                "Failed to apply live ProxyPolicy; reddit client failing closed"
            );
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.global_archive = settings.archive;
        self.global_card_layout = settings.card_layout;
        self.settings
            .sync_effective_card_layout(self.global_card_layout);
        if self.settings.card_layout_override.inherit_global {
            self.max_card_width_draft = self.global_card_layout.max_card_width.to_string();
        }
        self.saved_media_dir = settings
            .saved_media_dir_override
            .clone()
            .unwrap_or_else(|| self.default_saved_media_dir.clone());
        let trimmed_ua = settings.default_user_agent.trim();
        self.shell_user_agent = (!trimmed_ua.is_empty()).then(|| trimmed_ua.to_string());
        self.allow_account_cookies_in_private = settings.use_account_cookies_in_private_tabs;
        self.external_player_command = settings.external_player_command.clone();
        self.yt_dlp_command = settings.yt_dlp_command.clone();
        if let Some(ref ua) = self.shell_user_agent {
            self.cookies.set_default_user_agent(ua.clone());
        }
        self.cookies
            .set_use_account_cookies_in_private_tabs(self.allow_account_cookies_in_private);
        self.link_embeds.sync_shell_settings(settings);
    }

    fn on_shell_settings_changed_with_tabs(
        &mut self,
        settings: &scry_core::ShellSettings,
        tabs: &mut PluginTabStore<Self::TabState>,
        active_tab: Option<TabId>,
    ) -> PluginTask<Self::Message> {
        self.link_embeds.sync_shell_settings(settings);
        if let Some(tid) = active_tab
            && let Some(sess) = tabs.get(tid)
        {
            let is_private = tabs.is_tab_private(tid);
            return self.schedule_autoload_link_embeds_for_tab(tid, is_private, sess);
        }
        PluginTask::none()
    }

    fn on_tab_closed(&mut self, tab_id: TabId, _is_private: bool) {
        self.link_embeds.on_tab_closed(tab_id);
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
            icon: String::new(),
            label: "r/popular".to_string(),
            is_active: false,
        }]
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        let mut specs = vec![
            PluginKeybindSpec::tab(
                "toggle_thread_mode",
                "Toggle Threaded / Flat Chronological View",
                ["v"],
                Some("Reddit"),
            ),
            PluginKeybindSpec::tab(
                "cycle_sort",
                "Cycle Listing / Comment / Search Sort",
                ["s"],
                Some("Reddit"),
            ),
            PluginKeybindSpec::tab(
                "cycle_time_range",
                "Cycle Time Range (Hour / Day / Week / Month / Year / All)",
                ["p"],
                Some("Reddit"),
            ),
            PluginKeybindSpec::tab(
                "prev_subtab",
                "Previous User Profile Tab",
                ["["],
                Some("Reddit"),
            ),
            PluginKeybindSpec::tab(
                "next_subtab",
                "Next User Profile Tab",
                ["]"],
                Some("Reddit"),
            ),
            PluginKeybindSpec::tab(
                "load_more_listing",
                "Load More Listing Items",
                ["m"],
                Some("Reddit"),
            ),
        ];
        specs.extend(scry_core::spoiler_reveal_keybind_specs(Some("Reddit")));
        specs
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
            RedditMessage::Noop => {}
            RedditMessage::SubredditInfoLoaded {
                subreddit_lower,
                is_private,
                private_gen,
                result,
            } => {
                if is_private && private_gen != self.private_subreddit_info_gen {
                    return PluginOutcome::none();
                }
                let cache = if is_private {
                    &mut self.private_subreddit_info_cache
                } else {
                    &mut self.subreddit_info_cache
                };
                let entry = cache.entry(subreddit_lower).or_default();
                entry.is_loading = false;
                match result {
                    Ok(info) => {
                        entry.info = Some(info);
                        entry.error = None;
                    }
                    Err(err) => {
                        entry.error = Some(err);
                    }
                }
            }
            RedditMessage::DiskMediaRehydrated(payload) => {
                let RedditDiskMediaRehydrated {
                    tab_id,
                    route,
                    evicted_urls,
                    downloaded_media,
                    archived_media_urls,
                } = *payload;
                if let Some(session) = state.tab_mut(tab_id)
                    && session.route == route
                {
                    for (url, checked_path) in evicted_urls {
                        if session.downloaded_media.get(&url) == Some(&MediaKey::Disk(checked_path))
                        {
                            session.downloaded_media.remove(&url);
                        }
                    }
                    session.downloaded_media.extend(downloaded_media);
                    session.archived_media_urls.extend(archived_media_urls);
                    let thumb_urls = Self::collect_thumb_urls_for_session(session);
                    let orig_urls = self.collect_expanded_full_media_urls(session);
                    let thumb_task =
                        self.spawn_media_downloads(tab_id, session, thumb_urls, false);
                    let orig_task = self.spawn_media_downloads(tab_id, session, orig_urls, true);
                    out.tasks = PluginTask::batch(vec![thumb_task, orig_task]);
                }
            }
            RedditMessage::CacheHydrated(payload) => {
                let RedditCacheHydrated {
                    tab_id,
                    route,
                    load_gen,
                    thread,
                    listing,
                    downloaded_media,
                    archived_media_urls,
                } = *payload;
                let now = chrono::Utc::now().timestamp();
                let stale_mins = self.settings.auto_refresh_stale_pages_mins;
                let mut cached_thumb_task = PluginTask::none();
                let mut need_remote = true;
                if let Some(session) = state.tab_mut(tab_id)
                    && session.route == route
                    && session.load_gen == load_gen
                {
                    let cached_at_unix = if let Some(rec) = thread {
                        session.thread = Some(rec.tree);
                        session.listing = None;
                        session.archive_state = ThreadArchiveState {
                            is_archived: rec.archived,
                            is_full_media_archived: rec.full_media_archived,
                            full_media_downloading: false,
                            explicitly_unarchived: false,
                        };
                        Some(rec.cached_at_unix)
                    } else if let Some(rec) = listing {
                        session.listing = Some(rec.page);
                        session.thread = None;
                        Some(rec.cached_at_unix)
                    } else {
                        None
                    };
                    if let Some(cached_at) = cached_at_unix {
                        session.downloaded_media.extend(downloaded_media);
                        session.archived_media_urls.extend(archived_media_urls);
                        session.last_refreshed_unix = Some(cached_at);
                        let thumb_urls = Self::collect_thumb_urls_for_session(session);
                        cached_thumb_task =
                            self.spawn_media_downloads(tab_id, session, thumb_urls, false);
                        if !is_cache_stale(cached_at, stale_mins, now) {
                            session.loading = false;
                            need_remote = false;
                        }
                    }
                    if need_remote {
                        session.loading = true;
                    }
                } else {
                    need_remote = false;
                }
                if need_remote {
                    out.tasks = PluginTask::batch(vec![
                        cached_thumb_task,
                        self.spawn_fetch_route(tab_id, route, None, false),
                    ]);
                } else {
                    out.tasks = cached_thumb_task;
                }
                if let Some(sess) = state.tab(tab_id) {
                    let is_priv = state.is_tab_private(tab_id);
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_priv, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            RedditMessage::LinkEmbedAction { tab_id, action } => {
                let is_priv = state.is_tab_private(tab_id);
                let task = self.link_embeds.handle_action(
                    tab_id,
                    is_priv,
                    action,
                    state.media,
                    &mut out,
                    RedditMessage::LinkEmbedResolved,
                );
                Self::push_task(&mut out.tasks, task);
            }
            RedditMessage::LinkEmbedResolved(ev) => {
                if state.tab(ev.tab_id).is_some() {
                    self.link_embeds.handle_resolved(ev, state.media);
                }
            }
            RedditMessage::RefreshTab(tab_id) => {
                if state.tab(tab_id).is_some_and(|s| s.loading) {
                    return out;
                }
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
            RedditMessage::ToggleFlatReplies { tab_id, path } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    if sess.stream.is_selected_only() {
                        return out;
                    }
                    let expanded = sess.toggle_flat_replies_at_path(path.clone(), &self.settings);
                    let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let target_key = RedditTabSession::flat_card_key_for_path(&path);
                    if let Some(idx) = cards.iter().position(|(k, _)| k == &target_key) {
                        sess.stream.focused_idx = idx;
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: idx as u64,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: if expanded {
                                    ScrollAlignMode::ExpandedCard
                                } else {
                                    ScrollAlignMode::CollapsedCard
                                },
                            },
                        });
                    }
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
                        let toast = match effect {
                            ArchiveToggleEffect::Archive {
                                download_full_media: true,
                            } => scry_core::TabToast::success("Archiving thread with full media..."),
                            ArchiveToggleEffect::Archive {
                                download_full_media: false,
                            } => scry_core::TabToast::success("Archived thread"),
                            ArchiveToggleEffect::DemoteToRolling
                            | ArchiveToggleEffect::RemoveFromArchive => {
                                scry_core::TabToast::info("Unarchived thread")
                            }
                        };
                        out.push_tab_toast(
                            tab_id,
                            toast,
                            Some(std::time::Duration::from_secs(2)),
                        );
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
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Archiving thread with full media..."),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            RedditMessage::ArchiveMediaPersisted {
                tab_id,
                url,
                persisted_path,
            } => {
                let media_ref = state.media.shallow_static_clone();
                if let Some(sess) = state.tab_mut(tab_id) {
                    if !sess.archive_state.is_archived {
                        return PluginOutcome::none();
                    }
                    sess.full_media_inflight = sess.full_media_inflight.saturating_sub(1);
                    if let Some(path) = persisted_path {
                        sess.archived_media_urls.insert(url.clone());
                        if path.is_file() {
                            let disk_key = MediaKey::Disk(path);
                            media_ref.invalidate_key(disk_key.clone());
                            sess.downloaded_media.insert(url, disk_key);
                        }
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
                    let _ = self.build_media_player().play_url(&url, self.is_sandboxed);
                }
                RedditLinkTarget::ToggleCollapse(comment_id) => {
                    return self.update(
                        _ctx,
                        state,
                        RedditMessage::ToggleCollapseComment { tab_id, comment_id },
                    );
                }
                RedditLinkTarget::ToggleFlatReplies(path) => {
                    return self.update(
                        _ctx,
                        state,
                        RedditMessage::ToggleFlatReplies { tab_id, path },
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
                                let prev_key = cards
                                    .get(prev_idx)
                                    .map(|(k, _)| reddit_card_stream_key(k))
                                    .unwrap_or(prev_idx as u64);
                                sess.stream
                                    .jump_list
                                    .record_jump(scry_core::StreamJumpEntry::root(
                                        prev_key,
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
                viewport_width,
                viewport_height,
                content_height,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.stream.scroll_y = scroll_y.max(0.0);
                    if viewport_width > 0.0 {
                        sess.stream.viewport_width = viewport_width;
                    }
                    if viewport_height > 0.0 {
                        sess.stream.viewport_height = viewport_height;
                    }
                    if content_height > 0.0 {
                        sess.stream.content_height = content_height;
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
                        sess.downloaded_media.insert(url.clone(), key);
                        if is_orig {
                            let focused_idx = sess.stream.focused_idx;
                            let focused_key = focused_idx as u64;
                            if sess
                                .stream
                                .expanded_media
                                .iter()
                                .any(|k| k.item_key == focused_key)
                            {
                                let cards = sess.project_cards(
                                    &self.settings,
                                    TimestampDisplayMode::SystemTime,
                                );
                                let matches_focused = cards
                                    .get(focused_idx)
                                    .and_then(|(_, spec)| spec.media_grid.as_ref())
                                    .is_some_and(|grid| {
                                        grid.tiles.iter().any(|t| {
                                            t.full_key.as_deref() == Some(url.as_str())
                                                || t.thumb_key == url
                                        })
                                    });
                                if matches_focused {
                                    out.scroll_intents.push(expanded_media_scroll_intent(
                                        tab_id,
                                        focused_key,
                                        true,
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            RedditMessage::ActivateMediaTile {
                tab_id,
                item_key,
                attachment_idx,
                full_url,
                is_video,
            } => {
                if is_video {
                    let _ = self.build_media_player().play_url(&full_url, self.is_sandboxed);
                } else if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let _ = sess
                        .stream
                        .set_active_attachment_at_path(vec![item_key], attachment_idx);
                    let is_expanded = sess
                        .stream
                        .toggle_attachment_expanded(item_key, None, attachment_idx);
                    if is_expanded {
                        out.tasks =
                            self.ensure_expanded_media_resident(tab_id, sess, state.media, full_url);
                    } else if let Some(k) = sess.downloaded_media.get(&full_url) {
                        state.media.notify_media_collapsed(Some(tab_id), k);
                    }
                    out.scroll_intents.push(expanded_media_scroll_intent(
                        tab_id,
                        item_key,
                        is_expanded,
                    ));
                }
            }
            RedditMessage::ToggleMediaZoom {
                tab_id,
                item_key,
                attachment_idx,
                full_url,
            } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let _ = sess
                        .stream
                        .set_active_attachment_at_path(vec![item_key], attachment_idx);
                    let _ = sess
                        .stream
                        .toggle_attachment_zoom(item_key, None, attachment_idx);
                    out.tasks =
                        self.ensure_expanded_media_resident(tab_id, sess, state.media, full_url);
                    out.scroll_intents.push(expanded_media_scroll_intent(tab_id, item_key, true));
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
            RedditMessage::ToggleListingViewMode(tab_id) => {
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && sess.route.supports_catalog_view()
                {
                    let next = sess.effective_listing_view_mode(&self.settings).toggle();
                    sess.listing_view_mode = Some(next);
                    let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    if next == scry_core::ListingViewMode::Stream && !cards.is_empty() {
                        sess.stream.clamp_focus_index(cards.len());
                    }
                    if let Some((k, _)) = cards.get(sess.stream.focused_idx) {
                        let item_key = if next == scry_core::ListingViewMode::Catalog {
                            reddit_card_stream_key(k)
                        } else {
                            sess.stream.focused_idx as u64
                        };
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                }
            }
            RedditMessage::ToggleMediaOnly(tab_id) => {
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && sess.route.supports_catalog_view()
                {
                    sess.media_only = !sess.media_only;
                    let len = sess.visible_submission_indices(&self.settings).len();
                    sess.stream.clamp_focus_index(len);
                }
            }
            RedditMessage::SetDefaultListingViewMode(mode) => {
                self.settings.default_listing_view_mode = mode;
                out.save_settings = true;
            }
            RedditMessage::CardLayoutSettings(action) => {
                scry_plugin_sdk::apply_plugin_card_layout_policy(
                    &mut self.settings.card_layout_override,
                    self.global_card_layout,
                    &mut self.max_card_width_draft,
                    action,
                    &mut out,
                );
                self.settings
                    .sync_effective_card_layout(self.global_card_layout);
            }
            RedditMessage::OpenSubmissionThread {
                tab_id,
                route,
                background,
            } => {
                let title = route.default_title();
                let nav = if background {
                    NavAction::OpenBackground { title, route }
                } else {
                    NavAction::OpenNew { title, route }
                };
                out.nav_actions.push((Some(tab_id), nav));
            }
            RedditMessage::SaveMedia {
                tab_id,
                url,
                suggested_name,
                save_as,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let is_manifest = crate::model::submission::is_streaming_video_manifest_url(&url);
                let mut safe_name = sanitize_saved_media_filename(&suggested_name);
                if is_manifest {
                    let lower = safe_name.to_ascii_lowercase();
                    if let Some(stem) = lower
                        .strip_suffix(".mpd")
                        .or_else(|| lower.strip_suffix(".m3u8"))
                    {
                        safe_name = format!("{}.mp4", &safe_name[..stem.len()]);
                    }
                }
                let cached_key = if is_manifest {
                    None
                } else {
                    state
                        .tab(tab_id)
                        .and_then(|sess| sess.media_key_for_url(&url))
                };
                let disk_candidates = if is_priv || is_manifest {
                    Vec::new()
                } else {
                    vec![
                        self.store().media_path_for_url(&url),
                        self.store().rolling_media_path_for_url(&url),
                    ]
                };
                let client = self.client.clone();
                let ua = self.effective_user_agent();
                let yt_dlp_cmd = self.yt_dlp_command.clone();
                let data_dir = self.effective_data_dir();
                let sandboxed = self.is_sandboxed;
                let remote_fetcher = Some(MediaBytesFetcher::new(move || {
                    let client = client.clone();
                    let url = url.clone();
                    let ua = ua.clone();
                    let yt_dlp_cmd = yt_dlp_cmd.clone();
                    let data_dir = data_dir.clone();
                    async move {
                        if is_manifest {
                            let proxy_policy = client.proxy_policy();
                            let dl = tokio::task::spawn_blocking(move || {
                                scry_plugin_sdk::download_with_yt_dlp_blocking_with_proxy(
                                    &yt_dlp_cmd,
                                    &url,
                                    None,
                                    None,
                                    Some(&ua),
                                    Some(&data_dir),
                                    is_priv,
                                    sandboxed,
                                    &proxy_policy,
                                )
                            })
                            .await
                            .map_err(|e| format!("yt-dlp task join error: {e}"))?;
                            dl.map(|m| m.bytes).ok_or_else(|| {
                                "Failed to download and mux streaming video via yt-dlp".to_string()
                            })
                        } else {
                            client
                                .fetch_media_bytes(&url, &ua)
                                .await
                                .map_err(|e| e.to_string())
                        }
                    }
                }));
                out.saved_media_exports.push(SavedMediaExportRequest {
                    tab_id: Some(tab_id),
                    cached_key,
                    fallback_key: None,
                    disk_candidates,
                    remote_fetcher,
                    suggested_filename: safe_name,
                    save_as,
                    from_lightbox: false,
                });
            }
            RedditMessage::AuthRecoveryAction { tab_id, action } => {
                let is_priv = state.is_tab_private(tab_id);
                let browser_url = state
                    .tab(tab_id)
                    .and_then(|s| s.auth_recovery.as_ref().map(|r| r.browser_url.clone()))
                    .or_else(|| state.route(tab_id).map(|r| r.canonical_url()))
                    .unwrap_or_else(|| "https://www.reddit.com/".to_string());
                if let scry_plugin_sdk::AuthRecoveryActionEffect::EmitRequest(req) =
                    scry_plugin_sdk::classify_auth_recovery_action(
                        Some(tab_id),
                        None,
                        is_priv,
                        "reddit.com",
                        browser_url,
                        action,
                        Vec::new(),
                        false,
                    )
                {
                    out.auth_recovery_requests.push(req);
                }
            }
            RedditMessage::OpenInExternalPlayer(url) => {
                if let Err(e) = self.build_media_player().play_url(&url, self.is_sandboxed) {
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
                let media_ref = state.media.shallow_static_clone();
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.load_gen = sess.load_gen.wrapping_add(1);
                sess.loading = false;
                sess.loading_more = false;
                let listing_ok = result.is_ok();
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
                            if existing.after.is_none() {
                                let card_len = sess
                                    .project_cards(&self.settings, TimestampDisplayMode::SystemTime)
                                    .len();
                                if card_len > 0 {
                                    sess.stream.clamp_focus_index(card_len);
                                } else {
                                    sess.stream.focused_idx = 0;
                                }
                            }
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
                        Self::prune_evicted_downloaded_media(sess, &media_ref);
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
                if listing_ok && let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_priv, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            RedditMessage::ThreadFetched {
                tab_id,
                route: _,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let media_ref = state.media.shallow_static_clone();
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.load_gen = sess.load_gen.wrapping_add(1);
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
                            self.seed_persisted_media_urls(is_priv, sess, &tree);
                            self.store()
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
                        Self::prune_evicted_downloaded_media(sess, &media_ref);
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
                if let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_priv, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            RedditMessage::MoreCommentsFetched {
                tab_id,
                stub_id,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let media_ref = state.media.shallow_static_clone();
                let more_ok = result.is_ok();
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
                                    self.seed_persisted_media_urls(is_priv, sess, &tree_clone);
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
                            Self::prune_evicted_downloaded_media(sess, &media_ref);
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
                if more_ok && let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_priv, sess);
                    Self::push_task(&mut out.tasks, task);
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
            RedditMessage::ArchiveSettings(action) => {
                scry_plugin_sdk::apply_plugin_archive_policy(
                    &mut self.settings.archive_override,
                    &mut self.archive_drafts,
                    self.global_archive,
                    action,
                    &mut out,
                );
            }
            RedditMessage::PruneRollingCache => {
                let effective = self.effective_archive();
                let now = chrono::Utc::now().timestamp();
                out.tasks = self.spawn_prune_rolling_cache(effective, now);
            }
            RedditMessage::StoreStatsLoaded { stats_gen, stats } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                // Prune any disk media keys removed by delete_thread / rolling cache prune and
                // invalidate them in `MediaStore` so open tabs never stay stuck on `Loading...`.
                let media_ref = state.media.shallow_static_clone();
                let active_tab = state.active_tab;
                let mut dead_keys = Vec::new();
                let mut rehydrate_tasks = Vec::new();
                for (tid, sess) in state.tabs.iter_live_mut() {
                    let before_len = sess.downloaded_media.len();
                    sess.downloaded_media.retain(|_, key| {
                        let alive = match key {
                            MediaKey::Disk(p) => p.is_file(),
                            MediaKey::Ephemeral(_) => true,
                        };
                        if !alive {
                            dead_keys.push(key.clone());
                        }
                        alive
                    });
                    if sess.downloaded_media.len() < before_len && active_tab == Some(tid) {
                        let thumb_urls = Self::collect_thumb_urls_for_session(sess);
                        rehydrate_tasks.push(self.spawn_media_downloads(tid, sess, thumb_urls, false));
                    }
                }
                for dk in dead_keys {
                    media_ref.invalidate_key(dk);
                }
                if !rehydrate_tasks.is_empty() {
                    out.tasks = PluginTask::batch(rehydrate_tasks);
                }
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
            RedditMessage::ToggleSelectedOnly(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    if !sess.stream.is_selected_only() && sess.stream.selected_count() == 0 {
                        // No-op when nothing is selected.
                    } else {
                        let _ = sess.stream.toggle_selected_only();
                        sess.stream.focused_idx = 0;
                        sess.stream.scroll_y = 0.0;
                    }
                }
            }
            RedditMessage::ClearSelection(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let _ = sess.stream.clear_selection();
                }
            }
            RedditMessage::ScreenshotSelected(tab_id) => {
                out.stream_screenshot_intents
                    .push(StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::SelectedOrFocused,
                    });
            }
        }
        if !self.pending_open_tab_focus.is_empty() {
            self.pending_open_tab_focus
                .retain(|&tid, _| state.route(tid).is_some());
            let pending: Vec<(TabId, u64)> = self
                .pending_open_tab_focus
                .iter()
                .map(|(&tid, &key)| (tid, key))
                .collect();
            for (tid, item_key) in pending {
                if let Some(sess) = state.tab_mut(tid)
                    && let Some(intent) =
                        try_focus_reddit_session_item(tid, sess, item_key, &self.settings)
                {
                    self.pending_open_tab_focus.remove(&tid);
                    out.scroll_intents.push(intent);
                }
            }
        }
        out
    }

    fn tab_scroll_restore(
        &self,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
    ) -> Option<(scry_plugin_sdk::StreamScrollerKind, f32)> {
        let sess = state.tab(tab_id)?;
        let scroller = if state
            .topology
            .route(tab_id)
            .is_some_and(RedditRoute::supports_catalog_view)
            && sess.effective_listing_view_mode(&self.settings)
                == scry_core::ListingViewMode::Catalog
        {
            scry_plugin_sdk::StreamScrollerKind::Catalog
        } else {
            scry_plugin_sdk::StreamScrollerKind::Primary
        };
        Some((scroller, sess.stream.scroll_y.max(0.0)))
    }

    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)> {
        let eff = self
            .settings
            .card_layout_override
            .resolve(self.global_card_layout);
        Some((eff.card_width_mode, eff.max_card_width as f32))
    }

    fn tab_refresh_wave(
        &self,
        tab_id: TabId,
        snapshot: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> scry_core::RefreshWave {
        snapshot
            .tabs
            .get(tab_id)
            .map_or_else(scry_core::RefreshWave::default, |s| {
                scry_core::RefreshWave::from_active(s.loading)
            })
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut out = PluginOutcome::none();
        match event {
            PluginEvent::WindowResized {
                content_width,
                content_height,
                ..
            } => {
                if content_width.is_finite()
                    && content_width > 0.0
                    && content_height.is_finite()
                    && content_height > 0.0
                {
                    self.last_content_size = Some((content_width, content_height));
                }
                for (_, tab) in state.tabs.iter_live_mut() {
                    tab.stream.set_viewport_size(content_width, content_height);
                }
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => {
                if let Some((cw, ch)) = self.last_content_size {
                    let sess = state.tab_or_default(tab_id, is_private);
                    sess.stream.set_viewport_size(cw, ch);
                }
                let already_loaded = state.tab(tab_id).is_some_and(|s| {
                    s.route == route && (s.listing.is_some() || s.thread.is_some() || s.loading)
                });
                if !already_loaded {
                    if let Some(task) =
                        self.load_route_for_tab(tab_id, &route, &mut state, is_private, false)
                    {
                        out.tasks = task;
                    }
                } else {
                    out.tasks = self.rehydrate_tab_if_ready(tab_id, &mut state, is_private);
                    if let Some(sess) = state.tab(tab_id) {
                        let task =
                            self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                        Self::push_task(&mut out.tasks, task);
                    }
                }
            }
            PluginEvent::TabRestored {
                tab_id, is_private, ..
            } => {
                out.tasks = self.rehydrate_tab_if_ready(tab_id, &mut state, is_private);
                if let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            PluginEvent::AllPrivateClosed => {
                self.cookies.clear_private_overlay();
                self.private_subreddit_info_cache.clear();
                self.private_subreddit_info_gen = self.private_subreddit_info_gen.wrapping_add(1);
                self.link_embeds.on_all_private_closed();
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
                self.client.set_sandboxed(ctx.is_sandboxed);
                self.on_proxy_policy_changed(&ctx.proxy_policy);
                self.link_embeds.sync_profile_paths(ctx.embed_cache_dir);
                out.tasks = self.spawn_refresh_store_stats();
            }
            PluginEvent::AuthRecoveryResolved(res) => {
                let mut retry_tid: Option<(TabId, bool)> = None;
                let _ = scry_plugin_sdk::apply_auth_recovery_resolved(
                    &res,
                    state.tabs,
                    |tid| state.topology.is_tab_private(tid),
                    false,
                    |s| &mut s.auth_recovery,
                    |tid, is_priv, _| {
                        retry_tid = Some((tid, is_priv));
                    },
                );
                if let Some((tab_id, is_priv)) = retry_tid
                    && let Some(route) = state.route(tab_id).cloned()
                    && let Some(task) =
                        self.load_route_for_tab(tab_id, &route, &mut state, is_priv, true)
                {
                    out.tasks = task;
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
                return self.handle_keybind_action(ctx, state, &action_id, None);
            }
            PluginEvent::CountedKeybindAction { action_id, count } => {
                return self.handle_keybind_action(ctx, state, &action_id, Some(count));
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

    fn cli_subcommands(&self) -> &'static [scry_core::PluginCliSubcommand] {
        crate::cli::REDDIT_CLI_SUBCOMMAND_SPECS
    }

    fn claims_cli_url(&self, _ctx: &PluginContext, url: &str) -> bool {
        RedditRoute::parse(url).is_some()
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        crate::execute_reddit_cli_with_context(ctx, self.client.base_url(), subcommand, args)
    }

    fn archive_screenshot_dir(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<PathBuf> {
        if snap.is_tab_private(tab_id) {
            return None;
        }
        if let RedditRoute::Thread { submission_id, .. } = route {
            let tab_archived = snap
                .tab(tab_id)
                .is_some_and(|s| s.archive_state.is_archived);
            if tab_archived {
                return Some(self.store().thread_screenshots_dir(submission_id));
            }
            return self.store().archived_thread_screenshots_dir(submission_id);
        }
        None
    }

    fn prepare_screenshot(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        effective_theme: CustomColors,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some(sess) = state.tab(tab_id) else {
            return Err("Tab is not open or has no loaded Reddit stream".to_string());
        };
        let is_private = ctx.is_private || state.is_tab_private(tab_id);
        let route = state
            .route(tab_id)
            .cloned()
            .unwrap_or_else(|| sess.route.clone());

        let base_cards =
            sess.project_cards_unfiltered_by_selection(&self.settings, ctx.timestamp_display_mode);
        let visible_cards =
            sess.project_cards(&self.settings, ctx.timestamp_display_mode);

        let mut captured_cards: Vec<(String, RedditCardSpec)> = match scope {
            ScreenshotCaptureScope::SelectedOrFocused => {
                if sess.stream.selected_count() > 0 {
                    base_cards
                        .into_iter()
                        .filter(|(k, _)| {
                            !k.starts_with("more:")
                                && sess.stream.is_card_selected(reddit_card_stream_key(k))
                        })
                        .collect()
                } else {
                    visible_cards
                        .get(sess.stream.focused_idx)
                        .cloned()
                        .filter(|(k, _)| !k.starts_with("more:"))
                        .into_iter()
                        .collect()
                }
            }
            ScreenshotCaptureScope::FullStream => visible_cards
                .into_iter()
                .filter(|(k, _)| !k.starts_with("more:"))
                .collect(),
        };

        if captured_cards.is_empty() {
            return Err("No Reddit posts or comments available to screenshot on this tab".to_string());
        }

        // Suppress transient focus/selection styling on captured cards; flatten nesting depth
        // when capturing a single card alone so it renders flush without orphan rail indents.
        let single_card = captured_cards.len() == 1;
        for (_, spec) in &mut captured_cards {
            spec.is_focused = false;
            spec.is_selected = false;
            if single_card {
                spec.nesting_depth = 0;
            }
        }

        let tab_title = state
            .topology
            .tab_title(tab_id)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| route.default_title());

        let metadata = build_screenshot_filename_context(
            &route,
            sess,
            &self.settings,
            tab_title,
            scope,
            &captured_cards,
        );

        let archive_screenshots_dir = if !is_private
            && let RedditRoute::Thread { submission_id, .. } = &route
        {
            if sess.archive_state.is_archived {
                Some(self.store().thread_screenshots_dir(submission_id))
            } else {
                self.store().archived_thread_screenshots_dir(submission_id)
            }
        } else {
            None
        };

        let render_width = render_width_override
            .map(|w| (w as f32).clamp(240.0, 4096.0))
            .unwrap_or_else(|| {
                if sess.stream.viewport_width >= 240.0 {
                    sess.stream.viewport_width.clamp(240.0, 4096.0)
                } else {
                    960.0
                }
            });
        let render_height = if sess.stream.viewport_height >= 240.0 {
            sess.stream.viewport_height.clamp(240.0, 4096.0)
        } else {
            720.0
        };

        let mut tab_state = sess.clone();
        tab_state.stream.sub_focus = None;
        tab_state.stream.viewport_width = render_width;
        tab_state.stream.viewport_height = render_height;

        let crop_to_content_width = self.settings.card_width_mode != CardWidthMode::Expand
            && render_width_override.is_none();

        let job = RedditScreenshotJob {
            tab_id,
            tab_state,
            captured_cards,
            settings: self.settings.clone(),
            is_private,
            render_width,
            render_height,
            font_scale: ctx.effective_post_font_scale(),
            crop_to_content_width,
            effective_theme,
        };

        let mut std_job = job.to_standard_screenshot_job();
        self.link_embeds.apply_to_screenshot_cards(
            "reddit",
            tab_id,
            is_private,
            &mut std_job.cards,
            state.media,
        );
        Ok(PreparedStreamScreenshot {
            plugin_id: REDDIT_PLUGIN_ID.to_string(),
            tab_id,
            is_private,
            metadata,
            preformatted_filename: None,
            archive_screenshots_dir,
            payload: Box::new(std_job),
        })
    }

    fn agent_ops(&self) -> Option<std::sync::Arc<dyn scry_plugin_sdk::PluginAgentOps>> {
        Some(std::sync::Arc::new(agent_bridge::RedditAgentOps::new(
            self.client.base_url(),
            self.settings.clone(),
        )))
    }

    fn search_open_tab(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
        matcher: &scry_plugin_sdk::CompiledTextMatcher,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_plugin_sdk::OpenTabMatch> {
        let mut out = Vec::new();
        if let Some(sess) = snap.tab(tab_id) {
            if let Some(ref tree) = sess.thread {
                match_reddit_thread_for_open_tab(tree, 0, matcher, &mut out);
                return out;
            }
            if let Some(ref page) = sess.listing {
                for sub in &page.submissions {
                    let key = reddit_card_stream_key(&format!("sub:{}", sub.id));
                    let author = format!("u/{}", sub.author);
                    if let Some(m) = matcher.first_match_range(&sub.title) {
                        out.push(scry_plugin_sdk::OpenTabMatch {
                            item_key: key,
                            author,
                            snippet: scry_core::build_search_snippet(&sub.title, Some(m.0), 140),
                            score: 110,
                        });
                    } else if let Some(m) = matcher.first_match_range(&sub.selftext) {
                        out.push(scry_plugin_sdk::OpenTabMatch {
                            item_key: key,
                            author,
                            snippet: scry_core::build_search_snippet(&sub.selftext, Some(m.0), 140),
                            score: 95,
                        });
                    } else if matcher.first_match_range(&sub.author).is_some()
                        || matcher.first_match_range(&author).is_some()
                    {
                        out.push(scry_plugin_sdk::OpenTabMatch {
                            item_key: key,
                            author,
                            snippet: scry_core::build_search_snippet(&sub.title, None, 140),
                            score: 85,
                        });
                    }
                }
                return out;
            }
        }
        out
    }

    fn spawn_cold_open_tab_search_task(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
        query: String,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<
        std::pin::Pin<
            Box<dyn std::future::Future<Output = Vec<scry_plugin_sdk::OpenTabMatch>> + Send>,
        >,
    > {
        if is_private {
            return None;
        }
        if let Some(sess) = snap.tab(tab_id)
            && (sess.thread.is_some() || sess.listing.is_some())
        {
            return None;
        }
        let RedditRoute::Thread { submission_id, .. } = route else {
            return None;
        };
        let store = self.store().clone();
        let submission_id = submission_id.clone();
        Some(Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let Ok(Some(rec)) = store.load_thread(&submission_id) else {
                    return Vec::new();
                };
                let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(&query);
                let mut out = Vec::new();
                match_reddit_thread_for_open_tab(&rec.tree, -5, &matcher, &mut out);
                out
            })
            .await
            .unwrap_or_default()
        }))
    }

    fn focus_item_in_tab(
        &mut self,
        tab_id: TabId,
        item_key: u64,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if let Some(sess) = state.tab_mut(tab_id)
            && let Some(intent) =
                try_focus_reddit_session_item(tab_id, sess, item_key, &self.settings)
        {
            self.pending_open_tab_focus.remove(&tab_id);
            return PluginOutcome::none().with_scroll_intent(intent);
        }
        self.pending_open_tab_focus.insert(tab_id, item_key);
        PluginOutcome::none()
    }

    fn context_sidebar_capabilities(
        &self,
        _tab_id: TabId,
        route: Option<&Self::Route>,
    ) -> scry_core::ContextSidebarCapabilities {
        scry_core::ContextSidebarCapabilities {
            info_panel: route_subreddit_for_info(route).is_some(),
            minimap_rail: !matches!(route, Some(RedditRoute::Subreddit { .. })),
        }
    }

    fn project_context_sidebar(
        &self,
        tab_id: TabId,
        route: Option<&Self::Route>,
        is_private: bool,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::ContextSidebarPanelSpec> {
        let mut panels = Vec::with_capacity(2);

        if let Some(sub) = route_subreddit_for_info(route) {
            let key = sub.to_ascii_lowercase();
            let cache = if is_private {
                &self.private_subreddit_info_cache
            } else {
                &self.subreddit_info_cache
            };
            panels.push(crate::model::build_subreddit_info_panel_spec(
                sub,
                cache.get(&key),
            ));
        }

        if !matches!(route, Some(RedditRoute::Subreddit { .. }))
            && let Some(sess) = snap.tab(tab_id)
        {
            let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
            if !cards.is_empty() {
                let total = cards.len();
                let search_q = sess.search_query.trim().to_ascii_lowercase();
                let items: Vec<scry_core::MinimapItem> = cards
                    .iter()
                    .enumerate()
                    .map(|(idx, (key, card))| {
                        let item_key = reddit_card_stream_key(key);
                        let first_text = card
                            .body_spans
                            .iter()
                            .map(|s| s.text.as_str())
                            .find(|s| !s.trim().is_empty())
                            .unwrap_or("");
                        let is_search_match = !search_q.is_empty()
                            && card
                                .body_spans
                                .iter()
                                .any(|s| s.text.to_ascii_lowercase().contains(&search_q));
                        scry_core::MinimapItem {
                            item_key,
                            has_media: card.media_grid.is_some(),
                            is_search_match,
                            is_highlight: idx == 0 && sess.thread.is_some(),
                            density: (card.nesting_depth as f32 / 6.0).clamp(0.0, 1.0),
                            tooltip: scry_core::MinimapItem::format_tooltip(idx, total, first_text),
                        }
                    })
                    .collect();
                panels.push(scry_core::ContextSidebarPanelSpec::minimap(
                    scry_core::MinimapSpec::from_stream_items(
                        items,
                        Some(sess.stream.focused_idx),
                        sess.stream.scroll_y,
                        sess.stream.viewport_height,
                        sess.stream.content_height,
                        140.0,
                        None,
                    )
                    .with_viewport_index_ratios(sess.stream.effective_viewport_index_ratios()),
                ));
            }
        }

        panels
    }

    fn on_context_sidebar_visible(
        &mut self,
        _tab_id: TabId,
        route: Option<&Self::Route>,
        is_private: bool,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let Some(sub) = route_subreddit_for_info(route) else {
            return PluginOutcome::none();
        };
        let task = self.spawn_subreddit_info_fetch(sub, is_private, false);
        PluginOutcome::none().with_task(task)
    }

    fn on_context_sidebar_action(
        &mut self,
        tab_id: TabId,
        route: Option<&Self::Route>,
        is_private: bool,
        action: &scry_core::ContextSidebarAction,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        match action {
            scry_core::ContextSidebarAction::MinimapScrubRatio(ratio) => {
                if matches!(route, Some(RedditRoute::Subreddit { .. })) {
                    return PluginOutcome::none();
                }
                let Some(sess) = state.tab_mut(tab_id) else {
                    return PluginOutcome::none();
                };
                let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                let total = cards.len();
                if total == 0 {
                    return PluginOutcome::none();
                }
                let (_, target_y) = sess.stream.scrub_minimap_ratio(*ratio, total, 140.0);
                let is_catalog = sess.thread.is_none()
                    && sess.effective_listing_view_mode(&self.settings)
                        == scry_core::ListingViewMode::Catalog;
                let scroller = if is_catalog {
                    StreamScrollerKind::Catalog
                } else {
                    StreamScrollerKind::Primary
                };
                PluginOutcome::none().with_scroll_intent(ScrollIntent {
                    tab_id,
                    scroller,
                    op: ScrollOp::ScrollToY(target_y),
                })
            }
            scry_core::ContextSidebarAction::RefreshPanel { panel_id, .. }
                if panel_id == crate::model::REDDIT_SUBREDDIT_INFO_PANEL_ID =>
            {
                let Some(sub) = route_subreddit_for_info(route) else {
                    return PluginOutcome::none();
                };
                let task = self.spawn_subreddit_info_fetch(sub, is_private, true);
                PluginOutcome::none().with_task(task)
            }
            scry_core::ContextSidebarAction::OpenLink {
                panel_id,
                target,
                background,
            } if panel_id == crate::model::REDDIT_SUBREDDIT_INFO_PANEL_ID => {
                let mut out = PluginOutcome::none();
                let trimmed = target.trim();
                let candidate = if trimmed.starts_with('/') && !trimmed.starts_with("//") {
                    format!("https://www.reddit.com{trimmed}")
                } else {
                    trimmed.to_string()
                };
                let parsed_route =
                    RedditRoute::parse(trimmed).or_else(|| RedditRoute::parse(&candidate));
                if let Some(next_route) = parsed_route {
                    let title = next_route.default_title();
                    let nav = if *background {
                        NavAction::OpenBackground {
                            route: next_route,
                            title,
                        }
                    } else {
                        NavAction::OpenNew {
                            route: next_route,
                            title,
                        }
                    };
                    if is_private {
                        out.private_nav_actions.push((Some(tab_id), nav));
                    } else {
                        out.nav_actions.push((Some(tab_id), nav));
                    }
                } else if let Ok(parsed) = url::Url::parse(&candidate)
                    && matches!(parsed.scheme(), "http" | "https")
                {
                    let mode = match (is_private, *background) {
                        (true, true) => CrossUrlMode::OpenPrivateChildBackground,
                        (true, false) => CrossUrlMode::OpenPrivateChild,
                        (false, true) => CrossUrlMode::OpenChildBackground,
                        (false, false) => CrossUrlMode::OpenChild,
                    };
                    out.cross_url_actions.push(CrossUrlRequest {
                        source_tab: Some(tab_id),
                        url: parsed.to_string(),
                        mode,
                    });
                }
                out
            }
            _ => PluginOutcome::none(),
        }
    }

    fn collect_visible_hint_targets(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        _is_private: bool,
        viewport_width: f32,
        viewport_height: f32,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::HintCandidate> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let is_private = snap.is_tab_private(tab_id);
        let page = crate::core::page_spec::project_reddit_page_spec(
            self,
            tab_id,
            route,
            sess,
            is_private,
            false,
            false,
            TimestampDisplayMode::Relative,
        );
        let plugin_id = self.id();
        page.collect_visible_hints(
            &sess.stream,
            plugin_id,
            tab_id,
            viewport_width,
            viewport_height,
            |msg, hint_id, _item_key| match msg {
                RedditMessage::OpenSubmissionThread { route: r, .. } => {
                    Some(scry_core::HintCandidate::plugin_action(
                        hint_id.clone(),
                        plugin_id,
                        tab_id,
                        hint_id,
                        Some(r.canonical_url()),
                    ))
                }
                RedditMessage::OpenLink {
                    target:
                        crate::RedditLinkTarget::ExternalUrl(u)
                        | crate::RedditLinkTarget::ExternalVideo(u),
                    ..
                } => Some(scry_core::HintCandidate::open_url(hint_id, u.clone())),
                RedditMessage::OpenLink {
                    target: crate::RedditLinkTarget::Route(r),
                    ..
                } => Some(scry_core::HintCandidate::open_url(
                    hint_id,
                    r.canonical_url(),
                )),
                RedditMessage::OpenLink {
                    target: crate::RedditLinkTarget::JumpToComment(cid),
                    ..
                } => Some(scry_core::HintCandidate::plugin_action(
                    hint_id,
                    plugin_id,
                    tab_id,
                    format!("jump:{cid}"),
                    None,
                )),
                RedditMessage::LinkEmbedAction { action, .. } => {
                    Some(scry_core::HintCandidate::plugin_action(
                        hint_id,
                        plugin_id,
                        tab_id,
                        scry_plugin_sdk::encode_link_embed_hint_payload(action),
                        None,
                    ))
                }
                _ => None,
            },
        )
    }

    fn activate_hint_target(
        &mut self,
        tab_id: TabId,
        _route: &Self::Route,
        is_private: bool,
        target_id: &str,
        kind: scry_core::HintActivationKind,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let update_ctx = scry_plugin_sdk::PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private,
            current_window: None,
            window_size: scry_core::Size2D::new(1200.0, 800.0),
            modifiers: scry_core::KeyModifiers::default(),
            ..Default::default()
        };
        if target_id == "cat:load_more" {
            return self.update(update_ctx, state, RedditMessage::LoadMoreListing(tab_id));
        }
        if let Some(action) = scry_plugin_sdk::decode_link_embed_hint_action(target_id, kind) {
            return self.update(
                update_ctx,
                state,
                RedditMessage::LinkEmbedAction { tab_id, action },
            );
        }
        if let Some(key_str) = target_id.strip_prefix("cat:")
            && let Ok(item_key) = key_str.parse::<u64>()
            && let Some(sess) = state.tab(tab_id)
        {
            let empty_matches = HashSet::new();
            let projected = sess.project_catalog_tiles(
                &self.settings,
                TimestampDisplayMode::Relative,
                &empty_matches,
            );
            if let Some((target_route, _)) =
                projected.into_iter().find(|(_, t)| t.item_key == item_key)
            {
                let bg = matches!(
                    kind,
                    scry_core::HintActivationKind::Secondary
                        | scry_core::HintActivationKind::Background
                );
                let title = target_route.default_title();
                let nav = if bg {
                    scry_core::NavAction::OpenBackground {
                        route: target_route,
                        title,
                    }
                } else {
                    scry_core::NavAction::FocusOrOpen {
                        route: target_route,
                        title,
                        focus: true,
                    }
                };
                return PluginOutcome::none().with_nav(Some(tab_id), nav);
            }
        }
        if let Some(cid) = target_id.strip_prefix("jump:") {
            let msg = RedditMessage::OpenLink {
                tab_id,
                target: crate::RedditLinkTarget::JumpToComment(cid.to_string()),
            };
            return self.update(update_ctx, state, msg);
        }
        PluginOutcome::none()
    }
}

fn match_reddit_thread_for_open_tab(
    tree: &crate::model::comment::RedditCommentTree,
    score_delta: i32,
    matcher: &scry_plugin_sdk::CompiledTextMatcher,
    out: &mut Vec<scry_plugin_sdk::OpenTabMatch>,
) {
    let sub = &tree.submission;
    let sub_key = reddit_card_stream_key(&format!("sub:{}", sub.id));
    let sub_author = format!("u/{}", sub.author);
    if let Some(m) = matcher.first_match_range(&sub.title) {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: sub_key,
            author: sub_author,
            snippet: scry_core::build_search_snippet(&sub.title, Some(m.0), 140),
            score: 120 + score_delta,
        });
    } else if let Some(m) = matcher.first_match_range(&sub.selftext) {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: sub_key,
            author: sub_author,
            snippet: scry_core::build_search_snippet(&sub.selftext, Some(m.0), 140),
            score: 105 + score_delta,
        });
    } else if matcher.first_match_range(&sub.author).is_some()
        || matcher.first_match_range(&sub_author).is_some()
    {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: sub_key,
            author: sub_author,
            snippet: scry_core::build_search_snippet(&sub.title, None, 140),
            score: 90 + score_delta,
        });
    }
    for entry in tree.flatten_visible(&HashSet::new()) {
        if let crate::model::comment::FlatCommentEntry::Comment { comment: c, .. } = entry {
            let c_author = format!("u/{}", c.author);
            if let Some(m) = matcher.first_match_range(&c.body) {
                out.push(scry_plugin_sdk::OpenTabMatch {
                    item_key: reddit_card_stream_key(&format!("c:{}", c.id)),
                    author: c_author,
                    snippet: scry_core::build_search_snippet(&c.body, Some(m.0), 140),
                    score: 95 + score_delta,
                });
            } else if matcher.first_match_range(&c.author).is_some()
                || matcher.first_match_range(&c_author).is_some()
            {
                out.push(scry_plugin_sdk::OpenTabMatch {
                    item_key: reddit_card_stream_key(&format!("c:{}", c.id)),
                    author: c_author,
                    snippet: scry_core::build_search_snippet(&c.body, None, 140),
                    score: 80 + score_delta,
                });
            }
        }
    }
}

fn try_focus_reddit_session_item(
    tab_id: TabId,
    sess: &mut RedditTabSession,
    item_key: u64,
    settings: &RedditSettings,
) -> Option<ScrollIntent> {
    let cards = sess.project_cards(settings, TimestampDisplayMode::SystemTime);
    let pos = cards
        .iter()
        .position(|(k, _)| reddit_card_stream_key(k) == item_key)?;
    let _ = sess.stream.set_focus(pos, None);
    let is_catalog = sess.thread.is_none()
        && sess.effective_listing_view_mode(settings) == scry_core::ListingViewMode::Catalog;
    let (scroller, align_key) = if is_catalog {
        (StreamScrollerKind::Catalog, item_key)
    } else {
        (StreamScrollerKind::Primary, pos as u64)
    };
    Some(ScrollIntent {
        tab_id,
        scroller,
        op: ScrollOp::AlignItem {
            item_key: align_key,
            sub_path: None,
            slot: ScrollSlot::Card,
            mode: ScrollAlignMode::AlignEdge { align_top: true },
        },
    })
}

fn route_subreddit_for_info(route: Option<&RedditRoute>) -> Option<&str> {
    let sub = match route? {
        RedditRoute::Subreddit { subreddit, .. } | RedditRoute::Thread { subreddit, .. } => {
            subreddit.as_str()
        }
        _ => return None,
    };
    crate::model::is_fetchable_subreddit(sub).then_some(sub)
}

impl RedditCore {
    pub(super) fn spawn_subreddit_info_fetch(
        &mut self,
        subreddit: &str,
        is_private: bool,
        force_refresh: bool,
    ) -> PluginTask<RedditMessage> {
        let sub_trimmed = subreddit.trim().to_string();
        if !crate::model::is_fetchable_subreddit(&sub_trimmed) {
            return PluginTask::none();
        }
        let sub_lower = sub_trimmed.to_ascii_lowercase();
        let private_gen = self.private_subreddit_info_gen;
        let cache = if is_private {
            &mut self.private_subreddit_info_cache
        } else {
            &mut self.subreddit_info_cache
        };
        let entry = cache.entry(sub_lower.clone()).or_default();
        if entry.is_loading || (!force_refresh && (entry.info.is_some() || entry.error.is_some())) {
            return PluginTask::none();
        }
        entry.is_loading = true;
        entry.error = None;

        let client = self.client.clone();
        let store = self.store_coord.store().clone();
        let ua = self.effective_user_agent();
        let allow_priv_cookies = self.allow_account_cookies_in_private;
        const SUBREDDIT_INFO_TTL_SECS: i64 = 24 * 60 * 60;

        PluginTask::perform(
            async move {
                let now_unix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);

                if !is_private && !force_refresh {
                    let store_read = store.clone();
                    let sub_read = sub_trimmed.clone();
                    if let Ok(Ok(Some(cached))) = tokio::task::spawn_blocking(move || {
                        store_read.load_subreddit_info(&sub_read)
                    })
                    .await
                        && now_unix.saturating_sub(cached.fetched_at_unix) < SUBREDDIT_INFO_TTL_SECS
                    {
                        return Ok(cached);
                    }
                }

                let fetched = client
                    .fetch_subreddit_info(&sub_trimmed, &ua, is_private, allow_priv_cookies)
                    .await
                    .map_err(|e| e.to_string())?;

                if !is_private {
                    let store_write = store.clone();
                    let info_write = fetched.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        if let Err(e) = store_write.save_subreddit_info(&info_write) {
                            tracing::warn!(
                                target: "scry::reddit",
                                "Failed to persist subreddit info: {e}"
                            );
                        }
                    })
                    .await;
                }

                Ok(fetched)
            },
            move |result| RedditMessage::SubredditInfoLoaded {
                subreddit_lower: sub_lower,
                is_private,
                private_gen,
                result,
            },
        )
    }
}

#[cfg(test)]
mod proxy_wiring_tests {
    use super::*;
    use scry_plugin_sdk::PluginCore;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn reddit_core_on_proxy_policy_changed_updates_client_live() {
        let mut core = RedditCore::new();
        let manual = scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        core.on_proxy_policy_changed(&manual);
        assert_eq!(core.client.proxy_policy(), manual);
        core.on_proxy_policy_changed(&scry_core::ProxyPolicy::direct());
        assert_eq!(core.client.proxy_policy(), scry_core::ProxyPolicy::direct());
    }

    fn spawn_mock_subreddit_info_server(
        about_hits: Arc<AtomicUsize>,
        rules_hits: Arc<AtomicUsize>,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://{addr}");
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let (status, body) = if first_line.contains("/about/rules.json") {
                    rules_hits.fetch_add(1, Ordering::SeqCst);
                    (
                        "200 OK",
                        r#"{"rules":[{"short_name":"Be nice","description":"Follow r/rustrules","kind":"all","priority":0}]}"#,
                    )
                } else if first_line.contains("/about.json") {
                    about_hits.fetch_add(1, Ordering::SeqCst);
                    (
                        "200 OK",
                        r#"{"kind":"t5","data":{"display_name":"rust","display_name_prefixed":"r/rust","title":"Rust Lang","public_description":"See r/learnrust and u/ferris","subscribers":300000,"accounts_active":500,"created_utc":1277424000,"over18":false,"subreddit_type":"public"}}"#,
                    )
                } else {
                    ("404 Not Found", r#"{"error":404}"#)
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        (base_url, handle)
    }

    #[test]
    fn subreddit_info_loopback_fetch_sqlite_cache_hit_and_private_isolation() {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let about_hits = Arc::new(AtomicUsize::new(0));
        let rules_hits = Arc::new(AtomicUsize::new(0));
        let (base_url, _server) =
            spawn_mock_subreddit_info_server(Arc::clone(&about_hits), Arc::clone(&rules_hits));

        let sandbox = scry_core::TestSandbox::new("reddit_subreddit_info_test");
        let data_dir = sandbox.path().join("reddit");
        let mut core = RedditCore::with_base_url(base_url.clone(), data_dir.clone());
        core.client.set_sandboxed(true);

        // 1. PrivateTab fetch: fetches from loopback, ZERO disk/SQLite writes!
        let (_, priv_futs) = core.spawn_subreddit_info_fetch("rust", true, false).into_parts();
        assert_eq!(priv_futs.len(), 1);
        let priv_msg = rt.block_on(priv_futs.into_iter().next().unwrap());
        let RedditMessage::SubredditInfoLoaded {
            subreddit_lower,
            is_private,
            result,
            ..
        } = priv_msg
        else {
            panic!("expected SubredditInfoLoaded");
        };
        assert!(is_private);
        let priv_info = result.expect("private fetch ok");
        assert_eq!(priv_info.display_name_prefixed, "r/rust");
        assert_eq!(priv_info.rules.len(), 1);
        assert!(
            !data_dir.join("reddit_store.sqlite").exists(),
            "PrivateTab subreddit info fetch must NEVER create or write SQLite"
        );
        core.private_subreddit_info_cache.insert(
            subreddit_lower,
            crate::model::SubredditInfoCacheEntry {
                info: Some(priv_info),
                is_loading: false,
                error: None,
            },
        );
        assert_eq!(about_hits.load(Ordering::SeqCst), 1);

        // 2. Normal tab fetch: fetches from loopback AND persists to SQLite.
        let (_, norm_futs) = core.spawn_subreddit_info_fetch("rust", false, false).into_parts();
        assert_eq!(norm_futs.len(), 1);
        let norm_msg = rt.block_on(norm_futs.into_iter().next().unwrap());
        let RedditMessage::SubredditInfoLoaded { result, .. } = norm_msg else {
            panic!("expected SubredditInfoLoaded");
        };
        let norm_info = result.expect("normal fetch ok");
        assert_eq!(norm_info.subscribers, Some(300_000));
        assert!(data_dir.join("reddit_store.sqlite").exists());
        assert_eq!(about_hits.load(Ordering::SeqCst), 2);

        // 3. Revisit on fresh RedditCore: hits SQLite cache with ZERO network requests!
        let mut core2 = RedditCore::with_base_url(base_url, data_dir);
        let (_, cached_futs) = core2.spawn_subreddit_info_fetch("rust", false, false).into_parts();
        assert_eq!(cached_futs.len(), 1);
        let cached_msg = rt.block_on(cached_futs.into_iter().next().unwrap());
        let RedditMessage::SubredditInfoLoaded { result, .. } = cached_msg else {
            panic!("expected SubredditInfoLoaded");
        };
        let cached_info = result.expect("sqlite cache hit ok");
        assert_eq!(cached_info.display_name_prefixed, "r/rust");
        assert_eq!(cached_info.rules.len(), 1);
        assert_eq!(
            about_hits.load(Ordering::SeqCst),
            2,
            "revisit must serve from SQLite cache without hitting network"
        );

        // 4. Stale in-flight PrivateTab fetch dropped after AllPrivateClosed.
        let mut core3 = RedditCore::with_base_url(
            core.client.base_url().to_string(),
            core.default_data_dir.clone(),
        );
        let (_, in_flight) = core3
            .spawn_subreddit_info_fetch("rust", true, false)
            .into_parts();
        let stale_msg = rt.block_on(in_flight.into_iter().next().unwrap());
        // Simulate AllPrivateClosed arriving before stale_msg is applied:
        core3.private_subreddit_info_cache.clear();
        core3.private_subreddit_info_gen = core3.private_subreddit_info_gen.wrapping_add(1);
        let mut tabs = scry_core::PluginTabStore::new();
        let ws = scry_plugin_sdk::ShellWorkspace::new();
        let open_panels: Vec<scry_plugin_sdk::OpenPanelInfo> = Vec::new();
        let mut media = scry_plugin_sdk::MediaStore::new();
        let state = PluginStateRef {
            tabs: &mut tabs,
            topology: scry_plugin_sdk::PluginTopology::new(&ws, "reddit", None, &open_panels),
            media: &mut media,
        };
        let _ = core3.update(
            scry_plugin_sdk::PluginUpdateContext::default(),
            state,
            stale_msg,
        );
        assert!(
            core3.private_subreddit_info_cache.is_empty(),
            "stale in-flight private subreddit info completion must be dropped after AllPrivateClosed"
        );
    }

    #[test]
    fn subreddit_info_open_link_routing_and_scheme_filtering() {
        let mut core = RedditCore::new();
        let mut tabs = scry_core::PluginTabStore::new();
        let ws = scry_plugin_sdk::ShellWorkspace::new();
        let open_panels: Vec<scry_plugin_sdk::OpenPanelInfo> = Vec::new();
        let mut media = scry_plugin_sdk::MediaStore::new();

        let route = RedditRoute::Thread {
            subreddit: "rust".to_string(),
            submission_id: "abc123".to_string(),
            slug: None,
            comment_id: None,
            sort: None,
        };
        assert_eq!(route_subreddit_for_info(Some(&route)), Some("rust"));
        assert_eq!(
            route_subreddit_for_info(Some(&RedditRoute::Subreddit {
                subreddit: "all".to_string(),
                sort: RedditListingSort::Hot,
                time: None,
            })),
            None
        );

        let run_link = |core: &mut RedditCore,
                        tabs: &mut scry_core::PluginTabStore<RedditTabSession>,
                        media: &mut scry_plugin_sdk::MediaStore,
                        target: &str| {
            let state = PluginStateRef {
                tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&ws, "reddit", Some(1), &open_panels),
                media,
            };
            core.on_context_sidebar_action(
                1,
                Some(&route),
                false,
                &scry_core::ContextSidebarAction::OpenLink {
                    panel_id: crate::model::REDDIT_SUBREDDIT_INFO_PANEL_ID.to_string(),
                    target: target.to_string(),
                    background: false,
                },
                state,
            )
        };

        // Multi-segment thread link resolves to Thread, not invalid Subreddit.
        let out_thread = run_link(&mut core, &mut tabs, &mut media, "/r/rust/comments/xyz999/hello");
        assert_eq!(out_thread.nav_actions.len(), 1);
        assert!(matches!(
            &out_thread.nav_actions[0].1,
            NavAction::OpenNew { route: RedditRoute::Thread { subreddit, submission_id, .. }, .. }
            if subreddit == "rust" && submission_id == "xyz999"
        ));

        // Relative non-route path resolves against https://www.reddit.com.
        let out_wiki = run_link(&mut core, &mut tabs, &mut media, "/wiki/faq");
        assert_eq!(out_wiki.cross_url_actions.len(), 1);
        assert_eq!(
            out_wiki.cross_url_actions[0].url,
            "https://www.reddit.com/wiki/faq"
        );

        // External web URL passes through CrossUrlRequest.
        let out_web = run_link(&mut core, &mut tabs, &mut media, "https://doc.rust-lang.org");
        assert_eq!(out_web.cross_url_actions.len(), 1);
        assert_eq!(out_web.cross_url_actions[0].url, "https://doc.rust-lang.org/");

        // Dangerous non-http(s) schemes are ignored.
        let out_js = run_link(&mut core, &mut tabs, &mut media, "javascript:alert(1)");
        assert!(out_js.nav_actions.is_empty());
        assert!(out_js.cross_url_actions.is_empty());
    }

    #[test]
    fn reddit_subreddit_omits_minimap_while_keeping_info_panel() {
        let core = RedditCore::new();
        let sub_route = RedditRoute::parse("/r/rust").expect("subreddit route");
        let thread_route =
            RedditRoute::parse("/r/rust/comments/abc123/hello").expect("thread route");
        assert_eq!(
            core.context_sidebar_capabilities(1, Some(&sub_route)),
            scry_core::ContextSidebarCapabilities {
                info_panel: true,
                minimap_rail: false,
            },
            "Reddit subreddit route should offer Info panel only (no Minimap)"
        );
        assert_eq!(
            core.context_sidebar_capabilities(1, Some(&thread_route)),
            scry_core::ContextSidebarCapabilities {
                info_panel: true,
                minimap_rail: true,
            },
            "Reddit thread route should offer both Info panel and Minimap"
        );
    }
}
