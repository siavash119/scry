use bough_core::PluginTabStore;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::{MediaToggleOutcome, TabSession};
use crate::gui::app::tasks::{download_and_open_video, download_thread_post_original};
use crate::gui::app::{ChanPlugin, ChanTopology};
use crate::model::tab::{TabId, TabKind};

impl ChanPlugin {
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

    /// Toggles media expansion at `path` for the given tab, delegating state mutation to
    /// `TabSession::toggle_media_at_path` and returning the background download/playback task.
    pub(crate) fn toggle_media_at_path(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
        require_visible_if_root: bool,
    ) -> Task<Message> {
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

    /// Toggles `Fit ↔ 1:1` (`FullResolution`) media zoom at `path` for the given tab, delegating
    /// state mutation to `TabSession::toggle_media_zoom_at_path` and returning any needed download task.
    pub(crate) fn toggle_media_zoom_at_path(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
        require_visible_if_root: bool,
    ) -> Task<Message> {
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

    /// Converts a pure domain `MediaToggleOutcome` into its corresponding async download or video task.
    pub(crate) fn dispatch_media_toggle_outcome(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        outcome: MediaToggleOutcome,
    ) -> Task<Message> {
        match outcome {
            MediaToggleOutcome::None | MediaToggleOutcome::Collapsed => Task::none(),
            MediaToggleOutcome::OpenVideo {
                post,
                thread_no,
                board_code,
            } => {
                let client = self.client.clone();
                let store = self.archive_for_tab(tabs, topo, tab_id).cloned();
                let op_time = self.op_time_for_tab(tabs, tab_id, post.time);
                if self.is_sandboxed() {
                    Task::perform(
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
                    Task::perform(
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
                let client = self.client.clone();
                let store = self.archive_for_tab(tabs, topo, tab_id).cloned();
                let op_time = self.op_time_for_tab(tabs, tab_id, post.time);
                Task::perform(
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
