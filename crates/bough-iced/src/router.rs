use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bough_core::{
    CompiledKeybinds, CompiledPluginKeybinds, FeedItem, KeyPressInput, KeybindCollision, NavAction,
    PluginKeybindSpec, ShellCommand, ShellSettings, ShellTabKind, TabBadge, TabId, TabTree,
};
use iced::widget::{container, text};
use iced::{Element, Length, Subscription, Task, Widget};

use crate::plugin::{
    OpenPluginContainer, OpenPluginTab, PluginHeaderAction, PluginOutcome, PluginRoute,
    PluginSettingsSection, PluginUpdateContext, PluginViewContext, RouteInPlaceUpdate,
    SYSTEM_PLUGIN_ID, ViewPlugin,
};
use crate::profile::{PluginContext, ShellProfile};
use crate::search_bar::SearchStatus;
use crate::settings_view::PluginSettingsSummary;
use crate::sidebar::{SidebarActionSpec, SidebarHeaderButton};
use crate::theme::AppPalette;

/// Type-erased cloneable message payload carried by [`RouterMessage`].
pub trait DynPluginMessage: std::fmt::Debug + Send + 'static {
    fn clone_box(&self) -> Box<dyn DynPluginMessage>;
    fn as_any(&self) -> &dyn Any;
    fn into_any(self: Box<Self>) -> Box<dyn Any + Send>;
}

impl<T: Clone + std::fmt::Debug + Send + 'static> DynPluginMessage for T {
    fn clone_box(&self) -> Box<dyn DynPluginMessage> {
        Box::new(self.clone())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any + Send> {
        self
    }
}

/// Type-erased message envelope routed by [`ViewRouter`] to the owning [`ViewPlugin`].
#[derive(Debug)]
pub struct RouterMessage {
    pub plugin_id: String,
    pub payload: Box<dyn DynPluginMessage>,
}

impl Clone for RouterMessage {
    fn clone(&self) -> Self {
        Self {
            plugin_id: self.plugin_id.clone(),
            payload: self.payload.clone_box(),
        }
    }
}

impl RouterMessage {
    pub fn new<M: Clone + std::fmt::Debug + Send + 'static>(
        plugin_id: impl Into<String>,
        msg: M,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            payload: Box::new(msg),
        }
    }

    pub fn downcast_ref<M: 'static>(&self) -> Option<&M> {
        self.payload.as_any().downcast_ref::<M>()
    }
}

/// Action emitted by buttons in the sidebar's top action bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouterHeaderAction {
    OpenSettings,
    PluginAction {
        plugin_id: String,
        action_id: String,
    },
}

trait ErasedViewPlugin: Send + 'static {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn inner_any(&self) -> &dyn Any;
    fn inner_any_mut(&mut self) -> &mut dyn Any;

    fn init_from_disk(&mut self, ctx: &PluginContext) -> Task<RouterMessage>;
    fn on_profile_paths_changed(&mut self, ctx: &PluginContext);
    fn save_settings_to_disk(&self, ctx: &PluginContext);
    fn export_settings_value(&self) -> Option<serde_json::Value>;
    fn validate_settings_value(&self, value: &serde_json::Value) -> Result<(), String>;
    fn import_settings_value(
        &mut self,
        value: &serde_json::Value,
        ctx: &PluginContext,
    ) -> Result<(), String>;
    fn reset_settings_to_default(&mut self, ctx: &PluginContext);

    fn encode_typed_any_route(&self, route_any: &dyn Any) -> Option<PluginRoute>;

    fn parse_url_erased(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
    ) -> Option<(NavAction<PluginRoute>, Task<RouterMessage>)>;

    fn routes_match_erased(&self, a: &PluginRoute, b: &PluginRoute) -> bool;
    fn standalone_default_tabs_erased(&self) -> Vec<(String, PluginRoute)>;
    fn sidebar_header_actions(&self) -> Vec<PluginHeaderAction>;
    fn on_header_action_erased(
        &mut self,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn on_session_tree_loaded_erased(&mut self, tabs: &[(TabId, &PluginRoute, TabBadge, bool)]);
    #[allow(clippy::type_complexity)]
    fn sync_open_tree_erased(
        &mut self,
        tabs: &[(TabId, &PluginRoute, &str, TabBadge, bool, bool)],
        containers: &[(TabId, &str, Vec<(TabId, &PluginRoute, &str, bool)>, bool, bool)],
    );
    fn on_tab_activated_erased(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_tab_opened_background_erased(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool);
    fn on_tab_restored_erased(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_closed_tabs_pruned(&mut self, retained_closed_ids: &HashSet<TabId>);
    fn on_all_private_closed(&mut self);

    fn on_container_activated_erased(
        &mut self,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_container_children_changed_erased(
        &mut self,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn update_erased(
        &mut self,
        ctx: PluginUpdateContext,
        payload: Box<dyn DynPluginMessage>,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn view_erased<'a>(
        &'a self,
        tab_id: TabId,
        route: &PluginRoute,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage>;

    fn supports_custom_container(&self) -> bool;
    fn view_container_erased<'a>(
        &'a self,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>>;

    fn feed_items_erased(&self, tab_id: TabId, route: &PluginRoute) -> Vec<FeedItem>;

    fn view_overlay_erased<'a>(
        &'a self,
        window_id: Option<iced::window::Id>,
        active_tab: Option<TabId>,
        window_size: iced::Size,
        palette: AppPalette,
    ) -> Option<Element<'a, RouterMessage>>;

    fn view_auxiliary_window_erased<'a>(
        &'a self,
        aux_key: &str,
        window_id: iced::window::Id,
        window_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage>;
    fn auxiliary_window_title(&self, aux_key: &str) -> String;
    fn on_auxiliary_window_resized_erased(
        &mut self,
        aux_key: &str,
        width: f32,
        height: f32,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_auxiliary_window_moved_erased(
        &mut self,
        aux_key: &str,
        pos: iced::Point,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_auxiliary_window_close_requested_erased(
        &mut self,
        aux_key: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn on_window_resized(
        &mut self,
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
    );
    fn on_file_dropped_erased(
        &mut self,
        window_id: iced::window::Id,
        active_tab: Option<TabId>,
        path: PathBuf,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec>;
    fn on_keybind_action_erased(
        &mut self,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_raw_key_press_erased(
        &mut self,
        input: &KeyPressInput,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>>;
    fn on_close_overlay_erased(
        &mut self,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>>;
    fn on_mouse_nav_erased(
        &mut self,
        forward: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>>;

    fn search_status(&self, tab_id: TabId, query: &str) -> SearchStatus;
    fn on_search_query_changed_erased(
        &mut self,
        tab_id: TabId,
        query: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_search_step_erased(
        &mut self,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_search_toggle_highlight_erased(
        &mut self,
        tab_id: TabId,
        enabled: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;
    fn on_search_closed_erased(
        &mut self,
        tab_id: TabId,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn settings_sections(&self) -> Vec<PluginSettingsSection>;
    fn view_settings_section_erased<'a>(
        &'a self,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage>;

    fn subscription_erased(
        &self,
        open_tabs: &[(TabId, &PluginRoute, TabBadge, bool)],
    ) -> Subscription<RouterMessage>;
}

struct PluginWrapper<P: ViewPlugin>(P);

impl<P: ViewPlugin> PluginWrapper<P> {
    fn encode_route(&self, r: &P::Route) -> Option<PluginRoute> {
        PluginRoute::from_typed(self.0.id(), self.0.route_meta(r), r)
    }

    fn map_nav(&self, nav: NavAction<P::Route>) -> Option<NavAction<PluginRoute>> {
        match nav {
            NavAction::OpenNew { route, title } => Some(NavAction::OpenNew {
                route: self.encode_route(&route)?,
                title,
            }),
            NavAction::OpenBackground { route, title } => Some(NavAction::OpenBackground {
                route: self.encode_route(&route)?,
                title,
            }),
            NavAction::FocusOrOpen {
                route,
                title,
                focus,
            } => Some(NavAction::FocusOrOpen {
                route: self.encode_route(&route)?,
                title,
                focus,
            }),
            NavAction::ReplaceActive { route, title } => Some(NavAction::ReplaceActive {
                route: self.encode_route(&route)?,
                title,
            }),
        }
    }

    fn map_outcome(
        &self,
        outcome: PluginOutcome<P::Route, P::Message>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let pid = self.0.id().to_string();
        let nav_actions = outcome
            .nav_actions
            .into_iter()
            .filter_map(|(src, nav)| Some((src, self.map_nav(nav)?)))
            .collect();
        let route_updates = outcome
            .route_updates
            .into_iter()
            .filter_map(|upd| {
                Some(RouteInPlaceUpdate {
                    tab_id: upd.tab_id,
                    route: self.encode_route(&upd.route)?,
                    new_title: upd.new_title,
                    record_history: upd.record_history,
                })
            })
            .collect();

        PluginOutcome {
            task: outcome.task.map(move |m| RouterMessage {
                plugin_id: pid.clone(),
                payload: Box::new(m),
            }),
            nav_actions,
            cross_url_actions: outcome.cross_url_actions,
            badge_updates: outcome.badge_updates,
            title_updates: outcome.title_updates,
            route_updates,
            shell_commands: outcome.shell_commands,
            open_settings_section: outcome.open_settings_section,
            settings_status: outcome.settings_status,
            aux_window_actions: outcome.aux_window_actions,
            save_settings: outcome.save_settings,
            clipboard_write: outcome.clipboard_write,
        }
    }
}

impl<P: ViewPlugin> ErasedViewPlugin for PluginWrapper<P> {
    fn id(&self) -> &'static str {
        self.0.id()
    }

    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn description(&self) -> &'static str {
        self.0.description()
    }

    fn inner_any(&self) -> &dyn Any {
        &self.0
    }

    fn inner_any_mut(&mut self) -> &mut dyn Any {
        &mut self.0
    }

    fn init_from_disk(&mut self, ctx: &PluginContext) -> Task<RouterMessage> {
        let loaded = std::fs::read_to_string(&ctx.config_file)
            .ok()
            .and_then(|s| serde_json::from_str::<P::Settings>(&s).ok())
            .unwrap_or_else(|| self.0.settings());
        let pid = self.0.id().to_string();
        self.0.init(ctx, loaded).map(move |m| RouterMessage {
            plugin_id: pid.clone(),
            payload: Box::new(m),
        })
    }

    fn save_settings_to_disk(&self, ctx: &PluginContext) {
        let settings = self.0.settings();
        if let Ok(json) = serde_json::to_string_pretty(&settings) {
            crate::profile::persist_file_nonblocking(ctx.config_file.clone(), json, ctx.is_sandboxed);
        }
    }

    fn export_settings_value(&self) -> Option<serde_json::Value> {
        serde_json::to_value(self.0.export_settings()).ok()
    }

    fn validate_settings_value(&self, value: &serde_json::Value) -> Result<(), String> {
        serde_json::from_value::<P::Settings>(value.clone())
            .map(|_| ())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.0.id()))
    }

    fn import_settings_value(
        &mut self,
        value: &serde_json::Value,
        ctx: &PluginContext,
    ) -> Result<(), String> {
        let parsed: P::Settings = serde_json::from_value(value.clone())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.0.id()))?;
        self.0.apply_settings(parsed);
        self.save_settings_to_disk(ctx);
        Ok(())
    }

    fn reset_settings_to_default(&mut self, ctx: &PluginContext) {
        self.0.apply_settings(P::Settings::default());
        self.save_settings_to_disk(ctx);
    }

    fn on_profile_paths_changed(&mut self, ctx: &PluginContext) {
        self.0.on_profile_paths_changed(ctx);
    }

    fn encode_typed_any_route(&self, route_any: &dyn Any) -> Option<PluginRoute> {
        let typed = route_any.downcast_ref::<P::Route>()?;
        self.encode_route(typed)
    }

    fn parse_url_erased(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
    ) -> Option<(NavAction<PluginRoute>, Task<RouterMessage>)> {
        let decoded_active = active_route.and_then(|r| r.decode_payload::<P::Route>());
        let (nav, task) = self
            .0
            .parse_url(input, decoded_active.as_ref(), is_private)?;
        let mapped_nav = self.map_nav(nav)?;
        let pid = self.0.id().to_string();
        let mapped_task = task.map(move |m| RouterMessage {
            plugin_id: pid.clone(),
            payload: Box::new(m),
        });
        Some((mapped_nav, mapped_task))
    }

    fn routes_match_erased(&self, a: &PluginRoute, b: &PluginRoute) -> bool {
        if let (Some(ta), Some(tb)) = (
            a.decode_payload::<P::Route>(),
            b.decode_payload::<P::Route>(),
        ) {
            self.0.routes_match(&ta, &tb)
        } else {
            a == b
        }
    }

    fn standalone_default_tabs_erased(&self) -> Vec<(String, PluginRoute)> {
        self.0
            .standalone_default_tabs()
            .into_iter()
            .filter_map(|(title, r)| Some((title, self.encode_route(&r)?)))
            .collect()
    }

    fn sidebar_header_actions(&self) -> Vec<PluginHeaderAction> {
        self.0.sidebar_header_actions()
    }

    fn on_header_action_erased(
        &mut self,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_header_action(action_id, ctx);
        self.map_outcome(out)
    }

    fn on_session_tree_loaded_erased(&mut self, tabs: &[(TabId, &PluginRoute, TabBadge, bool)]) {
        let decoded: Vec<(TabId, P::Route, TabBadge, bool)> = tabs
            .iter()
            .filter_map(|(tid, r, badge, is_priv)| {
                Some((*tid, r.decode_payload::<P::Route>()?, badge.clone(), *is_priv))
            })
            .collect();
        self.0.on_session_tree_loaded(&decoded);
    }

    fn sync_open_tree_erased(
        &mut self,
        tabs: &[(TabId, &PluginRoute, &str, TabBadge, bool, bool)],
        containers: &[(TabId, &str, Vec<(TabId, &PluginRoute, &str, bool)>, bool, bool)],
    ) {
        let decoded_tabs: Vec<OpenPluginTab<P::Route>> = tabs
            .iter()
            .filter_map(|(tid, r, title, badge, is_priv, is_act)| {
                Some(OpenPluginTab {
                    tab_id: *tid,
                    route: r.decode_payload::<P::Route>()?,
                    title: (*title).to_string(),
                    badge: badge.clone(),
                    is_private: *is_priv,
                    is_active: *is_act,
                })
            })
            .collect();
        let decoded_containers: Vec<OpenPluginContainer<P::Route>> = containers
            .iter()
            .map(|(cid, title, children, is_priv, is_act)| OpenPluginContainer {
                container_id: *cid,
                title: (*title).to_string(),
                child_routes: children
                    .iter()
                    .filter_map(|(tid, r, ctitle, cpriv)| {
                        Some((
                            *tid,
                            r.decode_payload::<P::Route>()?,
                            (*ctitle).to_string(),
                            *cpriv,
                        ))
                    })
                    .collect(),
                is_private: *is_priv,
                is_active: *is_act,
            })
            .collect();
        self.0.sync_open_tree(&decoded_tabs, &decoded_containers);
    }

    fn on_tab_activated_erased(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(typed) = route.decode_payload::<P::Route>() else {
            return PluginOutcome::none();
        };
        let out = self.0.on_tab_activated(tab_id, &typed, is_private);
        self.map_outcome(out)
    }

    fn on_tab_opened_background_erased(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(typed) = route.decode_payload::<P::Route>() else {
            return PluginOutcome::none();
        };
        let out = self.0.on_tab_opened_background(tab_id, &typed, is_private);
        self.map_outcome(out)
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.0.on_tab_stashed(tab_id, is_private);
    }

    fn on_tab_restored_erased(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(typed) = route.decode_payload::<P::Route>() else {
            return PluginOutcome::none();
        };
        let out = self.0.on_tab_restored(tab_id, &typed, is_private);
        self.map_outcome(out)
    }

    fn on_closed_tabs_pruned(&mut self, retained_closed_ids: &HashSet<TabId>) {
        self.0.on_closed_tabs_pruned(retained_closed_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.0.on_all_private_closed();
    }

    fn on_container_activated_erased(
        &mut self,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let decoded: Vec<(TabId, P::Route)> = descendants
            .iter()
            .filter_map(|(tid, r)| Some((*tid, r.decode_payload::<P::Route>()?)))
            .collect();
        let out = self
            .0
            .on_container_activated(container_id, &decoded, is_private);
        self.map_outcome(out)
    }

    fn on_container_children_changed_erased(
        &mut self,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let decoded: Vec<(TabId, P::Route)> = descendants
            .iter()
            .filter_map(|(tid, r)| Some((*tid, r.decode_payload::<P::Route>()?)))
            .collect();
        let out = self
            .0
            .on_container_children_changed(container_id, &decoded, is_private);
        self.map_outcome(out)
    }

    fn update_erased(
        &mut self,
        ctx: PluginUpdateContext,
        payload: Box<dyn DynPluginMessage>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        if let Ok(typed) = payload.into_any().downcast::<P::Message>() {
            let out = self.0.update(ctx, *typed);
            self.map_outcome(out)
        } else {
            PluginOutcome::none()
        }
    }

    fn view_erased<'a>(
        &'a self,
        tab_id: TabId,
        route: &PluginRoute,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        let p = ctx.palette;
        let Some(typed) = route.decode_payload::<P::Route>() else {
            return container(
                text(format!("Invalid route payload for '{}'", self.0.id()))
                    .size(14)
                    .color(p.danger),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .boxed();
        };
        let pid = self.0.id();
        self.0
            .view(tab_id, &typed, ctx)
            .map(move |m| RouterMessage {
                plugin_id: pid.to_string(),
                payload: Box::new(m),
            })
            .boxed()
    }

    fn supports_custom_container(&self) -> bool {
        self.0.supports_custom_container()
    }

    fn view_container_erased<'a>(
        &'a self,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        let decoded: Vec<(TabId, P::Route)> = descendants
            .iter()
            .filter_map(|(tid, r)| Some((*tid, r.decode_payload::<P::Route>()?)))
            .collect();
        let pid = self.0.id();
        self.0
            .view_container(container_id, &decoded, ctx)
            .map(|el| {
                el.map(move |m| RouterMessage {
                    plugin_id: pid.to_string(),
                    payload: Box::new(m),
                })
                .boxed()
            })
    }

    fn feed_items_erased(&self, tab_id: TabId, route: &PluginRoute) -> Vec<FeedItem> {
        let Some(typed) = route.decode_payload::<P::Route>() else {
            return Vec::new();
        };
        self.0.feed_items(tab_id, &typed)
    }

    fn view_overlay_erased<'a>(
        &'a self,
        window_id: Option<iced::window::Id>,
        active_tab: Option<TabId>,
        window_size: iced::Size,
        palette: AppPalette,
    ) -> Option<Element<'a, RouterMessage>> {
        let pid = self.0.id();
        self.0
            .view_overlay(window_id, active_tab, window_size, palette)
            .map(|el| {
                el.map(move |m| RouterMessage {
                    plugin_id: pid.to_string(),
                    payload: Box::new(m),
                })
                .boxed()
            })
    }

    fn view_auxiliary_window_erased<'a>(
        &'a self,
        aux_key: &str,
        window_id: iced::window::Id,
        window_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage> {
        let pid = self.0.id();
        self.0
            .view_auxiliary_window(aux_key, window_id, window_size, palette)
            .map(move |m| RouterMessage {
                plugin_id: pid.to_string(),
                payload: Box::new(m),
            })
            .boxed()
    }

    fn auxiliary_window_title(&self, aux_key: &str) -> String {
        self.0.auxiliary_window_title(aux_key)
    }

    fn on_auxiliary_window_resized_erased(
        &mut self,
        aux_key: &str,
        width: f32,
        height: f32,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_auxiliary_window_resized(aux_key, width, height);
        self.map_outcome(out)
    }

    fn on_auxiliary_window_moved_erased(
        &mut self,
        aux_key: &str,
        pos: iced::Point,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_auxiliary_window_moved(aux_key, pos);
        self.map_outcome(out)
    }

    fn on_auxiliary_window_close_requested_erased(
        &mut self,
        aux_key: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_auxiliary_window_close_requested(aux_key);
        self.map_outcome(out)
    }

    fn on_window_resized(
        &mut self,
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
    ) {
        self.0
            .on_window_resized(active_tab, content_width, content_height);
    }

    fn on_file_dropped_erased(
        &mut self,
        window_id: iced::window::Id,
        active_tab: Option<TabId>,
        path: PathBuf,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_file_dropped(window_id, active_tab, path);
        self.map_outcome(out)
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        self.0.keybind_specs()
    }

    fn on_keybind_action_erased(
        &mut self,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_keybind_action(action_id, ctx);
        self.map_outcome(out)
    }

    fn on_raw_key_press_erased(
        &mut self,
        input: &KeyPressInput,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        self.0
            .on_raw_key_press(input, is_input_focused, ctx)
            .map(|out| self.map_outcome(out))
    }

    fn on_close_overlay_erased(
        &mut self,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        self.0
            .on_close_overlay(is_input_focused, ctx)
            .map(|out| self.map_outcome(out))
    }

    fn on_mouse_nav_erased(
        &mut self,
        forward: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        self.0
            .on_mouse_nav(forward, ctx)
            .map(|out| self.map_outcome(out))
    }

    fn search_status(&self, tab_id: TabId, query: &str) -> SearchStatus {
        self.0.search_status(tab_id, query)
    }

    fn on_search_query_changed_erased(
        &mut self,
        tab_id: TabId,
        query: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_search_query_changed(tab_id, query);
        self.map_outcome(out)
    }

    fn on_search_step_erased(
        &mut self,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_search_step(tab_id, forward, query);
        self.map_outcome(out)
    }

    fn on_search_toggle_highlight_erased(
        &mut self,
        tab_id: TabId,
        enabled: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_search_toggle_highlight(tab_id, enabled);
        self.map_outcome(out)
    }

    fn on_search_closed_erased(
        &mut self,
        tab_id: TabId,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out = self.0.on_search_closed(tab_id);
        self.map_outcome(out)
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        self.0.settings_sections()
    }

    fn view_settings_section_erased<'a>(
        &'a self,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage> {
        let pid = self.0.id();
        self.0
            .view_settings_section(section_id, viewport_size, palette)
            .map(move |m| RouterMessage {
                plugin_id: pid.to_string(),
                payload: Box::new(m),
            })
            .boxed()
    }

    fn subscription_erased(
        &self,
        open_tabs: &[(TabId, &PluginRoute, TabBadge, bool)],
    ) -> Subscription<RouterMessage> {
        let decoded: Vec<(TabId, P::Route, TabBadge, bool)> = open_tabs
            .iter()
            .filter_map(|(tid, r, badge, is_priv)| {
                Some((*tid, r.decode_payload::<P::Route>()?, badge.clone(), *is_priv))
            })
            .collect();
        self.0
            .subscription(&decoded)
            .with(self.0.id())
            .map(|(pid, m)| RouterMessage {
                plugin_id: pid.to_string(),
                payload: Box::new(m),
            })
    }
}

struct PluginEntry {
    plugin: Box<dyn ErasedViewPlugin>,
    compiled_keybinds: CompiledPluginKeybinds,
}

/// Dynamic multi-plugin dispatcher owned by [`crate::shell::BrowserShell`].
/// Routes URLs in configured priority order, isolates per-plugin settings and keybindings,
/// and supports typed downcast inspection (`plugin::<P>` / `plugin_mut::<P>`) for tests and CLI.
#[derive(Default)]
pub struct ViewRouter {
    entries: Vec<PluginEntry>,
    initial_routes: Vec<(Option<usize>, String, PluginRoute)>,
}

impl ViewRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_plugin<P: ViewPlugin>(&mut self, plugin: P) {
        let specs = plugin.keybind_specs();
        let empty_overrides = HashMap::new();
        let compiled = CompiledPluginKeybinds::compile(&specs, &empty_overrides);
        self.entries.push(PluginEntry {
            plugin: Box::new(PluginWrapper(plugin)),
            compiled_keybinds: compiled,
        });
    }

    pub fn with_plugin<P: ViewPlugin>(mut self, plugin: P) -> Self {
        self.register_plugin(plugin);
        self
    }

    pub fn with_initial_tab(mut self, parent_idx: Option<usize>, route: PluginRoute) -> Self {
        let title = route.title.clone();
        self.initial_routes.push((parent_idx, title, route));
        self
    }

    pub fn with_initial_typed_tab<P: ViewPlugin>(
        mut self,
        plugin_id: &str,
        parent_idx: Option<usize>,
        route: &P::Route,
    ) -> Self {
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id)
            && let Some(encoded) = entry.plugin.encode_typed_any_route(route)
        {
            let title = encoded.title.clone();
            self.initial_routes.push((parent_idx, title, encoded));
        }
        self
    }

    pub fn encode_route<P: ViewPlugin>(&self, plugin_id: &str, route: &P::Route) -> Option<PluginRoute> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry.plugin.encode_typed_any_route(route)
    }

    pub fn plugin<P: ViewPlugin>(&self, plugin_id: &str) -> Option<&P> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.inner_any().downcast_ref::<P>())
    }

    pub fn plugin_mut<P: ViewPlugin>(&mut self, plugin_id: &str) -> Option<&mut P> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.inner_any_mut().downcast_mut::<P>())
    }

    pub fn registered_ids(&self) -> Vec<&'static str> {
        self.entries.iter().map(|e| e.plugin.id()).collect()
    }

    pub fn plugin_name(&self, plugin_id: &str) -> Option<&'static str> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.name())
    }

    pub fn is_plugin_enabled(
        &self,
        plugin_id: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> bool {
        if plugin_id == SYSTEM_PLUGIN_ID || is_standalone {
            return true;
        }
        shell_settings.is_plugin_enabled(plugin_id)
    }

    pub fn init_all(
        &mut self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) -> Task<RouterMessage> {
        self.recompile_plugin_keybinds(shell_settings);
        let mut tasks = Vec::new();
        for entry in &mut self.entries {
            let ctx = profile.plugin_context(entry.plugin.id());
            tasks.push(entry.plugin.init_from_disk(&ctx));
        }
        Task::batch(tasks)
    }

    pub fn save_plugin_settings(&self, plugin_id: &str, profile: &ShellProfile) {
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id) {
            let ctx = profile.plugin_context(plugin_id);
            entry.plugin.save_settings_to_disk(&ctx);
        }
    }

    /// Rebinds every registered plugin to updated `profile` paths (`config_dir` / `data_dir`)
    /// and persists each plugin's active configuration to `<new_config_dir>/plugins/<id>.json`.
    pub fn rebind_profile(&mut self, profile: &ShellProfile) {
        for entry in &mut self.entries {
            let ctx = profile.plugin_context(entry.plugin.id());
            entry.plugin.on_profile_paths_changed(&ctx);
            entry.plugin.save_settings_to_disk(&ctx);
        }
    }

    /// Exports portable JSON settings for every registered plugin.
    pub fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        let mut map = HashMap::new();
        for entry in &self.entries {
            if let Some(val) = entry.plugin.export_settings_value() {
                map.insert(entry.plugin.id().to_string(), val);
            }
        }
        map
    }

    /// Validates and applies imported settings for all registered plugins present in `plugins`,
    /// ignoring unknown/uncompiled plugin keys gracefully and persisting updated `<id>.json` files.
    pub fn import_all_plugin_settings(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
    ) -> Result<usize, String> {
        for entry in &self.entries {
            if let Some(val) = plugins.get(entry.plugin.id()) {
                entry.plugin.validate_settings_value(val)?;
            }
        }
        let mut applied = 0usize;
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            if let Some(val) = plugins.get(pid) {
                let ctx = profile.plugin_context(pid);
                entry.plugin.import_settings_value(val, &ctx)?;
                applied += 1;
            }
        }
        Ok(applied)
    }

    /// Restores factory-default settings across all registered plugins and writes `<id>.json` to disk.
    pub fn reset_all_plugin_settings(&mut self, profile: &ShellProfile) {
        for entry in &mut self.entries {
            let ctx = profile.plugin_context(entry.plugin.id());
            entry.plugin.reset_settings_to_default(&ctx);
        }
    }

    /// Restores factory-default settings for a single registered plugin and writes `<id>.json` to disk.
    pub fn reset_plugin_settings(&mut self, plugin_id: &str, profile: &ShellProfile) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return false;
        };
        let ctx = profile.plugin_context(plugin_id);
        entry.plugin.reset_settings_to_default(&ctx);
        true
    }

    /// Returns `(plugin_id, plugin_name)` when `active_section` refers to an enabled plugin section.
    pub fn active_plugin_for_settings_section<'a>(
        &'a self,
        active_section: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(&'a str, &'a str)> {
        let pid = active_section
            .split_once(':')
            .map(|(p, _)| p)
            .unwrap_or(active_section);
        let entry = self.entries.iter().find(|e| e.plugin.id() == pid)?;
        if !self.is_plugin_enabled(pid, shell_settings, is_standalone) {
            return None;
        }
        if entry.plugin.settings_sections().is_empty() {
            return None;
        }
        Some((entry.plugin.id(), entry.plugin.name()))
    }

    pub fn recompile_plugin_keybinds(&mut self, shell_settings: &ShellSettings) {
        let empty = HashMap::new();
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            let specs = entry.plugin.keybind_specs();
            let overrides = shell_settings.plugin_keybinds.get(pid).unwrap_or(&empty);
            entry.compiled_keybinds = CompiledPluginKeybinds::compile(&specs, overrides);
        }
    }

    pub fn compiled_keybinds_for(&self, plugin_id: &str) -> Option<&CompiledPluginKeybinds> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| &e.compiled_keybinds)
    }

    pub fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.keybind_specs())
            .unwrap_or_default()
    }

    pub fn keybind_collisions(
        &self,
        shell_compiled: &CompiledKeybinds<ShellCommand>,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<KeybindCollision> {
        let mut all = Vec::new();
        for entry in &self.entries {
            if !self.is_plugin_enabled(entry.plugin.id(), shell_settings, is_standalone) {
                continue;
            }
            all.extend(
                entry
                    .compiled_keybinds
                    .detect_shell_collisions(entry.plugin.id(), shell_compiled),
            );
        }
        all
    }

    pub fn settings_summaries(
        &self,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        let mut out = Vec::new();
        for pid in ordered {
            let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            let sections = entry
                .plugin
                .settings_sections()
                .into_iter()
                .map(|s| (s.id, s.label))
                .collect();
            out.push(PluginSettingsSummary {
                plugin_id: pid.clone(),
                plugin_name: entry.plugin.name().to_string(),
                description: entry.plugin.description().to_string(),
                enabled: self.is_plugin_enabled(&pid, shell_settings, is_standalone),
                sections,
                keybind_specs: entry.plugin.keybind_specs(),
            });
        }
        out
    }

    pub fn default_tree(&mut self, is_standalone: bool) -> TabTree<PluginRoute> {
        let mut tree = TabTree::new();
        if !self.initial_routes.is_empty() {
            let mut added_ids: Vec<TabId> = Vec::new();
            let initial = self.initial_routes.clone();
            for (parent_idx, title, route) in initial {
                let parent = parent_idx.and_then(|idx| added_ids.get(idx).copied());
                let id = tree.add_tab(parent, title, ShellTabKind::View(route));
                added_ids.push(id);
            }
            if let Some(&first) = added_ids.first() {
                tree.select_tab(first);
            }
            return tree;
        }

        if is_standalone
            && let Some(first_entry) = self.entries.first()
        {
            let defaults = first_entry.plugin.standalone_default_tabs_erased();
            if !defaults.is_empty() {
                let mut first_id = None;
                for (title, route) in defaults {
                    let id = tree.add_tab(None, title, ShellTabKind::View(route));
                    if first_id.is_none() {
                        first_id = Some(id);
                    }
                }
                if let Some(fid) = first_id {
                    tree.select_tab(fid);
                }
                return tree;
            }
        }

        tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        tree
    }

    pub fn parse_system_settings_url(input: &str) -> Option<PluginRoute> {
        let trimmed = input.trim();
        if trimmed.eq_ignore_ascii_case("bough://settings")
            || trimmed.eq_ignore_ascii_case("bough://settings/")
            || trimmed.eq_ignore_ascii_case("about:preferences")
            || trimmed.eq_ignore_ascii_case("about:settings")
        {
            return Some(PluginRoute::settings(None));
        }
        if let Some(rest) = trimmed.strip_prefix("bough://settings/") {
            let sec = rest.trim_matches('/');
            return Some(PluginRoute::settings(if sec.is_empty() {
                None
            } else {
                Some(sec)
            }));
        }
        None
    }

    pub fn parse_url(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(NavAction<PluginRoute>, Task<RouterMessage>)> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }

        if let Some(settings_route) = Self::parse_system_settings_url(trimmed) {
            return Some((
                NavAction::FocusOrOpen {
                    route: settings_route,
                    title: "Settings".to_string(),
                    focus: true,
                },
                Task::none(),
            ));
        }

        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, is_standalone) {
                continue;
            }
            let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            let same_plugin_active = active_route.filter(|r| r.plugin_id == pid);
            if let Some(res) = entry
                .plugin
                .parse_url_erased(trimmed, same_plugin_active, is_private)
            {
                return Some(res);
            }
        }
        None
    }

    pub fn routes_match(&self, a: &PluginRoute, b: &PluginRoute) -> bool {
        if a.is_settings() && b.is_settings() {
            return true;
        }
        if a.plugin_id != b.plugin_id {
            return false;
        }
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == a.plugin_id) {
            entry.plugin.routes_match_erased(a, b)
        } else {
            a == b
        }
    }

    pub fn header_buttons(
        &self,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        is_settings_active: bool,
    ) -> Vec<SidebarHeaderButton<RouterHeaderAction>> {
        let mut buttons = Vec::new();
        let reg_ids = self.registered_ids();
        let ordered = shell_settings.effective_plugin_order(&reg_ids);
        for pid in ordered {
            if !self.is_plugin_enabled(&pid, shell_settings, is_standalone) {
                continue;
            }
            let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == pid) else {
                continue;
            };
            for act in entry.plugin.sidebar_header_actions() {
                buttons.push(SidebarHeaderButton::Host(SidebarActionSpec {
                    icon: act.icon,
                    label: act.label,
                    is_active: act.is_active,
                    action: RouterHeaderAction::PluginAction {
                        plugin_id: pid.clone(),
                        action_id: act.action_id,
                    },
                }));
            }
        }
        buttons.push(SidebarHeaderButton::HistoryToggle);
        buttons.push(SidebarHeaderButton::Host(SidebarActionSpec {
            icon: "⚙".to_string(),
            label: "Settings".to_string(),
            is_active: is_settings_active,
            action: RouterHeaderAction::OpenSettings,
        }));
        buttons
    }

    pub fn on_plugin_header_action(
        &mut self,
        plugin_id: &str,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry.plugin.on_header_action_erased(action_id, ctx)
    }

    pub fn notify_session_tree_loaded(&mut self, tree: &TabTree<PluginRoute>) {
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            let mut matching: Vec<(TabId, &PluginRoute, TabBadge, bool)> = Vec::new();
            for (&tid, node) in &tree.nodes {
                if let ShellTabKind::View(route) = &node.kind
                    && route.plugin_id == pid
                {
                    let is_priv = tree.is_private_window || node.is_private;
                    matching.push((tid, route, node.badge.clone(), is_priv));
                }
            }
            if !matching.is_empty() {
                entry.plugin.on_session_tree_loaded_erased(&matching);
            }
        }
    }

    pub fn sync_open_trees(&mut self, trees: &[&TabTree<PluginRoute>]) {
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            let mut tabs = Vec::new();
            let mut containers = Vec::new();
            for tree in trees {
                for (&tid, node) in &tree.nodes {
                    let is_priv = tree.is_private_window || node.is_private;
                    let is_act = tree.active_tab_id == Some(tid);
                    match &node.kind {
                        ShellTabKind::View(r) if r.plugin_id == pid => {
                            tabs.push((
                                tid,
                                r,
                                node.title.as_str(),
                                node.badge.clone(),
                                is_priv,
                                is_act,
                            ));
                        }
                        ShellTabKind::Container => {
                            let mut desc = Vec::new();
                            collect_view_descendants(tree, tid, &mut desc);
                            let children: Vec<(TabId, &PluginRoute, &str, bool)> = desc
                                .into_iter()
                                .filter(|(_, r)| r.plugin_id == pid)
                                .map(|(ctid, cr)| {
                                    let cnode = tree.nodes.get(&ctid);
                                    let ctitle = cnode.map(|n| n.title.as_str()).unwrap_or("");
                                    let cpriv = tree.is_private_window
                                        || cnode.is_some_and(|n| n.is_private);
                                    (ctid, cr, ctitle, cpriv)
                                })
                                .collect();
                            containers.push((tid, node.title.as_str(), children, is_priv, is_act));
                        }
                        _ => {}
                    }
                }
            }
            entry.plugin.sync_open_tree_erased(&tabs, &containers);
        }
    }

    pub fn on_tab_activated(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        if route.plugin_id == SYSTEM_PLUGIN_ID
            || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
        {
            return PluginOutcome::none();
        }
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == route.plugin_id)
        else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_tab_activated_erased(tab_id, route, is_private)
    }

    pub fn on_tab_opened_background(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        if route.plugin_id == SYSTEM_PLUGIN_ID
            || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
        {
            return PluginOutcome::none();
        }
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == route.plugin_id)
        else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_tab_opened_background_erased(tab_id, route, is_private)
    }

    pub fn on_tab_stashed(&mut self, tab_id: TabId, plugin_id: &str, is_private: bool) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) {
            entry.plugin.on_tab_stashed(tab_id, is_private);
        }
    }

    pub fn on_tab_restored(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == route.plugin_id)
        else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_tab_restored_erased(tab_id, route, is_private)
    }

    pub fn on_closed_tabs_pruned(&mut self, retained_closed_ids: &HashSet<TabId>) {
        for entry in &mut self.entries {
            entry.plugin.on_closed_tabs_pruned(retained_closed_ids);
        }
    }

    pub fn on_all_private_closed(&mut self) {
        for entry in &mut self.entries {
            entry.plugin.on_all_private_closed();
        }
    }

    pub fn homogeneous_container_plugin<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
        container_id: TabId,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(&'static str, Vec<(TabId, &'a PluginRoute)>)> {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        if descendants.is_empty() {
            return None;
        }
        let first_pid = descendants[0].1.plugin_id.as_str();
        if first_pid == SYSTEM_PLUGIN_ID
            || !self.is_plugin_enabled(first_pid, shell_settings, is_standalone)
        {
            return None;
        }
        if descendants.iter().any(|(_, r)| r.plugin_id != first_pid) {
            return None;
        }
        let entry = self.entries.iter().find(|e| e.plugin.id() == first_pid)?;
        if !entry.plugin.supports_custom_container() {
            return None;
        }
        Some((entry.plugin.id(), descendants))
    }

    pub fn on_container_activated(
        &mut self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        is_private: bool,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        if descendants.is_empty() {
            return PluginOutcome::none();
        }
        let first_pid = descendants[0].1.plugin_id.clone();
        let is_homogeneous = first_pid != SYSTEM_PLUGIN_ID
            && self.is_plugin_enabled(&first_pid, shell_settings, is_standalone)
            && descendants.iter().all(|(_, r)| r.plugin_id == first_pid);
        if is_homogeneous
            && let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == first_pid)
            && entry.plugin.supports_custom_container()
        {
            return entry
                .plugin
                .on_container_activated_erased(container_id, &descendants, is_private);
        }

        let mut outcomes = Vec::new();
        for (tid, route) in descendants {
            if route.plugin_id == SYSTEM_PLUGIN_ID
                || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
            {
                continue;
            }
            let child_priv = is_private
                || tab_tree
                    .nodes
                    .get(&tid)
                    .is_some_and(|n| n.is_private);
            if let Some(entry) = self
                .entries
                .iter_mut()
                .find(|e| e.plugin.id() == route.plugin_id)
            {
                outcomes.push(
                    entry
                        .plugin
                        .on_tab_opened_background_erased(tid, route, child_priv),
                );
            }
        }
        batch_plugin_outcomes(outcomes)
    }

    pub fn on_container_children_changed(
        &mut self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        is_private: bool,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        let Some(first_pid) = descendants.first().map(|(_, r)| r.plugin_id.clone()) else {
            return PluginOutcome::none();
        };
        let is_homogeneous = first_pid != SYSTEM_PLUGIN_ID
            && self.is_plugin_enabled(&first_pid, shell_settings, is_standalone)
            && descendants.iter().all(|(_, r)| r.plugin_id == first_pid);
        if is_homogeneous
            && let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == first_pid)
            && entry.plugin.supports_custom_container()
        {
            return entry
                .plugin
                .on_container_children_changed_erased(container_id, &descendants, is_private);
        }

        let mut outcomes = Vec::new();
        for (tid, route) in descendants {
            if route.plugin_id == SYSTEM_PLUGIN_ID
                || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
            {
                continue;
            }
            let child_priv = is_private
                || tab_tree
                    .nodes
                    .get(&tid)
                    .is_some_and(|n| n.is_private);
            if let Some(entry) = self
                .entries
                .iter_mut()
                .find(|e| e.plugin.id() == route.plugin_id)
            {
                outcomes.push(
                    entry
                        .plugin
                        .on_tab_opened_background_erased(tid, route, child_priv),
                );
            }
        }
        batch_plugin_outcomes(outcomes)
    }

    pub fn collect_feed_items(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> (Vec<FeedItem>, usize) {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        let mut items = Vec::new();
        let mut unprojected_tabs = 0usize;
        for (tid, route) in descendants {
            if !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone) {
                unprojected_tabs += 1;
                continue;
            }
            if let Some(entry) = self
                .entries
                .iter()
                .find(|e| e.plugin.id() == route.plugin_id)
            {
                let tab_items = entry.plugin.feed_items_erased(tid, route);
                if tab_items.is_empty() {
                    unprojected_tabs += 1;
                } else {
                    items.extend(tab_items);
                }
            } else {
                unprojected_tabs += 1;
            }
        }
        (items, unprojected_tabs)
    }

    pub fn update_plugin(
        &mut self,
        ctx: PluginUpdateContext,
        msg: RouterMessage,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == msg.plugin_id)
        else {
            return PluginOutcome::none();
        };
        entry.plugin.update_erased(ctx, msg.payload)
    }

    pub fn view_route<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a PluginRoute,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        if let Some(entry) = self
            .entries
            .iter()
            .find(|e| e.plugin.id() == route.plugin_id)
        {
            entry.plugin.view_erased(tab_id, route, ctx)
        } else {
            let p = ctx.palette;
            container(
                text(format!("No plugin registered for '{}'", route.plugin_id))
                    .size(14)
                    .color(p.danger),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .boxed()
        }
    }

    pub fn view_custom_container<'a>(
        &'a self,
        plugin_id: &str,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry
            .plugin
            .view_container_erased(container_id, descendants, ctx)
    }

    pub fn view_overlays<'a>(
        &'a self,
        window_id: Option<iced::window::Id>,
        active_tab: Option<TabId>,
        window_size: iced::Size,
        palette: AppPalette,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<Element<'a, RouterMessage>> {
        let mut out = Vec::new();
        for entry in &self.entries {
            if !self.is_plugin_enabled(entry.plugin.id(), shell_settings, is_standalone) {
                continue;
            }
            if let Some(ov) =
                entry
                    .plugin
                    .view_overlay_erased(window_id, active_tab, window_size, palette)
            {
                out.push(ov);
            }
        }
        out
    }

    pub fn view_auxiliary_window<'a>(
        &'a self,
        plugin_id: &str,
        aux_key: &str,
        window_id: iced::window::Id,
        window_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage> {
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id) {
            entry
                .plugin
                .view_auxiliary_window_erased(aux_key, window_id, window_size, palette)
        } else {
            iced::widget::Space::new().boxed()
        }
    }

    pub fn auxiliary_window_title(&self, plugin_id: &str, aux_key: &str) -> String {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.auxiliary_window_title(aux_key))
            .unwrap_or_else(|| aux_key.to_string())
    }

    pub fn on_auxiliary_window_resized(
        &mut self,
        plugin_id: &str,
        aux_key: &str,
        width: f32,
        height: f32,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_auxiliary_window_resized_erased(aux_key, width, height)
    }

    pub fn on_auxiliary_window_moved(
        &mut self,
        plugin_id: &str,
        aux_key: &str,
        pos: iced::Point,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_auxiliary_window_moved_erased(aux_key, pos)
    }

    pub fn on_auxiliary_window_close_requested(
        &mut self,
        plugin_id: &str,
        aux_key: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_auxiliary_window_close_requested_erased(aux_key)
    }

    pub fn notify_window_resized(
        &mut self,
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
    ) {
        for entry in &mut self.entries {
            entry
                .plugin
                .on_window_resized(active_tab, content_width, content_height);
        }
    }

    pub fn on_file_dropped(
        &mut self,
        plugin_id: &str,
        window_id: iced::window::Id,
        active_tab: Option<TabId>,
        path: PathBuf,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_file_dropped_erased(window_id, active_tab, path)
    }

    pub fn on_keybind_action(
        &mut self,
        plugin_id: &str,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry.plugin.on_keybind_action_erased(action_id, ctx)
    }

    pub fn on_raw_key_press(
        &mut self,
        plugin_id: &str,
        input: &KeyPressInput,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let entry = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id)?;
        entry
            .plugin
            .on_raw_key_press_erased(input, is_input_focused, ctx)
    }

    pub fn on_close_overlay(
        &mut self,
        plugin_id: &str,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let entry = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id)?;
        entry.plugin.on_close_overlay_erased(is_input_focused, ctx)
    }

    pub fn on_mouse_nav(
        &mut self,
        plugin_id: &str,
        forward: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let entry = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id)?;
        entry.plugin.on_mouse_nav_erased(forward, ctx)
    }

    pub fn search_status(&self, plugin_id: &str, tab_id: TabId, query: &str) -> SearchStatus {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.search_status(tab_id, query))
            .unwrap_or_default()
    }

    pub fn on_search_query_changed(
        &mut self,
        plugin_id: &str,
        tab_id: TabId,
        query: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry.plugin.on_search_query_changed_erased(tab_id, query)
    }

    pub fn on_search_step(
        &mut self,
        plugin_id: &str,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry.plugin.on_search_step_erased(tab_id, forward, query)
    }

    pub fn on_search_toggle_highlight(
        &mut self,
        plugin_id: &str,
        tab_id: TabId,
        enabled: bool,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .on_search_toggle_highlight_erased(tab_id, enabled)
    }

    pub fn on_search_closed(
        &mut self,
        plugin_id: &str,
        tab_id: TabId,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry.plugin.on_search_closed_erased(tab_id)
    }

    pub fn view_plugin_settings_section<'a>(
        &'a self,
        active_section: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<Element<'a, RouterMessage>> {
        if let Some((pid, sec_id)) = active_section.split_once(':') {
            if !self.is_plugin_enabled(pid, shell_settings, is_standalone) {
                return None;
            }
            let entry = self.entries.iter().find(|e| e.plugin.id() == pid)?;
            return Some(
                entry
                    .plugin
                    .view_settings_section_erased(sec_id, viewport_size, palette),
            );
        }
        let entry = self
            .entries
            .iter()
            .find(|e| e.plugin.id() == active_section)?;
        if !self.is_plugin_enabled(active_section, shell_settings, is_standalone) {
            return None;
        }
        let first_sec = entry.plugin.settings_sections().into_iter().next()?;
        Some(
            entry
                .plugin
                .view_settings_section_erased(&first_sec.id, viewport_size, palette),
        )
    }

    pub fn subscription(
        &self,
        all_trees: &[&TabTree<PluginRoute>],
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Subscription<RouterMessage> {
        let mut subs = Vec::new();
        for entry in &self.entries {
            let pid = entry.plugin.id();
            if !self.is_plugin_enabled(pid, shell_settings, is_standalone) {
                continue;
            }
            let mut open_tabs = Vec::new();
            for tree in all_trees {
                for (&tid, node) in &tree.nodes {
                    if let ShellTabKind::View(route) = &node.kind
                        && route.plugin_id == pid
                    {
                        let is_priv = tree.is_private_window || node.is_private;
                        open_tabs.push((tid, route, node.badge.clone(), is_priv));
                    }
                }
            }
            subs.push(entry.plugin.subscription_erased(&open_tabs));
        }
        Subscription::batch(subs)
    }
}

pub fn collect_view_descendants<'a>(
    tab_tree: &'a TabTree<PluginRoute>,
    parent_id: TabId,
    out: &mut Vec<(TabId, &'a PluginRoute)>,
) {
    if let Some(node) = tab_tree.nodes.get(&parent_id) {
        for &child_id in &node.children {
            if let Some(child) = tab_tree.nodes.get(&child_id) {
                if let ShellTabKind::View(route) = &child.kind {
                    out.push((child_id, route));
                }
                collect_view_descendants(tab_tree, child_id, out);
            }
        }
    }
}

fn batch_plugin_outcomes(
    outcomes: Vec<PluginOutcome<PluginRoute, RouterMessage>>,
) -> PluginOutcome<PluginRoute, RouterMessage> {
    if outcomes.is_empty() {
        return PluginOutcome::none();
    }
    let mut merged = PluginOutcome::none();
    let mut tasks = Vec::with_capacity(outcomes.len());
    for out in outcomes {
        tasks.push(out.task);
        merged.nav_actions.extend(out.nav_actions);
        merged.cross_url_actions.extend(out.cross_url_actions);
        merged.badge_updates.extend(out.badge_updates);
        merged.title_updates.extend(out.title_updates);
        merged.route_updates.extend(out.route_updates);
        merged.shell_commands.extend(out.shell_commands);
        if merged.open_settings_section.is_none() {
            merged.open_settings_section = out.open_settings_section;
        }
        merged.aux_window_actions.extend(out.aux_window_actions);
        merged.save_settings |= out.save_settings;
        if out.clipboard_write.is_some() {
            merged.clipboard_write = out.clipboard_write;
        }
    }
    merged.task = Task::batch(tasks);
    merged
}
