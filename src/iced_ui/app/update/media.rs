use iced::Task;
use crate::iced_ui::app::message::Message;
use crate::iced_ui::app::tasks::{download_and_open_video, download_thread_post_original};
use crate::iced_ui::app::IcedApp;
use crate::model::api::post::Post;
use crate::model::tab::TabId;

impl IcedApp {
    /// Consolidated media expansion helper for images, GIFs, and videos.
    pub(crate) fn toggle_media_for_post(
        &mut self,
        tab_id: TabId,
        post: Post,
        thread_no: u64,
        board_code: String,
    ) -> Task<Message> {
        let state = self.tab_states.entry(tab_id).or_default();
        if !post.has_file() {
            return Task::none();
        }

        if post.is_video() {
            let s_dir = self.settings.storage_directory.clone();
            return Task::perform(
                download_and_open_video(s_dir, board_code, thread_no, post),
                move |(p_no, result)| Message::OriginalMediaDownloaded {
                    tab_id,
                    post_no: p_no,
                    result,
                },
            );
        }

        let path = vec![post.no];
        if state.expanded_media.contains(&path) {
            state.expanded_media.retain(|no| no != &path);
            state.pending_media_check_path = Some(path);
            Task::none()
        } else {
            state.expanded_media.push(path.clone());
            state.pending_media_check_path = Some(path);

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
