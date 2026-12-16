use scry_core::PluginTabStore;
use scry_plugin_sdk::PluginTask;

use crate::core::message::Message;
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::tab::TabId;

impl ChanCore {
    pub(crate) fn apply_search_query_changed(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        query: &str,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        tabs.entry_or_default(tab_id, is_private)
            .set_in_page_search_query(query.to_string());
    }

    pub(crate) fn apply_search_step(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        tabs.entry_or_default(tab_id, is_private)
            .set_in_page_search_query(query.to_string());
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
            .set_in_page_search_highlight(enabled);
    }

    pub(crate) fn apply_search_closed(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        tab_id: TabId,
    ) {
        if let Some(state) = tabs.get_mut(tab_id) {
            state.set_in_page_search_highlight(false);
        }
    }
}
