use std::collections::{HashMap, HashSet};

use scry_core::TabId;

use crate::plugin::{OpenPanelInfo, PluginEvent, PluginPanelAction};
use crate::router::RuntimeRouter;
use crate::workspace::RuntimeWindowId;

use super::{HostEffects, ShellCore};

/// Stable compound identifier (`plugin_id` + `panel_key` + optional `tab_id`) for a logical
/// `DockablePanel` managed by [`ShellCore`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LogicalPanelId {
    pub plugin_id: String,
    pub panel_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<TabId>,
}

impl LogicalPanelId {
    pub fn new(plugin_id: impl Into<String>, panel_key: impl Into<String>) -> Self {
        Self::workspace(plugin_id, panel_key)
    }

    pub fn for_tab(
        plugin_id: impl Into<String>,
        panel_key: impl Into<String>,
        tab_id: TabId,
    ) -> Self {
        Self::tab(plugin_id, panel_key, tab_id)
    }

    pub fn workspace(plugin_id: impl Into<String>, panel_key: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: None,
        }
    }

    pub fn tab(
        plugin_id: impl Into<String>,
        panel_key: impl Into<String>,
        tab_id: TabId,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: Some(tab_id),
        }
    }

    pub fn is_tab_scoped(&self) -> bool {
        self.tab_id.is_some()
    }

    pub fn prefs_key(&self) -> String {
        format!("{}:{}", self.plugin_id, self.panel_key)
    }

    pub fn from_prefs_key(raw: &str) -> Option<Self> {
        let (plugin_id, panel_key) = raw.split_once(':')?;
        if plugin_id.is_empty() || panel_key.is_empty() {
            return None;
        }
        Some(Self::workspace(plugin_id, panel_key))
    }
}

/// User chrome action emitted by docked or detached `DockablePanel` controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LogicalPanelUiAction {
    TogglePin,
    ToggleCollapse,
    ToggleAlwaysOnTop,
    ToggleDetach,
    Close,
    Resize { width: f32, height: f32 },
    SetDockedPosition { x: f32, y: f32 },
    SetDetachedPosition { x: f32, y: f32 },
}

/// Axis-aligned host viewport bounds used when clamping a docked floating panel's origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelBounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl PanelBounds {
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    pub const fn from_size(width: f32, height: f32) -> Self {
        Self::new(0.0, 0.0, width, height)
    }
}

/// Toolkit-free docking, pinning, collapse, position, and size state for a [`LogicalPanelId`].
#[derive(Debug, Clone, PartialEq)]
pub struct LogicalPanelState {
    pub is_open: bool,
    pub is_detached: bool,
    pub always_on_top: bool,
    pub is_collapsed: bool,
    pub opened_in_private: bool,
    pub pinned_tab_id: Option<TabId>,
    pub docked_pos: Option<(f32, f32)>,
    pub detached_pos: Option<(f32, f32)>,
    pub width: f32,
    pub height: f32,
    pub min_width: f32,
    pub min_height: f32,
}

impl Default for LogicalPanelState {
    fn default() -> Self {
        Self {
            is_open: false,
            is_detached: false,
            always_on_top: false,
            is_collapsed: false,
            opened_in_private: false,
            pinned_tab_id: None,
            docked_pos: None,
            detached_pos: None,
            width: 420.0,
            height: 380.0,
            min_width: 300.0,
            min_height: 180.0,
        }
    }
}

impl LogicalPanelState {
    pub fn new(width: f32, height: f32, min_width: f32, min_height: f32) -> Self {
        let min_w = min_width.max(160.0);
        let min_h = min_height.max(80.0);
        Self {
            width: width.max(min_w),
            height: height.max(min_h),
            min_width: min_w,
            min_height: min_h,
            ..Self::default()
        }
    }

    pub fn effective_width(&self) -> f32 {
        self.width.max(self.min_width).max(160.0)
    }

    pub fn effective_height(&self) -> f32 {
        self.height.max(self.min_height).max(80.0)
    }

    /// Pure 2D clamping helper for a docked floating panel's top-left `(x, y)` inside `bounds`,
    /// defaulting to bottom-right using `default_height` with `20px` padding when `docked_pos` is
    /// `None`, and clamping the vertical ceiling against `clamp_height` with `8px` margin.
    pub fn clamp_docked_pos(
        docked_pos: Option<(f32, f32)>,
        width: f32,
        default_height: f32,
        bounds: PanelBounds,
        clamp_height: f32,
    ) -> (f32, f32) {
        let def_h = default_height.max(0.0);
        let clamp_h = clamp_height.max(0.0);
        let default_pos = (bounds.max_x - width - 20.0, bounds.max_y - def_h - 20.0);
        let (raw_x, raw_y) = docked_pos.unwrap_or(default_pos);
        let lo_x = bounds.min_x + 8.0;
        let lo_y = bounds.min_y + 8.0;
        let hi_x = (bounds.max_x - width - 8.0).max(lo_x);
        let hi_y = (bounds.max_y - clamp_h - 8.0).max(lo_y);
        (raw_x.clamp(lo_x, hi_x), raw_y.clamp(lo_y, hi_y))
    }

    /// Resolves and clamps the docked panel top-left `(x, y)` inside `bounds`, defaulting to the
    /// bottom-right corner using `effective_height()` with `20px` padding when `docked_pos` is
    /// unset, while clamping the maximum Y against `clamp_height`.
    pub fn resolved_docked_pos(&self, bounds: PanelBounds, clamp_height: f32) -> (f32, f32) {
        Self::clamp_docked_pos(
            self.docked_pos,
            self.effective_width(),
            self.effective_height(),
            bounds,
            clamp_height,
        )
    }

    pub fn toggle_pin(&mut self, active_tab: Option<TabId>) {
        if self.pinned_tab_id.is_some() {
            self.pinned_tab_id = None;
        } else {
            self.pinned_tab_id = active_tab;
        }
    }

    pub fn clear_if_pinned_to_missing(&mut self, live_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && !live_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }

    pub fn clear_if_pinned_to_private(&mut self, private_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && private_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + crate::settings_controller::SettingsPluginHost,
{
    pub fn dockable_panels(&self) -> &HashMap<LogicalPanelId, LogicalPanelState> {
        &self.dockable_panels
    }

    pub fn dockable_panels_mut(&mut self) -> &mut HashMap<LogicalPanelId, LogicalPanelState> {
        &mut self.dockable_panels
    }


    pub(super) fn docked_panel_plugin_ids_in_window(
        &self,
        wid: Option<RuntimeWindowId>,
        exclude_pid: Option<&str>,
    ) -> Vec<String> {
        let Some(target_wid) = wid else {
            return Vec::new();
        };
        let Some(win) = self.workspace.window(target_wid) else {
            return Vec::new();
        };
        let tree = win.tab_tree();
        let active_tab = win.active_tab_id();
        let is_focused_win = self.workspace.focused_id() == Some(target_wid);
        let can_detach = self.can_detach_panels();
        let is_standalone = self.settings.profile().is_standalone;

        let mut pids: Vec<String> = Vec::new();
        for (id, st) in &self.dockable_panels {
            if !st.is_open || (st.is_detached && can_detach) {
                continue;
            }
            if exclude_pid == Some(id.plugin_id.as_str()) || pids.iter().any(|p| p == &id.plugin_id)
            {
                continue;
            }
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(&id.plugin_id, &self.settings, is_standalone)
            {
                continue;
            }
            let visible_here = if let Some(tid) = id.tab_id {
                active_tab == Some(tid)
            } else if let Some(ptid) = st.pinned_tab_id {
                tree.nodes.contains_key(&ptid)
            } else {
                is_focused_win
            };
            if visible_here
                && self.router.as_ref().is_plugin_panel_active(
                    &self.workspace,
                    &id.plugin_id,
                    &id.panel_key,
                    id.tab_id.or(st.pinned_tab_id).or(active_tab),
                    &self.media,
                    &self.settings,
                    is_standalone,
                )
            {
                pids.push(id.plugin_id.clone());
            }
        }
        pids.sort();
        pids
    }

    pub(super) fn docked_open_panels_in_window(
        &self,
        wid: Option<RuntimeWindowId>,
        active_pid: Option<&str>,
    ) -> Vec<(String, String)> {
        let Some(target_wid) = wid else {
            return Vec::new();
        };
        let Some(win) = self.workspace.window(target_wid) else {
            return Vec::new();
        };
        let tree = win.tab_tree();
        let active_tab = win.active_tab_id();
        let is_focused_win = self.workspace.focused_id() == Some(target_wid);
        let can_detach = self.can_detach_panels();
        let is_standalone = self.settings.profile().is_standalone;

        let mut pairs: Vec<(String, String)> = Vec::new();
        for (id, st) in &self.dockable_panels {
            if !st.is_open || (st.is_detached && can_detach) {
                continue;
            }
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(&id.plugin_id, &self.settings, is_standalone)
            {
                continue;
            }
            let visible_here = if let Some(tid) = id.tab_id {
                active_tab == Some(tid)
            } else if let Some(ptid) = st.pinned_tab_id {
                tree.nodes.contains_key(&ptid)
            } else {
                is_focused_win
            };
            if visible_here
                && self.router.as_ref().is_plugin_panel_active(
                    &self.workspace,
                    &id.plugin_id,
                    &id.panel_key,
                    id.tab_id.or(st.pinned_tab_id).or(active_tab),
                    &self.media,
                    &self.settings,
                    is_standalone,
                )
            {
                let pair = (id.plugin_id.clone(), id.panel_key.clone());
                if !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
        }
        pairs.sort_by(|a, b| {
            let a_active = active_pid == Some(a.0.as_str());
            let b_active = active_pid == Some(b.0.as_str());
            b_active
                .cmp(&a_active)
                .then_with(|| a.0.cmp(&b.0))
                .then_with(|| a.1.cmp(&b.1))
        });
        pairs
    }

    // --- Logical DockablePanel Lifecycle ---

    pub(super) fn sync_plugins_open_panels(&mut self) {
        let can_detach = self.can_detach_panels();
        let mut by_plugin: HashMap<String, Vec<OpenPanelInfo>> = HashMap::new();
        for (id, st) in &self.dockable_panels {
            if st.is_open {
                by_plugin
                    .entry(id.plugin_id.clone())
                    .or_default()
                    .push(OpenPanelInfo {
                        panel_key: id.panel_key.clone(),
                        tab_id: id.tab_id,
                        pinned_tab_id: st.pinned_tab_id,
                        is_detached: st.is_detached && can_detach,
                    });
            }
        }
        for panels in by_plugin.values_mut() {
            panels.sort_by(|a, b| (&a.panel_key, a.tab_id).cmp(&(&b.panel_key, b.tab_id)));
        }
        self.router.as_mut().sync_open_panels(&by_plugin);
    }

    pub(super) fn is_panel_private(&self, panel_id: &LogicalPanelId) -> bool {
        if let Some(st) = self.dockable_panels.get(panel_id)
            && st.opened_in_private
        {
            return true;
        }
        let target = panel_id.tab_id.or_else(|| {
            self.dockable_panels
                .get(panel_id)
                .and_then(|s| s.pinned_tab_id)
        });
        if let Some(tid) = target
            && let Some(wid) = self.workspace.window_containing_tab(tid)
            && let Some(win) = self.workspace.window(wid)
        {
            return win.tab_tree().is_private_context(Some(tid));
        }
        self.workspace
            .focused_window()
            .is_some_and(|w| w.tab_tree().is_private_context(w.active_tab_id()))
    }

    fn ensure_panel_entry(&mut self, panel_id: &LogicalPanelId) -> &mut LogicalPanelState {
        let saved = self
            .settings
            .dockable_panels
            .get(&panel_id.prefs_key())
            .cloned();
        let (def_w, def_h, min_w, min_h) = self
            .router
            .as_ref()
            .panel_default_geometry(&panel_id.plugin_id, &panel_id.panel_key);
        let eff_min_w = min_w.max(160.0);
        let eff_min_h = min_h.max(80.0);
        let can_detach = self.can_detach_panels();
        let st = self
            .dockable_panels
            .entry(panel_id.clone())
            .or_insert_with(|| {
                let mut st = LogicalPanelState {
                    width: def_w.max(eff_min_w),
                    height: def_h.max(eff_min_h),
                    min_width: eff_min_w,
                    min_height: eff_min_h,
                    ..LogicalPanelState::default()
                };
                if let Some(prefs) = saved {
                    st.docked_pos = prefs.x.zip(prefs.y);
                    st.detached_pos = prefs.detached_x.zip(prefs.detached_y);
                    st.width = prefs.width.max(st.min_width);
                    st.height = prefs.height.max(st.min_height);
                    st.is_detached = prefs.detached && can_detach;
                    st.always_on_top = prefs.always_on_top;
                }
                st
            });
        st.min_width = st.min_width.max(eff_min_w);
        st.min_height = st.min_height.max(eff_min_h);
        st.width = st.width.max(st.min_width);
        st.height = st.height.max(st.min_height);
        st
    }

    fn persist_panel_prefs(&mut self, panel_id: &LogicalPanelId) {
        if self.is_panel_private(panel_id) {
            return;
        }
        if let Some(st) = self.dockable_panels.get(panel_id) {
            let prefs = scry_core::DockablePanelPrefs {
                x: st.docked_pos.map(|(x, _)| x),
                y: st.docked_pos.map(|(_, y)| y),
                detached_x: st.detached_pos.map(|(x, _)| x),
                detached_y: st.detached_pos.map(|(_, y)| y),
                width: st.effective_width(),
                height: st.effective_height(),
                detached: st.is_detached,
                always_on_top: st.always_on_top,
            };
            self.settings.save_panel_prefs(panel_id.prefs_key(), prefs);
        }
    }

    pub(super) fn open_dockable_panel_internal(
        &mut self,
        panel_id: LogicalPanelId,
        pin_to_tab: Option<TabId>,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        let target_tab = panel_id.tab_id.or(pin_to_tab).or_else(|| {
            self.workspace
                .focused_window()
                .and_then(|w| w.active_tab_id())
        });
        let opened_priv = if let Some(tid) = target_tab
            && let Some(wid) = self.workspace.window_containing_tab(tid)
            && let Some(win) = self.workspace.window(wid)
        {
            win.tab_tree().is_private_context(Some(tid))
        } else {
            self.workspace
                .focused_window()
                .is_some_and(|w| w.tab_tree().is_private_context(w.active_tab_id()))
        };
        let can_detach = self.can_detach_panels();
        let was_open = self
            .dockable_panels
            .get(&panel_id)
            .is_some_and(|s| s.is_open);
        let saved_prefs = (!was_open)
            .then(|| {
                self.settings
                    .dockable_panels
                    .get(&panel_id.prefs_key())
                    .cloned()
            })
            .flatten();
        let st = self.ensure_panel_entry(&panel_id);
        if let Some(prefs) = saved_prefs {
            st.docked_pos = prefs.x.zip(prefs.y);
            st.detached_pos = prefs.detached_x.zip(prefs.detached_y);
            st.width = prefs.width.max(st.min_width);
            st.height = prefs.height.max(st.min_height);
            st.is_detached = prefs.detached && can_detach;
            st.always_on_top = prefs.always_on_top;
        }
        st.is_open = true;
        st.is_collapsed = false;
        st.opened_in_private = opened_priv;
        if !can_detach {
            st.is_detached = false;
        }
        if !panel_id.is_tab_scoped() && let Some(pin) = pin_to_tab {
            st.pinned_tab_id = Some(pin);
        }
        if st.is_detached {
            fx.opened_auxiliary_panels.push(panel_id);
        }
        self.sync_plugins_open_panels();
        fx
    }

    pub(super) fn close_dockable_panel_internal(
        &mut self,
        panel_id: &LogicalPanelId,
        notify_plugin: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        let active_tab = self
            .workspace
            .focused_window()
            .and_then(|w| w.active_tab_id());
        let (was_open, was_detached, target_tab, had_pin) =
            if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                let target = panel_id.tab_id.or(st.pinned_tab_id).or(active_tab);
                let was = (
                    st.is_open,
                    st.is_detached,
                    target,
                    st.pinned_tab_id.take().is_some(),
                );
                st.is_open = false;
                st.opened_in_private = false;
                was
            } else {
                (false, false, None, false)
            };
        if !was_open {
            return fx;
        }
        if was_detached {
            fx.closed_auxiliary_panels.push(panel_id.clone());
        }
        self.sync_plugins_open_panels();
        if notify_plugin {
            let ctx = self.make_plugin_update_ctx(None);
            if had_pin {
                fx.merge(self.dispatch_plugin_event_and_record(
                    &panel_id.plugin_id,
                    ctx,
                    PluginEvent::PanelPinChanged {
                        panel_key: panel_id.panel_key.clone(),
                        pinned_tab_id: None,
                    },
                ));
            }
            fx.merge(self.dispatch_plugin_event_and_record(
                &panel_id.plugin_id,
                ctx,
                PluginEvent::PanelClosed {
                    panel_key: panel_id.panel_key.clone(),
                    target_tab,
                },
            ));
        }
        fx
    }

    pub(super) fn handle_plugin_panel_action_internal(
        &mut self,
        plugin_id: &str,
        action: PluginPanelAction,
    ) -> HostEffects {
        match action {
            PluginPanelAction::Open {
                panel_key,
                pin_to_tab,
            } => self.open_dockable_panel_internal(
                LogicalPanelId::workspace(plugin_id, panel_key),
                pin_to_tab,
            ),
            PluginPanelAction::OpenForTab { panel_key, tab_id } => {
                self.open_dockable_panel_internal(LogicalPanelId::tab(plugin_id, panel_key, tab_id), None)
            }
            PluginPanelAction::Toggle { panel_key } => {
                let id = LogicalPanelId::workspace(plugin_id, panel_key);
                if self.dockable_panels.get(&id).is_some_and(|s| s.is_open) {
                    self.close_dockable_panel_internal(&id, true)
                } else {
                    self.open_dockable_panel_internal(id, None)
                }
            }
            PluginPanelAction::ToggleForTab { panel_key, tab_id } => {
                let id = LogicalPanelId::tab(plugin_id, panel_key, tab_id);
                if self.dockable_panels.get(&id).is_some_and(|s| s.is_open) {
                    self.close_dockable_panel_internal(&id, true)
                } else {
                    self.open_dockable_panel_internal(id, None)
                }
            }
            PluginPanelAction::Close { panel_key } => {
                let id = LogicalPanelId::workspace(plugin_id, panel_key);
                self.close_dockable_panel_internal(&id, false)
            }
            PluginPanelAction::CloseForTab { panel_key, tab_id } => {
                let id = LogicalPanelId::tab(plugin_id, panel_key, tab_id);
                self.close_dockable_panel_internal(&id, false)
            }
            PluginPanelAction::SetPin {
                panel_key,
                pinned_tab_id,
            } => {
                let id = LogicalPanelId::workspace(plugin_id, panel_key);
                let st = self.ensure_panel_entry(&id);
                st.pinned_tab_id = pinned_tab_id;
                self.sync_plugins_open_panels();
                HostEffects::none()
            }
            PluginPanelAction::SetDetached {
                panel_key,
                tab_id,
                detached,
            } => {
                let id = match tab_id {
                    Some(tid) => LogicalPanelId::tab(plugin_id, panel_key, tid),
                    None => LogicalPanelId::workspace(plugin_id, panel_key),
                };
                let effective = detached && self.can_detach_panels();
                let mut fx = HostEffects::none();
                let st = self.ensure_panel_entry(&id);
                let prev = st.is_detached;
                st.is_detached = effective;
                if st.is_open && prev != effective {
                    if effective {
                        fx.opened_auxiliary_panels.push(id.clone());
                    } else {
                        fx.closed_auxiliary_panels.push(id.clone());
                    }
                }
                self.persist_panel_prefs(&id);
                self.sync_plugins_open_panels();
                fx
            }
            PluginPanelAction::ToggleDetach { panel_key, tab_id } => {
                let id = match tab_id {
                    Some(tid) => LogicalPanelId::tab(plugin_id, panel_key, tid),
                    None => LogicalPanelId::workspace(plugin_id, panel_key),
                };
                self.handle_panel_ui_action_internal(&id, LogicalPanelUiAction::ToggleDetach)
            }
        }
    }

    pub(super) fn handle_panel_ui_action_internal(
        &mut self,
        panel_id: &LogicalPanelId,
        action: LogicalPanelUiAction,
    ) -> HostEffects {
        match action {
            LogicalPanelUiAction::Close => self.close_dockable_panel_internal(panel_id, true),
            LogicalPanelUiAction::ToggleCollapse => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.is_collapsed = !st.is_collapsed;
                }
                HostEffects::none()
            }
            LogicalPanelUiAction::ToggleAlwaysOnTop => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.always_on_top = !st.always_on_top;
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
            LogicalPanelUiAction::ToggleDetach => {
                if !self.can_detach_panels() {
                    if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                        st.is_detached = false;
                    }
                    self.sync_plugins_open_panels();
                    return HostEffects::none();
                }
                let mut fx = HostEffects::none();
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.is_detached = !st.is_detached;
                    st.is_collapsed = false;
                    if st.is_open {
                        if st.is_detached {
                            fx.opened_auxiliary_panels.push(panel_id.clone());
                        } else {
                            fx.closed_auxiliary_panels.push(panel_id.clone());
                        }
                    }
                }
                self.persist_panel_prefs(panel_id);
                self.sync_plugins_open_panels();
                fx
            }
            LogicalPanelUiAction::TogglePin => {
                if panel_id.is_tab_scoped() {
                    return HostEffects::none();
                }
                let active_tab = self
                    .workspace
                    .focused_window()
                    .and_then(|w| w.active_tab_id());
                let new_pin = if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.toggle_pin(active_tab);
                    Some(st.pinned_tab_id)
                } else {
                    None
                };
                if let Some(pinned_tab_id) = new_pin {
                    self.sync_plugins_open_panels();
                    let ctx = self.make_plugin_update_ctx(None);
                    return self.dispatch_plugin_event_and_record(
                        &panel_id.plugin_id,
                        ctx,
                        PluginEvent::PanelPinChanged {
                            panel_key: panel_id.panel_key.clone(),
                            pinned_tab_id,
                        },
                    );
                }
                HostEffects::none()
            }
            LogicalPanelUiAction::Resize { width, height } => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.width = width.max(st.min_width);
                    st.height = height.max(st.min_height);
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
            LogicalPanelUiAction::SetDockedPosition { x, y } => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.docked_pos = Some((x, y));
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
            LogicalPanelUiAction::SetDetachedPosition { x, y } => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.detached_pos = Some((x, y));
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
        }
    }

    pub(super) fn sync_dockable_panel_pins(&mut self, all_private_closed: bool) -> HostEffects {
        let mut fx = HostEffects::none();
        let live_ids = self.workspace.all_live_tab_ids();
        let private_ids = self.workspace.all_private_live_tab_ids();
        let mut to_close = Vec::new();
        let mut cleared = Vec::new();
        for (id, st) in &mut self.dockable_panels {
            if let Some(tid) = id.tab_id {
                if !live_ids.contains(&tid) || (all_private_closed && st.opened_in_private) {
                    if st.is_open {
                        to_close.push(id.clone());
                    }
                    continue;
                }
            } else if all_private_closed && st.opened_in_private && st.is_open {
                to_close.push(id.clone());
                continue;
            }
            let mut did_clear = st.clear_if_pinned_to_missing(&live_ids);
            if all_private_closed && st.clear_if_pinned_to_private(&private_ids) {
                did_clear = true;
            }
            if did_clear {
                cleared.push(id.clone());
            }
        }
        for id in to_close {
            fx.merge(self.close_dockable_panel_internal(&id, true));
        }
        if !cleared.is_empty() {
            self.sync_plugins_open_panels();
            let ctx = self.make_plugin_update_ctx(None);
            for id in cleared {
                fx.merge(self.dispatch_plugin_event_and_record(
                    &id.plugin_id,
                    ctx,
                    PluginEvent::PanelPinChanged {
                        panel_key: id.panel_key,
                        pinned_tab_id: None,
                    },
                ));
            }
        }
        fx
    }

    pub(super) fn close_inactive_tab_scoped_panels(&mut self) -> HostEffects {
        let mut fx = HostEffects::none();
        let live_ids = self.workspace.all_live_tab_ids();
        let is_standalone = self.settings.profile().is_standalone;
        let inactive: Vec<LogicalPanelId> = self
            .dockable_panels
            .iter()
            .filter_map(|(id, st)| {
                let tid = id.tab_id?;
                if !st.is_open {
                    return None;
                }
                if !live_ids.contains(&tid) {
                    return Some(id.clone());
                }
                let active = self.router.as_ref().is_plugin_panel_active(
                    &self.workspace,
                    &id.plugin_id,
                    &id.panel_key,
                    Some(tid),
                    &self.media,
                    &self.settings,
                    is_standalone,
                );
                (!active).then(|| id.clone())
            })
            .collect();
        for id in inactive {
            fx.merge(self.close_dockable_panel_internal(&id, true));
        }
        fx
    }
}

#[cfg(test)]
mod tests {
    use super::{LogicalPanelState, PanelBounds};

    #[test]
    fn resolved_docked_pos_uses_effective_height_for_default_and_clamp_height_for_ceiling() {
        let mut st = LogicalPanelState::default(); // 420x380
        let bounds = PanelBounds::from_size(1280.0, 800.0);

        // Unpositioned panel opens cleanly above bottom edge using effective_height (380), not clamp_height (42).
        let (x, y) = st.resolved_docked_pos(bounds, 42.0);
        assert!((x - (1280.0 - 420.0 - 20.0)).abs() < 0.01, "x={x}");
        assert!((y - (800.0 - 380.0 - 20.0)).abs() < 0.01, "y={y}");

        // User-dragged panel near the bottom still clamps against clamp_height (42) + 8px margin.
        st.docked_pos = Some((900.0, 790.0));
        let (cx, cy) = st.resolved_docked_pos(bounds, 42.0);
        assert!((cx - (1280.0 - 420.0 - 8.0)).abs() < 0.01, "cx={cx}");
        assert!((cy - (800.0 - 42.0 - 8.0)).abs() < 0.01, "cy={cy}");
    }
}
