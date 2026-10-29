use iced::Task;

use crate::iced_ui::app::message::Message;
use crate::iced_ui::app::IcedApp;
use crate::iced_ui::components::container_merged_view::ContainerMessage;

impl IcedApp {
    pub(crate) fn handle_container_message(&mut self, msg: ContainerMessage) -> Task<Message> {
        match msg {
            ContainerMessage::FilterChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().search_filter = q;
                }
                Task::none()
            }
            ContainerMessage::Refresh => {
                self.manual_refresh_active_tab()
            }
            ContainerMessage::PostFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().focused_idx = idx;
                }
                Task::none()
            }
            ContainerMessage::ToggleExpandMedia(post_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let target = self.tab_states.get(&id).and_then(|state| {
                        state.merged_posts.iter().find(|i| i.post.no == post_no)
                            .map(|i| (i.post.clone(), i.thread_no, i.board_code.clone()))
                    });
                    if let Some((post, thread_no, board_code)) = target {
                        return self.toggle_media_for_post(id, post, thread_no, board_code);
                    }
                }
                Task::none()
            }
            ContainerMessage::RequestLoadGif(path) => {
                if !self.gif_cache.contains_key(&path) {
                    return Task::perform(
                        async move { (path.clone(), crate::iced_ui::gif::GifAnimation::load_from_file(&path)) },
                        |(path, animation)| Message::GifLoaded { path, animation },
                    );
                }
                Task::none()
            }
            ContainerMessage::OpenThread { board_code, thread_no, post_no } => {
                self.open_cross_thread_tab(board_code, thread_no, Some(post_no))
            }
            ContainerMessage::Scrolled(viewport) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.scroll_y = viewport.absolute_offset().y;
                    state.viewport_y = viewport.bounds().y;
                    state.viewport_height = viewport.bounds().height;
                    state.viewport_width = viewport.bounds().width;
                    state.content_height = viewport.content_bounds().height;
                }
                Task::none()
            }
        }
    }
}
