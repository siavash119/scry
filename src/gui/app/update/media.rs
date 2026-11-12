use iced::Task;
use crate::gui::app::message::Message;
use crate::gui::app::state::MediaToggleOutcome;
use crate::gui::app::tasks::{download_and_open_video, download_thread_post_original};
use crate::gui::app::IcedApp;
use crate::model::tab::{TabId, TabKind};

impl IcedApp {
    /// Toggles media expansion at `path` for the given tab, delegating state mutation to
    /// `TabSession::toggle_media_at_path` and returning the background download/playback task.
    pub(crate) fn toggle_media_at_path(
        &mut self,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
        require_visible_if_root: bool,
    ) -> Task<Message> {
        let state = self.tab_states.entry(tab_id).or_default();
        let outcome = state.toggle_media_at_path(
            tab_kind,
            path,
            &self.compiled_filters,
            require_visible_if_root,
        );
        self.dispatch_media_toggle_outcome(tab_id, outcome)
    }

    /// Converts a pure domain `MediaToggleOutcome` into its corresponding async download or video task.
    pub(crate) fn dispatch_media_toggle_outcome(
        &self,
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
                let s_dir = self.settings.storage_directory.clone();
                Task::perform(
                    download_and_open_video(s_dir, board_code, thread_no, post),
                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                        tab_id,
                        post_no: p_no,
                        result,
                    },
                )
            }
            MediaToggleOutcome::ExpandedImage {
                post,
                thread_no,
                board_code,
            } => {
                let s_dir = self.settings.storage_directory.clone();
                Task::perform(
                    download_thread_post_original(s_dir, board_code, thread_no, post),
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
