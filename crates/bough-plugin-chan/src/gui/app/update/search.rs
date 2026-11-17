use bough_core::PluginTabStore;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::TabSession;
use crate::gui::app::{ChanOutcome, ChanPlugin, ChanTopology};
use crate::model::tab::TabId;

impl ChanPlugin {
    pub(crate) fn apply_search_query_changed(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        query: &str,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        tabs.entry_or_default(tab_id, is_private)
            .in_page_search_query = query.to_string();
    }

    pub(crate) fn apply_search_step(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> Task<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        tabs.entry_or_default(tab_id, is_private)
            .in_page_search_query = query.to_string();
        self.navigate_search_match(tabs, topo, out, tab_id, forward)
    }

    pub(crate) fn apply_search_toggle_highlight(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        enabled: bool,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        tabs.entry_or_default(tab_id, is_private)
            .in_page_search_highlight = enabled;
    }

    pub(crate) fn apply_search_closed(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        tab_id: TabId,
    ) {
        if let Some(state) = tabs.get_mut(tab_id) {
            state.in_page_search_highlight = false;
        }
    }
}
