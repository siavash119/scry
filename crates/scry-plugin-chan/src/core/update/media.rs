use std::collections::HashSet;

use scry_core::PluginTabStore;
use scry_runtime::PluginTask;

use crate::core::message::Message;
use crate::core::{ChanCore, ChanTopology, TabSession};
use crate::model::session::MediaToggleOutcome;
use crate::model::tab::{TabId, TabKind};

impl ChanCore {
    pub(crate) fn op_time_for_tab(
        &self,
        tabs: &PluginTabStore<TabSession>,
        tab_id: TabId,
        fallback_time: u64,
    ) -> u64 {
        tabs.get(tab_id)
            .and_then(|s| s.thread_data())
            .and_then(|t| t.op().map(|op| op.time))
            .filter(|&t| t > 0)
            .unwrap_or(fallback_time)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn op_time_for_post(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        board_code: &str,
        thread_no: u64,
        post: Option<&crate::model::api::Post>,
        fallback_time: u64,
    ) -> u64 {
        let clean = crate::model::repository::ChanRepository::clean_board(board_code);
        let site_id =
            self.resolve_container_post_site_id(tabs, topo, tab_id, &clean, thread_no, post);
        if let Some(state) = tabs.get(tab_id) {
            if let Some(op_item) = state.merged_posts().iter().find(|i| {
                i.site_id == site_id
                    && i.thread_no == thread_no
                    && i.post.no == thread_no
                    && i.board_code.eq_ignore_ascii_case(&clean)
            }) && op_item.post.time > 0
            {
                return op_item.post.time;
            }
            if let Some(t) = state
                .cross_threads()
                .get(&(clean.clone(), thread_no))
                .and_then(|t| t.op().map(|op| op.time))
                .filter(|&t| t > 0)
            {
                return t;
            }
        }
        if !self.is_tab_private(tabs, topo, tab_id)
            && let Some(t) = self
                .repo
                .get_public_cross_thread_for_site(&site_id, &clean, thread_no)
                .and_then(|t| t.op().map(|op| op.time))
                .filter(|&t| t > 0)
        {
            return t;
        }
        if let Some(crate::model::tab::TabKind::View(crate::model::tab::ChanRoute::Thread {
            board_code: ref b,
            thread_no: cur_t,
            ..
        })) = Self::tab_kind(topo, tab_id)
            && cur_t == thread_no
            && b.eq_ignore_ascii_case(&clean)
        {
            return self.op_time_for_tab(tabs, tab_id, fallback_time);
        }
        fallback_time
    }

    fn notify_collapsed_attachment_at_path(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: &[u64],
        attachment_idx: Option<usize>,
    ) {
        let Some(ref ms) = self.media_store else {
            return;
        };
        let Some(&post_no) = path.last() else {
            return;
        };
        let Some(state) = tabs.get(tab_id) else {
            return;
        };
        let Some((post, thread_no, board_code)) = state.post_with_context_by_no(tab_kind, post_no)
        else {
            return;
        };
        let att_idx = attachment_idx
            .unwrap_or_else(|| state.active_attachment_at_path(path, post.attachment_count()));
        let Some(att_post) = post.single_attachment_post(att_idx) else {
            return;
        };
        let scoped_repo =
            self.scoped_repo_for_post(tabs, topo, tab_id, &board_code, thread_no, Some(&att_post));
        if let Some(key) = scoped_repo.resolve_thread_media(&board_code, thread_no, &att_post) {
            ms.notify_media_collapsed(Some(tab_id), &key);
        }
    }

    pub(crate) fn sync_tab_expanded_media_residency(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
    ) {
        let Some(ref ms) = self.media_store else {
            return;
        };
        let Some(state) = tabs.get(tab_id) else {
            ms.demote_tab_expanded(tab_id);
            return;
        };
        if state.stream().expanded_media.is_empty() {
            ms.demote_tab_expanded(tab_id);
            return;
        }
        let mut expanded_keys = HashSet::new();
        for sk in &state.stream().expanded_media {
            let target_no = sk
                .sub_key
                .as_ref()
                .and_then(|p| p.last().copied())
                .unwrap_or(sk.item_key);
            let resolved = state
                .post_with_context_by_no(tab_kind, target_no)
                .or_else(|| {
                    state.archive_threads().and_then(|rows| {
                        rows.iter()
                            .find(|r| r.thread_no == target_no)
                            .map(|r| (r.to_op_post(), r.thread_no, r.board.clone()))
                    })
                });
            let Some((post, thread_no, board_code)) = resolved else {
                continue;
            };
            let Some(att_post) = post.single_attachment_post(sk.attachment_idx) else {
                continue;
            };
            let scoped_repo = self.scoped_repo_for_post(
                tabs,
                topo,
                tab_id,
                &board_code,
                thread_no,
                Some(&att_post),
            );
            if let Some(key) = scoped_repo.resolve_thread_media(&board_code, thread_no, &att_post) {
                expanded_keys.insert(key);
            }
        }
        ms.sync_tab_expanded_keys(tab_id, expanded_keys);
    }

    pub(crate) fn toggle_media_at_path(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
        require_visible_if_root: bool,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_private);
        let outcome = state.toggle_media_at_path(
            tab_kind,
            path.clone(),
            &self.compiled_filters,
            require_visible_if_root,
        );
        if matches!(outcome, MediaToggleOutcome::Collapsed) {
            self.notify_collapsed_attachment_at_path(tabs, topo, tab_id, tab_kind, &path, None);
        }
        let task = self.dispatch_media_toggle_outcome(tabs, topo, tab_id, outcome);
        self.sync_tab_expanded_media_residency(tabs, topo, tab_id, tab_kind);
        task
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn toggle_attachment_at_path(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
        attachment_idx: usize,
        require_visible_if_root: bool,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_private);
        let outcome = state.toggle_attachment_at_path(
            tab_kind,
            path.clone(),
            attachment_idx,
            &self.compiled_filters,
            require_visible_if_root,
        );
        if matches!(outcome, MediaToggleOutcome::Collapsed) {
            self.notify_collapsed_attachment_at_path(
                tabs,
                topo,
                tab_id,
                tab_kind,
                &path,
                Some(attachment_idx),
            );
        }
        let task = self.dispatch_media_toggle_outcome(tabs, topo, tab_id, outcome);
        self.sync_tab_expanded_media_residency(tabs, topo, tab_id, tab_kind);
        task
    }

    pub(crate) fn toggle_media_zoom_at_path(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
        require_visible_if_root: bool,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_private);
        let outcome = state.toggle_media_zoom_at_path(
            tab_kind,
            path,
            &self.compiled_filters,
            require_visible_if_root,
        );
        let task = self.dispatch_media_toggle_outcome(tabs, topo, tab_id, outcome);
        self.sync_tab_expanded_media_residency(tabs, topo, tab_id, tab_kind);
        task
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn toggle_attachment_zoom_at_path(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
        attachment_idx: usize,
        require_visible_if_root: bool,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_private);
        let outcome = state.toggle_attachment_zoom_at_path(
            tab_kind,
            path,
            attachment_idx,
            &self.compiled_filters,
            require_visible_if_root,
        );
        let task = self.dispatch_media_toggle_outcome(tabs, topo, tab_id, outcome);
        self.sync_tab_expanded_media_residency(tabs, topo, tab_id, tab_kind);
        task
    }

    pub(crate) fn dispatch_media_toggle_outcome(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        outcome: MediaToggleOutcome,
    ) -> PluginTask<Message> {
        match outcome {
            MediaToggleOutcome::None | MediaToggleOutcome::Collapsed => PluginTask::none(),
            MediaToggleOutcome::OpenVideo {
                post,
                thread_no,
                board_code,
            } => {
                let scoped_repo =
                    self.scoped_repo_for_post(tabs, topo, tab_id, &board_code, thread_no, Some(&post));
                let op_time = self.op_time_for_post(
                    tabs,
                    topo,
                    tab_id,
                    &board_code,
                    thread_no,
                    Some(&post),
                    post.time,
                );
                if self.is_sandboxed() {
                    PluginTask::perform(
                        async move {
                            scoped_repo
                                .download_thread_post_original(
                                    board_code,
                                    thread_no,
                                    op_time,
                                    post,
                                )
                                .await
                        },
                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                            tab_id,
                            post_no: p_no,
                            result,
                        },
                    )
                } else {
                    PluginTask::perform(
                        async move {
                            scoped_repo
                                .download_and_open_video(
                                    board_code,
                                    thread_no,
                                    op_time,
                                    post,
                                    false,
                                )
                                .await
                        },
                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                            tab_id,
                            post_no: p_no,
                            result,
                        },
                    )
                }
            }
            MediaToggleOutcome::ExpandedImage {
                post,
                thread_no,
                board_code,
            } => {
                let scoped_repo =
                    self.scoped_repo_for_post(tabs, topo, tab_id, &board_code, thread_no, Some(&post));
                let is_gif = post
                    .ext
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
                if !is_gif
                    && let Some(existing_key) =
                        scoped_repo.resolve_thread_media(&board_code, thread_no, &post)
                {
                    if let Some(ref ms) = self.media_store {
                        ms.pin_tab_expanded(tab_id, &existing_key);
                    }
                    return PluginTask::none();
                }
                let op_time = self.op_time_for_post(
                    tabs,
                    topo,
                    tab_id,
                    &board_code,
                    thread_no,
                    Some(&post),
                    post.time,
                );
                PluginTask::perform(
                    async move {
                        scoped_repo
                            .download_thread_post_original(board_code, thread_no, op_time, post)
                            .await
                    },
                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                        tab_id,
                        post_no: p_no,
                        result,
                    },
                )
            }
        }
    }
}
