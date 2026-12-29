//! Toolkit-free `ContextSidebar` state, layout resolution, and action dispatch inside `ShellCore`.

use std::collections::{HashMap, HashSet};

use scry_core::{
    ContainerViewMode, ContextSidebarAction, ContextSidebarPanelSpec,
    ContextSidebarSlot, DEFAULT_CONTEXT_SIDEBAR_SPLIT_RATIO, DEFAULT_CONTEXT_SIDEBAR_WIDTH,
    MinimapItem, MinimapSpec, ShellTabKind, TabId, clamp_context_sidebar_split_ratio,
    clamp_context_sidebar_width,
};

use crate::route::{PluginRoute, SYSTEM_PLUGIN_ID};
use crate::router::RuntimeRouter;
use crate::settings_controller::SettingsPluginHost;
use crate::shell_core::{HostEffects, RuntimeWindowId, ShellCore, resolve_target_window};

struct ActiveContextTab {
    tab_id: TabId,
    kind: ShellTabKind<PluginRoute>,
    resolved_mode: Option<ContainerViewMode>,
    is_private: bool,
    merge_pid: Option<&'static str>,
    route_key: String,
}

/// Per-window ephemeral & persisted state for the right-edge `ContextSidebar`.
#[derive(Debug, Clone)]
pub struct ContextSidebarWindowState {
    pub is_open: bool,
    pub content_width: f32,
    pub split_ratio: f32,
    pub slim_rail_open: bool,
    /// Per-route-kind preferred primary content panel ID.
    pub preferred_panel_by_route: HashMap<String, String>,
    /// Optional secondary split content panel ID keyed by route kind.
    pub split_panel_by_route: HashMap<String, String>,
    /// Expanded accordion keys `(panel_id, accordion_id)`.
    pub expanded_accordions: HashSet<(String, String)>,
}

impl Default for ContextSidebarWindowState {
    fn default() -> Self {
        Self {
            is_open: false,
            content_width: DEFAULT_CONTEXT_SIDEBAR_WIDTH,
            split_ratio: DEFAULT_CONTEXT_SIDEBAR_SPLIT_RATIO,
            slim_rail_open: false,
            preferred_panel_by_route: HashMap::new(),
            split_panel_by_route: HashMap::new(),
            expanded_accordions: HashSet::new(),
        }
    }
}

/// Toolkit-free projected view model consumed identically by `scry-iced` and `scry-egui`.
#[derive(Debug, Clone, Default)]
pub struct ContextSidebarViewModel {
    pub is_open: bool,
    pub available_content_panels: Vec<ContextSidebarPanelSpec>,
    pub active_content_panel: Option<ContextSidebarPanelSpec>,
    pub split_content_panel: Option<ContextSidebarPanelSpec>,
    pub slim_rail_panel: Option<ContextSidebarPanelSpec>,
    pub slim_rail_open: bool,
    pub content_width: f32,
    pub split_ratio: f32,
    pub expanded_accordions: HashSet<(String, String)>,
}

impl ContextSidebarViewModel {
    /// Returns `true` when the active tab offers at least one `ContextSidebar` panel.
    pub fn has_any_panels(&self) -> bool {
        !self.available_content_panels.is_empty() || self.slim_rail_panel.is_some()
    }

    /// Returns `true` when `ContextSidebar` (Info pane and/or Minimap rail) should occupy
    /// layout space on the right edge.
    pub fn is_visible(&self) -> bool {
        self.show_content_pane() || self.show_slim_rail()
    }

    /// Returns `true` when the resizable Info / Content pane should be rendered.
    pub fn show_content_pane(&self) -> bool {
        self.is_open && self.active_content_panel.is_some()
    }

    /// Returns `true` when the slim rail (`~52px`, e.g. `ThreadMinimap`) should be rendered
    /// (controlled independently from the Info / Content pane).
    pub fn show_slim_rail(&self) -> bool {
        self.slim_rail_open && self.slim_rail_panel.is_some()
    }

    /// Total logical width occupied by `ContextSidebar` when visible.
    pub fn total_width(&self) -> f32 {
        if !self.is_visible() {
            return 0.0;
        }
        let mut w = 0.0;
        if self.show_content_pane() {
            w += self.content_width;
        }
        if self.show_slim_rail() {
            w += scry_core::CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH;
        }
        w
    }
}

fn route_kind_key(kind: &ShellTabKind<PluginRoute>, resolved_container_mode: Option<ContainerViewMode>) -> String {
    match kind {
        ShellTabKind::View(route) => format!("{}:{}", route.plugin_id, route.display_type),
        ShellTabKind::Container => match resolved_container_mode {
            Some(ContainerViewMode::PluginMerged) => "container:plugin_merged".to_string(),
            Some(ContainerViewMode::UnifiedFeed) => "container:unified_feed".to_string(),
            _ => "container:overview".to_string(),
        },
        ShellTabKind::Blank => "blank".to_string(),
    }
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    fn ensure_context_sidebar_state(&mut self, wid: RuntimeWindowId) -> &mut ContextSidebarWindowState {
        let s = self.settings.shell_settings();
        let default_open = s.context_sidebar_open;
        let default_w = clamp_context_sidebar_width(s.context_sidebar_width);
        let default_split = clamp_context_sidebar_split_ratio(s.context_sidebar_split_ratio);
        let default_slim = s.context_sidebar_slim_rail_open;
        let default_prefs = s.context_sidebar_panel_prefs.clone();
        self.context_sidebars
            .entry(wid)
            .or_insert_with(|| ContextSidebarWindowState {
                is_open: default_open,
                content_width: default_w,
                split_ratio: default_split,
                slim_rail_open: default_slim,
                preferred_panel_by_route: default_prefs,
                split_panel_by_route: HashMap::new(),
                expanded_accordions: HashSet::new(),
            })
    }

    pub fn is_context_sidebar_open(&self, wid: RuntimeWindowId) -> bool {
        self.context_sidebars
            .get(&wid)
            .map(|s| s.is_open)
            .unwrap_or_else(|| self.settings.shell_settings().context_sidebar_open)
    }

    pub fn is_minimap_open(&self, wid: RuntimeWindowId) -> bool {
        self.context_sidebars
            .get(&wid)
            .map(|s| s.slim_rail_open)
            .unwrap_or_else(|| self.settings.shell_settings().context_sidebar_slim_rail_open)
    }

    /// Cheap `O(1)` capability query returning `(has_info_panel, has_minimap_rail)` for the
    /// active tab in `wid` without running full per-item `MinimapSpec` projection.
    pub fn active_tab_context_capabilities(&self, wid: RuntimeWindowId) -> (bool, bool) {
        let Some(window) = self.workspace.window(wid) else {
            return (false, false);
        };
        let tree = window.tab_tree();
        let Some(tab_id) = tree.active_tab_id else {
            return (false, false);
        };
        let Some(node) = tree.nodes.get(&tab_id) else {
            return (false, false);
        };
        match &node.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID {
                    (false, false)
                } else {
                    self.router
                        .as_ref()
                        .context_sidebar_capabilities(tab_id, &route.plugin_id, Some(route))
                }
            }
            ShellTabKind::Container => match self.resolved_container_view_mode(tree, tab_id) {
                Some(ContainerViewMode::PluginMerged) => {
                    if let Some((pid, _)) = self.homogeneous_container_plugin(tree, tab_id) {
                        self.router
                            .as_ref()
                            .context_sidebar_capabilities(tab_id, pid, None)
                    } else {
                        (false, false)
                    }
                }
                Some(ContainerViewMode::UnifiedFeed) => (false, true),
                _ => (false, false),
            },
            ShellTabKind::Blank => (false, false),
        }
    }

    /// Cheap `O(1)` check for whether the active tab in `wid` can offer any `ContextSidebar`
    /// panel (Info pane or Minimap rail).
    pub fn has_context_sidebar_panels(&self, wid: RuntimeWindowId) -> bool {
        let (has_info, has_minimap) = self.active_tab_context_capabilities(wid);
        has_info || has_minimap
    }

    /// Projects the active tab's `ContextSidebar` panels into a toolkit-free
    /// [`ContextSidebarViewModel`] for `wid`.
    pub fn project_context_sidebar(&self, wid: RuntimeWindowId) -> ContextSidebarViewModel {
        let s = self.settings.shell_settings();
        let win_state = self.context_sidebars.get(&wid);
        let is_open = win_state
            .map(|st| st.is_open)
            .unwrap_or(s.context_sidebar_open);
        let content_width = win_state
            .map(|st| st.content_width)
            .unwrap_or_else(|| clamp_context_sidebar_width(s.context_sidebar_width));
        let split_ratio = win_state
            .map(|st| st.split_ratio)
            .unwrap_or_else(|| clamp_context_sidebar_split_ratio(s.context_sidebar_split_ratio));
        let slim_rail_open = win_state
            .map(|st| st.slim_rail_open)
            .unwrap_or(s.context_sidebar_slim_rail_open);
        if !is_open && !slim_rail_open {
            return ContextSidebarViewModel {
                is_open: false,
                content_width,
                split_ratio,
                slim_rail_open: false,
                ..ContextSidebarViewModel::default()
            };
        }
        let expanded_accordions = win_state
            .map(|st| st.expanded_accordions.clone())
            .unwrap_or_default();

        let Some(window) = self.workspace.window(wid) else {
            return ContextSidebarViewModel::default();
        };
        let tree = window.tab_tree();
        let Some(tab_id) = tree.active_tab_id else {
            return ContextSidebarViewModel::default();
        };
        let Some(node) = tree.nodes.get(&tab_id) else {
            return ContextSidebarViewModel::default();
        };
        let is_private = tree.is_private_window || node.is_private;
        let resolved_container_mode = if node.is_container() {
            self.resolved_container_view_mode(tree, tab_id)
        } else {
            None
        };
        let rkey = route_kind_key(&node.kind, resolved_container_mode);

        let raw_panels = self.collect_active_tab_context_panels(wid, tab_id, &node.kind, resolved_container_mode, is_private);
        let mut content_panels = Vec::new();
        let mut slim_rail_panel = None;
        for panel in raw_panels {
            match panel.slot {
                ContextSidebarSlot::SlimRail => {
                    if slim_rail_panel.is_none() {
                        slim_rail_panel = Some(panel);
                    }
                }
                ContextSidebarSlot::Content => content_panels.push(panel),
            }
        }

        let pref_id = win_state
            .and_then(|st| st.preferred_panel_by_route.get(&rkey))
            .or_else(|| s.context_sidebar_panel_prefs.get(&rkey));
        let active_content_panel = pref_id
            .and_then(|pid| content_panels.iter().find(|p| &p.id == pid).cloned())
            .or_else(|| content_panels.first().cloned());

        let split_id = win_state.and_then(|st| st.split_panel_by_route.get(&rkey));
        let split_content_panel = split_id.and_then(|sid| {
            if active_content_panel.as_ref().is_some_and(|a| &a.id == sid) {
                return None;
            }
            content_panels.iter().find(|p| &p.id == sid).cloned()
        });

        ContextSidebarViewModel {
            is_open,
            available_content_panels: content_panels,
            active_content_panel,
            split_content_panel,
            slim_rail_panel,
            slim_rail_open,
            content_width,
            split_ratio,
            expanded_accordions,
        }
    }

    fn collect_active_tab_context_panels(
        &self,
        wid: RuntimeWindowId,
        tab_id: TabId,
        kind: &ShellTabKind<PluginRoute>,
        resolved_container_mode: Option<ContainerViewMode>,
        is_private: bool,
    ) -> Vec<ContextSidebarPanelSpec> {
        match kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID {
                    return Vec::new();
                }
                self.router.as_ref().project_context_sidebar(
                    &self.workspace,
                    tab_id,
                    &route.plugin_id,
                    Some(route),
                    is_private,
                    &self.media,
                )
            }
            ShellTabKind::Container => match resolved_container_mode {
                Some(ContainerViewMode::PluginMerged) => {
                    let Some(window) = self.workspace.window(wid) else {
                        return Vec::new();
                    };
                    let Some((pid, _)) = self.homogeneous_container_plugin(window.tab_tree(), tab_id)
                    else {
                        return Vec::new();
                    };
                    self.router.as_ref().project_context_sidebar(
                        &self.workspace,
                        tab_id,
                        pid,
                        None,
                        is_private,
                        &self.media,
                    )
                }
                Some(ContainerViewMode::UnifiedFeed) => {
                    self.project_unified_feed_minimap(wid, tab_id)
                        .into_iter()
                        .collect()
                }
                _ => Vec::new(),
            },
            ShellTabKind::Blank => Vec::new(),
        }
    }

    fn resolve_active_context_tab(&self, wid: RuntimeWindowId) -> Option<ActiveContextTab> {
        let w = self.workspace.window(wid)?;
        let tree = w.tab_tree();
        let tab_id = tree.active_tab_id?;
        let node = tree.nodes.get(&tab_id)?;
        let is_private = tree.is_private_window || node.is_private;
        let resolved_mode = if node.is_container() {
            self.resolved_container_view_mode(tree, tab_id)
        } else {
            None
        };
        let merge_pid = if resolved_mode == Some(ContainerViewMode::PluginMerged) {
            self.homogeneous_container_plugin(tree, tab_id).map(|(p, _)| p)
        } else {
            None
        };
        let route_key = route_kind_key(&node.kind, resolved_mode);
        Some(ActiveContextTab {
            tab_id,
            kind: node.kind.clone(),
            resolved_mode,
            is_private,
            merge_pid,
            route_key,
        })
    }

    fn project_unified_feed_minimap(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> Option<ContextSidebarPanelSpec> {
        let window = self.workspace.window(wid)?;
        let items = self.collect_sorted_unified_feed_items(window.tab_tree(), container_id);
        if items.is_empty() {
            return None;
        }
        let uf = self.unified_feeds.get(container_id);
        let search_query = self
            .search_states
            .get(&container_id)
            .filter(|st| st.highlight_enabled && !st.query.trim().is_empty())
            .map(|st| st.query.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let total = items.len();
        let minimap_items: Vec<MinimapItem> = items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let key = it.stable_u64_key();
                let is_search_match = !search_query.is_empty()
                    && (it.body_summary.to_ascii_lowercase().contains(&search_query)
                        || it
                            .title
                            .as_deref()
                            .is_some_and(|t| t.to_ascii_lowercase().contains(&search_query))
                        || it
                            .author
                            .as_deref()
                            .is_some_and(|a| a.to_ascii_lowercase().contains(&search_query)));
                let label = it
                    .title
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .or(it.author.as_deref().filter(|s| !s.trim().is_empty()))
                    .unwrap_or(&it.source_label);
                MinimapItem {
                    item_key: key,
                    has_media: it.has_media(),
                    is_search_match,
                    is_highlight: it.is_highlighted,
                    density: 0.0,
                    tooltip: MinimapItem::format_tooltip(i, total, label),
                }
            })
            .collect();
        let (focused_idx, scroll_y, viewport_h, content_h) = uf
            .map(|s| {
                (
                    Some(s.focused_idx),
                    s.scroll_y,
                    s.viewport_height,
                    s.content_height,
                )
            })
            .unwrap_or((None, 0.0, 0.0, 0.0));
        Some(ContextSidebarPanelSpec::minimap(
            MinimapSpec::from_stream_items(
                minimap_items,
                focused_idx,
                scroll_y,
                viewport_h,
                content_h,
                140.0,
                None,
            ),
        ))
    }

    /// Notifies the active tab's plugin when `ContextSidebar` is open so it can trigger lazy
    /// non-blocking metadata fetches (e.g. Reddit `/about.json` + `/about/rules.json`).
    pub(super) fn notify_context_sidebar_visible(&mut self, wid: RuntimeWindowId) -> HostEffects {
        if !self.is_context_sidebar_open(wid) {
            return HostEffects::none();
        }
        let Some(active) = self.resolve_active_context_tab(wid) else {
            return HostEffects::none();
        };

        match active.kind {
            ShellTabKind::View(route) if route.plugin_id != SYSTEM_PLUGIN_ID => {
                let outcome = self.router.as_mut().on_context_sidebar_visible(
                    &self.workspace,
                    active.tab_id,
                    &route.plugin_id,
                    Some(&route),
                    active.is_private,
                    &mut self.media,
                );
                self.apply_plugin_outcome(Some(&route.plugin_id), outcome)
            }
            ShellTabKind::Container
                if active.resolved_mode == Some(ContainerViewMode::PluginMerged) =>
            {
                if let Some(pid) = active.merge_pid {
                    let outcome = self.router.as_mut().on_context_sidebar_visible(
                        &self.workspace,
                        active.tab_id,
                        pid,
                        None,
                        active.is_private,
                        &mut self.media,
                    );
                    return self.apply_plugin_outcome(Some(pid), outcome);
                }
                HostEffects::none()
            }
            _ => HostEffects::none(),
        }
    }

    /// Handles an interactive [`ContextSidebarAction`] for `window_id`.
    pub(super) fn handle_context_sidebar_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        action: ContextSidebarAction,
    ) -> HostEffects {
        let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
            return HostEffects::none();
        };
        let is_private_window = self
            .workspace
            .window(wid)
            .is_some_and(|w| w.tab_tree().is_private_window);
        let active_ctx = self.resolve_active_context_tab(wid);
        let is_private_context =
            is_private_window || active_ctx.as_ref().is_some_and(|c| c.is_private);

        match action {
            ContextSidebarAction::ToggleOpen => {
                let next_open = {
                    let st = self.ensure_context_sidebar_state(wid);
                    st.is_open = !st.is_open;
                    st.is_open
                };
                if !is_private_context {
                    self.settings.set_context_sidebar_open(next_open);
                }
                let mut fx = self.notify_window_content_resized(wid);
                if next_open {
                    fx.merge(self.notify_context_sidebar_visible(wid));
                }
                fx
            }
            ContextSidebarAction::SelectContentPanel(panel_id) => {
                if let Some(active) = active_ctx {
                    let rkey = active.route_key;
                    {
                        let st = self.ensure_context_sidebar_state(wid);
                        st.preferred_panel_by_route
                            .insert(rkey.clone(), panel_id.clone());
                        if st.split_panel_by_route.get(&rkey) == Some(&panel_id) {
                            st.split_panel_by_route.remove(&rkey);
                        }
                    }
                    if !is_private_context {
                        self.settings.set_context_sidebar_panel_pref(rkey, panel_id);
                    }
                }
                HostEffects::none()
            }
            ContextSidebarAction::ToggleSplitPanel(panel_id) => {
                if let Some(active) = active_ctx {
                    let rkey = active.route_key;
                    let st = self.ensure_context_sidebar_state(wid);
                    if st.split_panel_by_route.get(&rkey) == Some(&panel_id) {
                        st.split_panel_by_route.remove(&rkey);
                    } else if st.preferred_panel_by_route.get(&rkey) != Some(&panel_id) {
                        st.split_panel_by_route.insert(rkey, panel_id);
                    }
                }
                HostEffects::none()
            }
            ContextSidebarAction::ToggleSlimRail => {
                let next = {
                    let st = self.ensure_context_sidebar_state(wid);
                    st.slim_rail_open = !st.slim_rail_open;
                    st.slim_rail_open
                };
                if !is_private_context {
                    self.settings.set_context_sidebar_slim_rail_open(next);
                }
                self.notify_window_content_resized(wid)
            }
            ContextSidebarAction::SetContentWidth { width, persist } => {
                let clamped = clamp_context_sidebar_width(width);
                self.ensure_context_sidebar_state(wid).content_width = clamped;
                if persist && !is_private_context {
                    self.settings.set_context_sidebar_width(clamped);
                }
                self.notify_window_content_resized(wid)
            }
            ContextSidebarAction::ResetContentWidth => {
                self.ensure_context_sidebar_state(wid).content_width =
                    DEFAULT_CONTEXT_SIDEBAR_WIDTH;
                if !is_private_context {
                    self.settings
                        .set_context_sidebar_width(DEFAULT_CONTEXT_SIDEBAR_WIDTH);
                }
                self.notify_window_content_resized(wid)
            }
            ContextSidebarAction::SetSplitRatio { ratio, persist } => {
                let clamped = clamp_context_sidebar_split_ratio(ratio);
                self.ensure_context_sidebar_state(wid).split_ratio = clamped;
                if persist && !is_private_context {
                    self.settings.set_context_sidebar_split_ratio(clamped);
                }
                HostEffects::none()
            }
            ContextSidebarAction::ToggleAccordion {
                panel_id,
                accordion_id,
            } => {
                let st = self.ensure_context_sidebar_state(wid);
                let key = (panel_id, accordion_id);
                if !st.expanded_accordions.remove(&key) {
                    st.expanded_accordions.insert(key);
                }
                HostEffects::none()
            }
            ContextSidebarAction::MinimapSelectItem { item_key } => {
                self.focus_item_in_window_tab(wid, active_ctx, item_key)
            }
            ContextSidebarAction::MinimapScrubRatio(ratio) => {
                let Some(active) = active_ctx else {
                    return HostEffects::none();
                };
                match active.kind {
                    ShellTabKind::View(route) if route.plugin_id != SYSTEM_PLUGIN_ID => {
                        let outcome = self.router.as_mut().on_context_sidebar_action(
                            &self.workspace,
                            active.tab_id,
                            &route.plugin_id,
                            Some(&route),
                            active.is_private,
                            &ContextSidebarAction::MinimapScrubRatio(ratio),
                            &mut self.media,
                        );
                        self.apply_plugin_outcome(Some(&route.plugin_id), outcome)
                    }
                    ShellTabKind::Container
                        if active.resolved_mode == Some(ContainerViewMode::PluginMerged) =>
                    {
                        if let Some(pid) = active.merge_pid {
                            let outcome = self.router.as_mut().on_context_sidebar_action(
                                &self.workspace,
                                active.tab_id,
                                pid,
                                None,
                                active.is_private,
                                &ContextSidebarAction::MinimapScrubRatio(ratio),
                                &mut self.media,
                            );
                            return self.apply_plugin_outcome(Some(pid), outcome);
                        }
                        HostEffects::none()
                    }
                    ShellTabKind::Container
                        if active.resolved_mode == Some(ContainerViewMode::UnifiedFeed) =>
                    {
                        self.scrub_unified_feed_to_ratio(wid, active.tab_id, ratio)
                    }
                    _ => HostEffects::none(),
                }
            }
            action @ (ContextSidebarAction::OpenLink { .. }
            | ContextSidebarAction::RefreshPanel { .. }) => {
                let Some(active) = active_ctx else {
                    return HostEffects::none();
                };
                match active.kind {
                    ShellTabKind::View(route) if route.plugin_id != SYSTEM_PLUGIN_ID => {
                        let outcome = self.router.as_mut().on_context_sidebar_action(
                            &self.workspace,
                            active.tab_id,
                            &route.plugin_id,
                            Some(&route),
                            active.is_private,
                            &action,
                            &mut self.media,
                        );
                        self.apply_plugin_outcome(Some(&route.plugin_id), outcome)
                    }
                    ShellTabKind::Container
                        if active.resolved_mode == Some(ContainerViewMode::PluginMerged) =>
                    {
                        if let Some(pid) = active.merge_pid {
                            let outcome = self.router.as_mut().on_context_sidebar_action(
                                &self.workspace,
                                active.tab_id,
                                pid,
                                None,
                                active.is_private,
                                &action,
                                &mut self.media,
                            );
                            return self.apply_plugin_outcome(Some(pid), outcome);
                        }
                        HostEffects::none()
                    }
                    _ => HostEffects::none(),
                }
            }
        }
    }

    fn focus_item_in_window_tab(
        &mut self,
        wid: RuntimeWindowId,
        active_ctx: Option<ActiveContextTab>,
        item_key: u64,
    ) -> HostEffects {
        let Some(active) = active_ctx else {
            return HostEffects::none();
        };
        match active.kind {
            ShellTabKind::View(route) => {
                let outcome = self.router.as_mut().focus_item_in_tab(
                    &self.workspace,
                    active.tab_id,
                    &route,
                    item_key,
                    &mut self.media,
                );
                self.apply_plugin_outcome(Some(&route.plugin_id), outcome)
            }
            ShellTabKind::Container => match active.resolved_mode {
                Some(ContainerViewMode::PluginMerged) => {
                    if let Some(pid) = active.merge_pid {
                        let outcome = self.router.as_mut().focus_item_in_plugin_tab(
                            &self.workspace,
                            active.tab_id,
                            pid,
                            item_key,
                            &mut self.media,
                        );
                        return self.apply_plugin_outcome(Some(pid), outcome);
                    }
                    HostEffects::none()
                }
                Some(ContainerViewMode::UnifiedFeed) => {
                    self.focus_unified_feed_item_in_container(wid, active.tab_id, item_key)
                }
                _ => HostEffects::none(),
            },
            ShellTabKind::Blank => HostEffects::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_core::{ShellAction, ShellBoot};

    fn boot_test_core(private_window: bool) -> (ShellCore, RuntimeWindowId) {
        let sandbox = scry_core::TestSandbox::new("context_sidebar_test");
        let profile = crate::profile::ShellProfile::sandboxed(
            "scry-test",
            "scry-test",
            false,
            sandbox.root(),
        );
        let router = RuntimeRouter::new();
        let boot = ShellBoot::new(profile, router).private(private_window);
        let (core, _) = ShellCore::boot(boot);
        let wid = core.workspace().window_ids()[0];
        (core, wid)
    }

    #[test]
    fn context_sidebar_auto_hides_on_blank_tab_and_persists_toggle_on_normal_window() {
        let (mut core, wid) = boot_test_core(false);
        assert!(!core.is_context_sidebar_open(wid));
        let vm = core.project_context_sidebar(wid);
        assert!(!vm.is_visible());

        // Toggling open persists shell setting, yet stays visually hidden when active tab has 0 panels.
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: scry_core::ShellCommand::ToggleContextSidebar,
        });
        assert!(core.is_context_sidebar_open(wid));
        assert!(core.settings().shell_settings().context_sidebar_open);
        let vm = core.project_context_sidebar(wid);
        assert!(!vm.has_any_panels());
        assert!(!vm.is_visible());
        assert_eq!(vm.total_width(), 0.0);
    }

    #[test]
    fn context_sidebar_width_and_split_ratio_clamp_live_and_persist_on_commit() {
        let (mut core, wid) = boot_test_core(false);
        // Live drag updates in-memory state without persisting to shell_settings.
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::SetContentWidth {
                width: 999.0,
                persist: false,
            },
        });
        assert_eq!(
            core.project_context_sidebar(wid).content_width,
            scry_core::MAX_CONTEXT_SIDEBAR_WIDTH
        );
        assert_eq!(
            core.settings().shell_settings().context_sidebar_width,
            DEFAULT_CONTEXT_SIDEBAR_WIDTH
        );
        // Commit persists.
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::SetContentWidth {
                width: 400.0,
                persist: true,
            },
        });
        assert_eq!(core.settings().shell_settings().context_sidebar_width, 400.0);

        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::ResetContentWidth,
        });
        assert_eq!(
            core.project_context_sidebar(wid).content_width,
            DEFAULT_CONTEXT_SIDEBAR_WIDTH
        );

        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::SetSplitRatio {
                ratio: 0.05,
                persist: true,
            },
        });
        assert_eq!(
            core.project_context_sidebar(wid).split_ratio,
            scry_core::MIN_CONTEXT_SIDEBAR_SPLIT_RATIO
        );
    }

    #[test]
    fn context_sidebar_private_tab_in_normal_window_does_not_persist_settings() {
        let (mut core, wid) = boot_test_core(false);
        // Add and select a PrivateTab inside a normal window.
        let _ = core.dispatch(ShellAction::Command {
            window_id: Some(wid),
            command: scry_core::ShellCommand::NewPrivateTab,
        });
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::ToggleOpen,
        });
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::SelectContentPanel("secret_panel".to_string()),
        });
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::SetContentWidth {
                width: 420.0,
                persist: true,
            },
        });
        assert!(core.is_context_sidebar_open(wid));
        // Must NOT leak PrivateTab preferences to persisted ShellSettings.
        assert!(!core.settings().shell_settings().context_sidebar_open);
        assert!(
            core.settings()
                .shell_settings()
                .context_sidebar_panel_prefs
                .is_empty()
        );
        assert_eq!(
            core.settings().shell_settings().context_sidebar_width,
            DEFAULT_CONTEXT_SIDEBAR_WIDTH
        );
    }

    #[test]
    fn context_sidebar_panel_switcher_and_split_toggle_state() {
        let (mut core, wid) = boot_test_core(false);
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::SelectContentPanel("panel_a".to_string()),
        });
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::ToggleSplitPanel("panel_b".to_string()),
        });
        let st = core.context_sidebars.get(&wid).unwrap();
        assert_eq!(
            st.preferred_panel_by_route.get("blank").map(String::as_str),
            Some("panel_a")
        );
        assert_eq!(
            st.split_panel_by_route.get("blank").map(String::as_str),
            Some("panel_b")
        );
        // Toggling split again removes the split panel.
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::ToggleSplitPanel("panel_b".to_string()),
        });
        assert!(
            !core
                .context_sidebars
                .get(&wid)
                .unwrap()
                .split_panel_by_route
                .contains_key("blank")
        );
    }

    #[test]
    fn context_sidebar_private_window_does_not_persist_settings() {
        let (mut core, wid) = boot_test_core(true);
        assert!(!core.settings().shell_settings().context_sidebar_open);
        let _ = core.dispatch(ShellAction::ContextSidebar {
            window_id: Some(wid),
            action: ContextSidebarAction::ToggleOpen,
        });
        assert!(core.is_context_sidebar_open(wid));
        // Private window must NOT mutate persisted ShellSettings.
        assert!(!core.settings().shell_settings().context_sidebar_open);
    }

    #[test]
    fn context_sidebar_view_model_computes_width_for_content_and_slim_rail() {
        let info_panel = ContextSidebarPanelSpec {
            id: "info".to_string(),
            title: "Info".to_string(),
            icon: scry_core::IconId::Globe,
            slot: ContextSidebarSlot::Content,
            body: scry_core::ContextSidebarBody::InfoCard(
                scry_core::ContextInfoPanelSpec::default(),
            ),
        };
        let minimap_panel = ContextSidebarPanelSpec::minimap(MinimapSpec::default());
        let vm = ContextSidebarViewModel {
            is_open: true,
            available_content_panels: vec![info_panel.clone()],
            active_content_panel: Some(info_panel),
            split_content_panel: None,
            slim_rail_panel: Some(minimap_panel),
            slim_rail_open: true,
            content_width: 300.0,
            split_ratio: 0.5,
            expanded_accordions: HashSet::new(),
        };
        assert!(vm.is_visible());
        assert!(vm.show_content_pane());
        assert!(vm.show_slim_rail());
        assert_eq!(
            vm.total_width(),
            300.0 + scry_core::CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH
        );

        // Info Sidebar closed, Minimap open -> only Minimap is visible.
        let mut minimap_only = vm.clone();
        minimap_only.is_open = false;
        assert!(minimap_only.is_visible());
        assert!(!minimap_only.show_content_pane());
        assert!(minimap_only.show_slim_rail());
        assert_eq!(
            minimap_only.total_width(),
            scry_core::CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH
        );

        // Info Sidebar open, Minimap closed -> only Info Sidebar is visible.
        let mut info_only = vm;
        info_only.slim_rail_open = false;
        assert!(info_only.is_visible());
        assert!(info_only.show_content_pane());
        assert!(!info_only.show_slim_rail());
        assert_eq!(info_only.total_width(), 300.0);
    }
}
