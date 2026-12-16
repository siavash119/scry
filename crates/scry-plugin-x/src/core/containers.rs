use std::collections::{HashMap, HashSet};

use scry_core::{
    AuthRecoveryState, FeedItem, FeedMediaAttachment, FeedMediaLayout, FeedQuotedCard, MediaKey,
    TabBadge, TabId,
};
use scry_plugin_sdk::{PluginSnapshot, PluginStateRef};

use crate::core::card_spec::{
    attachment_tile_kind, format_compact_count, is_renderable_inline_orig_key,
};
use crate::model::filter::{XFilterAction, evaluate_filter_rules};
use crate::model::post::{ConversationDisplayMode, XPost, XStreamItem, XSubKey};
use crate::model::route::{HomeTimelineMode, UserProfileTab, XRoute};
use crate::model::timeline::TimelineData;

use super::{X_PLUGIN_ID, XCore, XTabSession};

impl XCore {
    pub(crate) fn rebuild_merged_container_tab(
        &self,
        container_id: TabId,
        descendants: &[(TabId, XRoute)],
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) {
        let is_priv = state.is_tab_private(container_id);
        let mut seen_ids = HashSet::new();
        let mut merged_posts: Vec<XPost> = Vec::new();
        let mut merged_thumbs: HashMap<String, MediaKey> = HashMap::new();
        let mut merged_origs: HashMap<String, MediaKey> = HashMap::new();
        let mut merged_revealed = HashSet::new();
        let mut merged_pins = HashSet::new();
        let mut child_load_states: Vec<(TabId, bool, bool)> = Vec::with_capacity(descendants.len());
        let mut first_auth_recovery: Option<AuthRecoveryState> = None;

        for (child_id, _) in descendants {
            let Some(child_tab) = state.tab(*child_id) else {
                child_load_states.push((*child_id, false, false));
                continue;
            };
            child_load_states.push((
                *child_id,
                child_tab.loading,
                child_tab.pending_background_poll,
            ));
            if first_auth_recovery.is_none() {
                first_auth_recovery = child_tab.auth_recovery.clone();
            }
            merged_thumbs.extend(
                child_tab
                    .media_thumbs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            merged_origs.extend(
                child_tab
                    .media_origs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            for key in &child_tab.stream.revealed_sensitive_media {
                merged_revealed.insert(key.clone());
                if let Some(XSubKey::NestedPost {
                    path,
                    media_tile: Some(ti),
                }) = key.sub_key
                {
                    merged_revealed.insert(scry_core::StreamItemKey::new(
                        scry_core::clamp_stream_item_key(path.leaf_id()),
                        Some(XSubKey::MediaTile(ti)),
                    ));
                }
            }
            merged_pins.extend(child_tab.pinned_post_ids.iter().copied());
            if child_tab.is_archived() {
                for p in child_tab.collect_all_posts() {
                    merged_pins.insert(p.status_id);
                }
            }

            if let Some(th) = child_tab.thread() {
                for anc in &th.ancestors {
                    if anc.status_id != 0 && seen_ids.insert(anc.status_id) {
                        merged_posts.push(anc.clone());
                    }
                }
                if let Some(ref fp) = th.focal_post
                    && fp.status_id != 0
                    && seen_ids.insert(fp.status_id)
                {
                    merged_posts.push(fp.clone());
                }
                for (rp, _) in &th.replies {
                    if rp.status_id != 0 && seen_ids.insert(rp.status_id) {
                        merged_posts.push(rp.clone());
                    }
                }
            }
            if let Some(tl) = child_tab.timeline() {
                for p in &tl.posts {
                    if p.status_id != 0 && seen_ids.insert(p.status_id) {
                        merged_posts.push(p.clone());
                    }
                }
            }
        }

        if self.merged_newest_first {
            merged_posts.sort_by(|a, b| {
                b.created_at_unix
                    .cmp(&a.created_at_unix)
                    .then_with(|| b.status_id.cmp(&a.status_id))
            });
        } else {
            merged_posts.sort_by(|a, b| {
                a.created_at_unix
                    .cmp(&b.created_at_unix)
                    .then_with(|| a.status_id.cmp(&b.status_id))
            });
        }

        let has_posts = !merged_posts.is_empty();
        let live_descendant_ids: HashSet<TabId> = descendants.iter().map(|(id, _)| *id).collect();
        let ctab = state.tab_or_default(container_id, is_priv);
        ctab.is_merged_container = true;
        ctab.container_descendants = descendants.to_vec();

        // Prune closed/removed children from pending waves so counters can never get stuck.
        let pruned_manual: Vec<TabId> = ctab
            .manual_refresh_pending_children
            .iter()
            .copied()
            .filter(|id| !live_descendant_ids.contains(id))
            .collect();
        for id in &pruned_manual {
            ctab.manual_refresh_pending_children.remove(id);
        }
        if !pruned_manual.is_empty() {
            ctab.manual_refresh.mark_settled(pruned_manual.len() as u32);
        }

        let pruned_bg: Vec<TabId> = ctab
            .background_refresh_pending_children
            .iter()
            .copied()
            .filter(|id| !live_descendant_ids.contains(id))
            .collect();
        for id in &pruned_bg {
            ctab.background_refresh_pending_children.remove(id);
        }
        if !pruned_bg.is_empty() {
            ctab.background_refresh.mark_settled(pruned_bg.len() as u32);
        }

        for (child_id, child_loading, child_is_bg) in child_load_states {
            if child_loading {
                if child_is_bg && ctab.background_refresh_pending_children.insert(child_id) {
                    ctab.background_refresh.add_started(1);
                }
            } else {
                if ctab.manual_refresh_pending_children.remove(&child_id) {
                    ctab.manual_refresh.mark_settled(1);
                }
                if ctab.background_refresh_pending_children.remove(&child_id) {
                    ctab.background_refresh.mark_settled(1);
                }
            }
        }
        if ctab.manual_refresh_pending_children.is_empty() && ctab.manual_refresh.is_active() {
            ctab.manual_refresh.clear();
        }
        if ctab.background_refresh_pending_children.is_empty()
            && ctab.background_refresh.is_active()
        {
            ctab.background_refresh.clear();
        }
        ctab.loading = ctab.manual_refresh.is_active();
        ctab.auth_recovery = if has_posts { None } else { first_auth_recovery };
        ctab.media_thumbs.extend(merged_thumbs);
        ctab.media_origs.extend(merged_origs);
        ctab.stream.revealed_sensitive_media.extend(merged_revealed);
        ctab.pinned_post_ids = merged_pins;
        ctab.set_thread(None);
        ctab.set_timeline(Some(TimelineData {
            posts: merged_posts,
            trends: Vec::new(),
            top_cursor: None,
            bottom_cursor: None,
            resolved_location_name: None,
        }));
        self.clamp_tab_focus_after_filter_change(ctab);
    }

    pub(crate) fn clamp_tab_focus_after_filter_change(&self, tab: &mut XTabSession) {
        let len = tab.projected_items_with_settings(&self.settings).len();
        if len == 0 {
            tab.stream.focused_idx = 0;
            tab.stream.sub_focus = None;
        } else if tab.stream.focused_idx >= len {
            tab.stream.focused_idx = len - 1;
            tab.stream.sub_focus = None;
        }
    }

    fn is_bucket_paused_for_background(&self, bucket: &str) -> bool {
        if !self.settings.enforce_rate_limits {
            return false;
        }
        if self.rate_limiter.should_pause_background(bucket) {
            return true;
        }
        let floor = self.rate_limiter.config().bucket_for(bucket).background_floor;
        self.rate_limiter
            .window_state(bucket)
            .and_then(|w| w.remaining)
            .is_some_and(|rem| rem <= floor)
    }

    pub fn should_skip_background_poll_for_route(&self, route: &XRoute, is_private: bool) -> bool {
        let has_session = self.cookie_store.has_authenticated_session(is_private);
        match route {
            XRoute::ConversationThread { .. } => {
                if has_session {
                    self.is_bucket_paused_for_background("TweetDetail")
                } else {
                    self.is_bucket_paused_for_background("SyndicationTweetResult")
                        || self.is_bucket_paused_for_background("AnonymousStatusSsr")
                }
            }
            XRoute::HomeTimeline {
                mode: HomeTimelineMode::Following,
            } => self.is_bucket_paused_for_background("HomeLatestTimeline"),
            XRoute::HomeTimeline {
                mode: HomeTimelineMode::ForYou,
            } => self.is_bucket_paused_for_background("HomeTimeline"),
            XRoute::Search { .. } => self.is_bucket_paused_for_background("SearchTimeline"),
            XRoute::Bookmarks => self.is_bucket_paused_for_background("Bookmarks"),
            XRoute::List { .. } => self.is_bucket_paused_for_background("ListLatestTweetsTimeline"),
            XRoute::UserProfile { tab, .. } => {
                if has_session {
                    let op = match tab {
                        UserProfileTab::Posts => "UserTweets",
                        UserProfileTab::Replies => "UserTweetsAndReplies",
                        UserProfileTab::Media => "UserMedia",
                    };
                    self.is_bucket_paused_for_background("UserByScreenName")
                        || self.is_bucket_paused_for_background(op)
                } else {
                    self.is_bucket_paused_for_background("Guest:UserByScreenName")
                        || self.is_bucket_paused_for_background("Guest:UserTweets")
                        || self.is_bucket_paused_for_background("SyndicationProfile")
                }
            }
            XRoute::Trends {
                explore_tab: None, ..
            } => {
                self.is_bucket_paused_for_background("TrendsAvailable")
                    || self.is_bucket_paused_for_background("TrendsPlace")
            }
            XRoute::Trends {
                explore_tab: Some(_),
                ..
            } => {
                self.is_bucket_paused_for_background("ExplorePage")
                    || self.is_bucket_paused_for_background("GenericTimelineById")
            }
        }
    }

    fn post_targets_logged_in_twid(&self, post: &XPost, is_private: bool, tab: &XTabSession) -> bool {
        let Some(twid) = self.cookie_store.logged_in_twid(is_private) else {
            return false;
        };
        if post.author.rest_id.trim() == twid {
            return false;
        }
        if post.in_reply_to_user_id.as_deref().map(str::trim) == Some(twid.as_str()) {
            return true;
        }
        if post
            .quoted_post
            .as_ref()
            .is_some_and(|qp| qp.author.rest_id.trim() == twid)
        {
            return true;
        }
        post.in_reply_to_status_id
            .and_then(|pid| tab.find_post(pid))
            .is_some_and(|parent| parent.author.rest_id.trim() == twid)
    }

    pub(crate) fn reconcile_loaded_posts_and_badge(
        &self,
        is_active: bool,
        is_private: bool,
        tab: &mut XTabSession,
    ) -> Option<TabBadge> {
        let all_posts = tab.collect_all_posts();
        if !tab.initial_seen_seeded {
            for p in &all_posts {
                tab.seen_status_ids.insert(p.status_id);
            }
            tab.initial_seen_seeded = true;
            tab.unread_status_ids.clear();
            tab.highlighted_status_ids.clear();
            return None;
        }
        if is_active {
            for p in &all_posts {
                tab.seen_status_ids.insert(p.status_id);
            }
            let had_unread =
                !tab.unread_status_ids.is_empty() || !tab.highlighted_status_ids.is_empty();
            tab.unread_status_ids.clear();
            tab.highlighted_status_ids.clear();
            return had_unread.then(TabBadge::default);
        }

        let mut changed = false;
        for p in &all_posts {
            if tab.seen_status_ids.insert(p.status_id) {
                tab.unread_status_ids.insert(p.status_id);
                if self.post_targets_logged_in_twid(p, is_private, tab) {
                    tab.highlighted_status_ids.insert(p.status_id);
                }
                changed = true;
            }
        }
        changed.then(|| tab.compute_badge())
    }

    pub(crate) fn tab_has_feed_items(
        &self,
        tab_id: TabId,
        snap: PluginSnapshot<'_, XRoute, XTabSession>,
    ) -> bool {
        let Some(tab) = snap.tab(tab_id) else {
            return false;
        };
        let is_post_visible = |post: &XPost| -> bool {
            if post.status_id == 0 || post.is_tombstone {
                return false;
            }
            if tab.hide_reposts() && post.reposted_by.is_some() {
                return false;
            }
            if tab.media_only() && post.media.is_empty() {
                return false;
            }
            !matches!(
                evaluate_filter_rules(&self.settings.filter_rules, post),
                Some((XFilterAction::Hide, _))
            )
        };
        if let Some(th) = tab.thread() {
            return th.ancestors.iter().any(is_post_visible)
                || th.focal_post.as_ref().is_some_and(is_post_visible)
                || th.replies.iter().any(|(p, _)| is_post_visible(p));
        }
        if let Some(tl) = tab.timeline() {
            return tl.posts.iter().any(is_post_visible);
        }
        false
    }

    pub(crate) fn build_feed_items(
        &self,
        tab_id: TabId,
        snap: PluginSnapshot<'_, XRoute, XTabSession>,
    ) -> Vec<FeedItem> {
        let Some(tab) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let source_items = if let Some(thread) = tab.thread() {
            thread.project_stream_items(ConversationDisplayMode::FlatChronological)
        } else if let Some(tl) = tab.timeline() {
            tl.project_stream_items()
        } else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in source_items {
            if let XStreamItem::Post { post, .. } = item {
                if tab.hide_reposts() && post.reposted_by.is_some() {
                    continue;
                }
                if tab.media_only() && post.media.is_empty() {
                    continue;
                }
                if matches!(
                    evaluate_filter_rules(&self.settings.filter_rules, &post),
                    Some((XFilterAction::Hide, _))
                ) {
                    continue;
                }
                let thumb = post
                    .media
                    .first()
                    .and_then(|m| tab.media_thumbs.get(&m.media_id).cloned());
                let media: Vec<FeedMediaAttachment> = post
                    .media
                    .iter()
                    .take(4)
                    .enumerate()
                    .map(|(t_idx, att)| {
                        let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                        let tk = tab.media_thumbs.get(&att.media_id).cloned();
                        let fk = tab
                            .media_origs
                            .get(&att.media_id)
                            .filter(|k| {
                                is_renderable_inline_orig_key(k)
                                    && (!k.is_ephemeral()
                                        || self
                                            .media_store
                                            .as_ref()
                                            .is_none_or(|ms| ms.has_private_bytes(k)))
                            })
                            .cloned();
                        let blurred = post.possibly_sensitive
                            && self.settings.blur_sensitive_media
                            && !tab.stream.is_sensitive_revealed(
                                post.status_id,
                                Some(&XSubKey::MediaTile(t_idx as u8)),
                            );
                        let ext_url = att
                            .video_mp4_url
                            .clone()
                            .or_else(|| att.full_urls.first().cloned())
                            .or_else(|| (!att.thumb_url.is_empty()).then(|| att.thumb_url.clone()));
                        FeedMediaAttachment {
                            thumbnail: tk,
                            full_media: fk,
                            kind: attachment_tile_kind(att),
                            thumb_dims: dims,
                            natural_dims: dims,
                            external_url: ext_url,
                            file_info: None,
                            sensitive_blurred: blurred,
                        }
                    })
                    .collect();

                let author_lbl = if post.author.verified {
                    format!("{} ✓", post.author.name)
                } else if post.author.protected {
                    format!("{} 🔒", post.author.name)
                } else {
                    post.author.name.clone()
                };
                let mut header_badges = Vec::new();
                if post.is_note_tweet {
                    header_badges.push("Long-Form".to_string());
                }
                if post.deleted {
                    header_badges.push("Deleted".to_string());
                }
                let mut sub_headers = Vec::new();
                if let Some(ref reposter) = post.reposted_by {
                    sub_headers.push(format!(
                        "🔁 Reposted by {} (@{})",
                        reposter.name, reposter.handle
                    ));
                }
                if let Some(ref r_handle) = post.in_reply_to_handle {
                    sub_headers.push(format!("↩ Replying to @{r_handle}"));
                }
                let quoted_card = post.quoted_post.as_ref().map(|qp| {
                    Box::new(FeedQuotedCard {
                        author_label: format!("{} (@{})", qp.author.name, qp.author.handle),
                        body_text: qp.text.clone(),
                        target_url: XRoute::ConversationThread {
                            status_id: qp.status_id,
                            author_hint: Some(qp.author.handle.clone()),
                        }
                        .canonical_url(),
                    })
                });
                let mut footer_badges = Vec::new();
                if post.reply_count > 0 {
                    footer_badges.push(format!("💬 {}", format_compact_count(post.reply_count)));
                }
                if post.repost_count > 0 {
                    footer_badges.push(format!("🔁 {}", format_compact_count(post.repost_count)));
                }
                if post.like_count > 0 {
                    footer_badges.push(format!("♥ {}", format_compact_count(post.like_count)));
                }
                if let Some(views) = post.view_count.filter(|&v| v > 0) {
                    footer_badges.push(format!("👁 {}", format_compact_count(views)));
                }

                out.push(FeedItem {
                    id: format!("x:{}", post.status_id),
                    plugin_id: X_PLUGIN_ID.to_string(),
                    plugin_badge: "𝕏".to_string(),
                    source_tab_id: tab_id,
                    source_label: format!("@{}", post.author.handle),
                    author: Some(author_lbl),
                    handle_or_subtitle: Some(format!("@{}", post.author.handle)),
                    title: None,
                    header_badges,
                    sub_headers,
                    body_summary: post.text.clone(),
                    timestamp_unix: post.created_at_unix,
                    timestamp_display: post.created_at_display.clone(),
                    thumbnail_path: thumb,
                    media_layout: FeedMediaLayout::PostBodyGrid,
                    media,
                    quoted_card,
                    footer_badges,
                    is_unread: tab.unread_status_ids.contains(&post.status_id),
                    is_highlighted: tab.highlighted_status_ids.contains(&post.status_id),
                    target_url: XRoute::ConversationThread {
                        status_id: post.status_id,
                        author_hint: Some(post.author.handle.clone()),
                    }
                    .canonical_url(),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{PluginTabStore, RefreshWave, TabId};
    use scry_plugin_sdk::{MediaStore, PluginStateRef, PluginTopology, ShellWorkspace};

    #[test]
    fn merged_container_refresh_waves_separate_manual_and_staggered_background_children() {
        let core = XCore::new();
        let ws = ShellWorkspace::new();
        let mut tabs = PluginTabStore::<XTabSession>::new();
        let mut media = MediaStore::new();

        let cid: TabId = 100;
        let c1: TabId = 101;
        let c2: TabId = 102;
        let c3: TabId = 103;
        let descs = vec![
            (
                c1,
                XRoute::UserProfile {
                    handle: "a".to_string(),
                    tab: UserProfileTab::Posts,
                },
            ),
            (
                c2,
                XRoute::UserProfile {
                    handle: "b".to_string(),
                    tab: UserProfileTab::Posts,
                },
            ),
            (
                c3,
                XRoute::UserProfile {
                    handle: "c".to_string(),
                    tab: UserProfileTab::Posts,
                },
            ),
        ];

        // 1. Staggered background auto-refresh: child 1 starts -> Auto (0/1), Refresh stays idle!
        {
            let t1 = tabs.entry_or_default(c1, false);
            t1.loading = true;
            t1.pending_background_poll = true;
        }
        {
            let topo = PluginTopology::new(&ws, X_PLUGIN_ID, Some(cid), &[]);
            let mut state = PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            };
            core.rebuild_merged_container_tab(cid, &descs, &mut state);
        }
        let ctab = tabs.get(cid).expect("ctab");
        assert_eq!(ctab.effective_manual_refresh_wave(), RefreshWave::default());
        assert_eq!(
            ctab.effective_background_refresh_wave().auto_button_label("🔄 Auto"),
            "🔄 Auto (0/1)"
        );

        // Child 2 starts background poll while child 1 is still running -> Auto (0/2), Refresh still idle!
        {
            let t2 = tabs.entry_or_default(c2, false);
            t2.loading = true;
            t2.pending_background_poll = true;
        }
        {
            let topo = PluginTopology::new(&ws, X_PLUGIN_ID, Some(cid), &[]);
            let mut state = PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            };
            core.rebuild_merged_container_tab(cid, &descs, &mut state);
        }
        let ctab = tabs.get(cid).expect("ctab");
        assert!(!ctab.effective_manual_refresh_wave().is_active());
        assert_eq!(
            ctab.effective_background_refresh_wave().auto_button_label("🔄 Auto"),
            "🔄 Auto (0/2)"
        );

        // Child 1 settles -> Auto (1/2); child 2 settles -> Auto idle!
        tabs.entry_or_default(c1, false).loading = false;
        {
            let topo = PluginTopology::new(&ws, X_PLUGIN_ID, Some(cid), &[]);
            let mut state = PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            };
            core.rebuild_merged_container_tab(cid, &descs, &mut state);
        }
        assert_eq!(
            tabs.get(cid)
                .unwrap()
                .effective_background_refresh_wave()
                .auto_button_label("🔄 Auto"),
            "🔄 Auto (1/2)"
        );
        tabs.entry_or_default(c2, false).loading = false;
        {
            let topo = PluginTopology::new(&ws, X_PLUGIN_ID, Some(cid), &[]);
            let mut state = PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            };
            core.rebuild_merged_container_tab(cid, &descs, &mut state);
        }
        assert!(!tabs.get(cid).unwrap().effective_background_refresh_wave().is_active());

        // 2. Manual batch across all 3 children -> 0/3 -> 1/3 -> child 3 closed mid-batch -> 2/3 -> 0/0!
        for id in [c1, c2, c3] {
            let t = tabs.entry_or_default(id, false);
            t.loading = true;
            t.pending_background_poll = false;
        }
        {
            let ct = tabs.entry_or_default(cid, false);
            ct.manual_refresh.start_batch(3);
            ct.manual_refresh_pending_children = [c1, c2, c3].into_iter().collect();
        }
        tabs.entry_or_default(c1, false).loading = false;
        {
            let topo = PluginTopology::new(&ws, X_PLUGIN_ID, Some(cid), &[]);
            let mut state = PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            };
            core.rebuild_merged_container_tab(cid, &descs, &mut state);
        }
        assert_eq!(
            tabs.get(cid)
                .unwrap()
                .effective_manual_refresh_wave()
                .refresh_button_label(),
            "⏳ 1/3"
        );
        // Close child 3 while still loading -> pruned & settled to 2/3!
        let remaining_descs = vec![descs[0].clone(), descs[1].clone()];
        {
            let topo = PluginTopology::new(&ws, X_PLUGIN_ID, Some(cid), &[]);
            let mut state = PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            };
            core.rebuild_merged_container_tab(cid, &remaining_descs, &mut state);
        }
        assert_eq!(
            tabs.get(cid)
                .unwrap()
                .effective_manual_refresh_wave()
                .refresh_button_label(),
            "⏳ 2/3"
        );
        // Settle child 2 -> back to idle "↻ Refresh"!
        tabs.entry_or_default(c2, false).loading = false;
        {
            let topo = PluginTopology::new(&ws, X_PLUGIN_ID, Some(cid), &[]);
            let mut state = PluginStateRef {
                tabs: &mut tabs,
                media: &mut media,
                topology: topo,
            };
            core.rebuild_merged_container_tab(cid, &remaining_descs, &mut state);
        }
        assert_eq!(
            tabs.get(cid)
                .unwrap()
                .effective_manual_refresh_wave()
                .refresh_button_label(),
            "↻ Refresh"
        );
    }
}
