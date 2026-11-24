use bough_core::PluginTabStore;
use bough_runtime::PluginTask;

use crate::core::message::Message;
use crate::core::tasks::{download_and_open_video, download_thread_post_original};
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

    pub(crate) fn op_time_for_thread(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        board_code: &str,
        thread_no: u64,
        fallback_time: u64,
    ) -> u64 {
        let clean = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        if let Some(t) = tabs
            .get(tab_id)
            .and_then(|s| s.cross_threads().get(&(clean.clone(), thread_no)))
            .and_then(|t| t.op().map(|op| op.time))
            .filter(|&t| t > 0)
        {
            return t;
        }
        if !self.is_tab_private(tabs, topo, tab_id)
            && let Some(t) = self
                .public_cross_threads
                .get(&(clean.clone(), thread_no))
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
            path,
            &self.compiled_filters,
            require_visible_if_root,
        );
        self.dispatch_media_toggle_outcome(tabs, topo, tab_id, outcome)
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
        self.dispatch_media_toggle_outcome(tabs, topo, tab_id, outcome)
    }

    pub(crate) fn dispatch_media_toggle_outcome(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        outcome: MediaToggleOutcome,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        match outcome {
            MediaToggleOutcome::None | MediaToggleOutcome::Collapsed => PluginTask::none(),
            MediaToggleOutcome::OpenVideo {
                post,
                thread_no,
                board_code,
            } => {
                let client = self.client.for_tab(is_private);
                let store = self
                    .archive_for_tab(tabs, topo, tab_id)
                    .filter(|s| {
                        self.settings.auto_archive
                            || s.find_thread_dir(&board_code, thread_no).is_some()
                    })
                    .cloned();
                let op_time =
                    self.op_time_for_thread(tabs, topo, tab_id, &board_code, thread_no, post.time);
                if self.is_sandboxed() {
                    PluginTask::perform(
                        download_thread_post_original(
                            client, store, board_code, thread_no, op_time, post,
                        ),
                        move |(p_no, result)| Message::OriginalMediaDownloaded {
                            tab_id,
                            post_no: p_no,
                            result,
                        },
                    )
                } else {
                    PluginTask::perform(
                        download_and_open_video(
                            client, store, board_code, thread_no, op_time, post, false,
                        ),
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
                let store_ref = self.archive_for_tab(tabs, topo, tab_id).filter(|s| {
                    self.settings.auto_archive
                        || s.find_thread_dir(&board_code, thread_no).is_some()
                });
                let is_gif = post
                    .ext
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
                if !is_gif
                    && self
                        .client
                        .resolve_thread_media(store_ref, &board_code, thread_no, &post)
                        .is_some()
                {
                    return PluginTask::none();
                }
                let client = self.client.for_tab(is_private);
                let store = store_ref.cloned();
                let op_time =
                    self.op_time_for_thread(tabs, topo, tab_id, &board_code, thread_no, post.time);
                PluginTask::perform(
                    download_thread_post_original(
                        client, store, board_code, thread_no, op_time, post,
                    ),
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
