use iced::Task;

use crate::iced_ui::app::message::Message;
use crate::iced_ui::app::IcedApp;
use crate::iced_ui::components::search_bar::SearchBarMessage;

impl IcedApp {
    pub(crate) fn handle_search_message(&mut self, msg: SearchBarMessage) -> Task<Message> {
        match msg {
            SearchBarMessage::QueryChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().in_page_search_query = q;
                }
                Task::none()
            }
            SearchBarMessage::Next => self.navigate_search_match(true),
            SearchBarMessage::Prev => self.navigate_search_match(false),
            SearchBarMessage::Submit => {
                let nav_task = self.navigate_search_match(true);
                let unfocus_task = iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus());
                Task::batch(vec![nav_task, unfocus_task])
            }
            SearchBarMessage::ToggleHighlight => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.in_page_search_highlight = !state.in_page_search_highlight;
                }
                Task::none()
            }
            SearchBarMessage::Close => {
                self.is_search_open = false;
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().in_page_search_highlight = false;
                }
                Task::none()
            }
        }
    }
}
