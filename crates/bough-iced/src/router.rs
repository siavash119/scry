use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bough_core::{
    CompiledKeybinds, CompiledPluginKeybinds, FeedItem, KeybindCollision, NavAction,
    PluginCliSubcommand, PluginKeybindSpec, PluginTabStore, ShellCommand, ShellSettings,
    ShellTabKind, TabBadge, TabId, TabTree, WorkspaceEffects, format_shell_help,
};
use iced::widget::{container, text};
use iced::{Element, Length, Subscription, Task, Widget};

pub use bough_runtime::{
    DynPluginMessage, RouterHeaderAction, RouterMessage, collect_view_descendants,
};

use crate::dockable_panel::{DockablePanelContent, DockablePanelId, DockablePanelState};
use crate::media::MediaCache;
use crate::plugin::{
    CorePluginOutcome, CorePluginSnapshot, CorePluginStateRef, OpenPanelInfo, PluginCore,
    PluginEvent, PluginHeaderAction, PluginHeaderContext, PluginInputEvent, PluginOutcome,
    PluginRoute, PluginSettingsSection, PluginSnapshot, PluginStateRef, PluginTask,
    PluginTopology, PluginUpdateContext, PluginView, PluginViewContext, RegisteredPluginTypes,
    RenderedScreenshot, RouteInPlaceUpdate, SYSTEM_PLUGIN_ID, ViewEvent, ViewPlugin,
    clipboard_payload_to_iced,
};
use crate::profile::{PluginContext, ShellProfile};
use crate::search_bar::SearchStatus;
use crate::settings_form::{DeclarativeSettingsEvent, render_settings_section_spec};
use crate::settings_view::PluginSettingsSummary;
use crate::sidebar::{SidebarActionSpec, SidebarHeaderButton};
use crate::theme::AppPalette;
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

/// Explicit registration pair combining a [`PluginCore`] and a [`PluginView`].
pub struct PairedPlugin<C: PluginCore, V: PluginView<C>>(pub C, pub V);

impl<C: PluginCore, V: PluginView<C>> PairedPlugin<C, V> {
    pub fn new(core: C, view: V) -> Self {
        Self(core, view)
    }
}

/// Opaque type-erased plugin registration bundle produced by [`IntoRegisteredPlugin`].
pub struct RegisteredPluginBundle {
    plugin: Box<dyn ErasedViewPlugin>,
    keybind_specs: Vec<PluginKeybindSpec>,
}

impl RegisteredPluginBundle {
    pub fn from_core_and_view<C: PluginCore, V: PluginView<C>>(core: C, view: V) -> Self {
        let keybind_specs = core.keybind_specs();
        Self {
            plugin: Box::new(PairedPluginWrapper::new(core, view)),
            keybind_specs,
        }
    }

    pub fn from_legacy<P: ViewPlugin>(plugin: P) -> Self {
        let keybind_specs = plugin.keybind_specs();
        Self {
            plugin: Box::new(PluginWrapper::new(plugin)),
            keybind_specs,
        }
    }
}

/// Conversion trait accepted by [`ViewRouter::register_plugin`] and [`ViewRouter::with_plugin`].
pub trait IntoRegisteredPlugin {
    fn into_registered_plugin(self) -> RegisteredPluginBundle;
}

impl<P: ViewPlugin> IntoRegisteredPlugin for P {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_legacy(self)
    }
}

impl<C: PluginCore, V: PluginView<C>> IntoRegisteredPlugin for (C, V) {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self.0, self.1)
    }
}

impl<C: PluginCore, V: PluginView<C>> IntoRegisteredPlugin for PairedPlugin<C, V> {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self.0, self.1)
    }
}

fn plugin_task_to_iced<M: Send + 'static>(task: PluginTask<M>) -> Task<M> {
    let (ready, futures) = task.into_parts();
    let mut tasks = Vec::with_capacity(ready.len() + futures.len());
    for msg in ready {
        tasks.push(Task::done(msg));
    }
    for fut in futures {
        tasks.push(Task::future(fut));
    }
    Task::batch(tasks)
}

#[derive(Clone)]
struct TimerTickMapper<M> {
    plugin_id: &'static str,
    id: &'static str,
    on_tick: Arc<dyn Fn() -> M + Send + Sync>,
}

impl<M> std::hash::Hash for TimerTickMapper<M> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.plugin_id.hash(state);
        self.id.hash(state);
    }
}

fn map_timer_tick<M: Clone + std::fmt::Debug + Send + 'static>(
    (mapper, _instant): (TimerTickMapper<M>, std::time::Instant),
) -> RouterMessage {
    RouterMessage::new(mapper.plugin_id, (mapper.on_tick)())
}

#[derive(Clone)]
struct WakeupSubData<M> {
    plugin_id: &'static str,
    id: &'static str,
    notify: Arc<tokio::sync::Notify>,
    on_wake: Arc<dyn Fn() -> M + Send + Sync>,
}

impl<M> std::hash::Hash for WakeupSubData<M> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.plugin_id.hash(state);
        self.id.hash(state);
        Arc::as_ptr(&self.notify).hash(state);
    }
}

fn build_plugin_wakeup_stream<M: Clone + std::fmt::Debug + Send + 'static>(
    data: &WakeupSubData<M>,
) -> impl iced::futures::Stream<Item = RouterMessage> + use<M> {
    let pid = data.plugin_id;
    let notify = Arc::clone(&data.notify);
    let on_wake = Arc::clone(&data.on_wake);
    iced::stream::channel(
        32,
        move |mut output: iced::futures::channel::mpsc::Sender<RouterMessage>| async move {
            use iced::futures::SinkExt;
            loop {
                notify.notified().await;
                let msg = RouterMessage::new(pid, on_wake());
                if output.send(msg).await.is_err() {
                    break;
                }
            }
        },
    )
}

trait ErasedViewPlugin: Send + 'static {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn plugin_any(&self) -> &dyn Any;
    fn plugin_any_mut(&mut self) -> &mut dyn Any;
    fn view_any(&self) -> Option<&dyn Any>;
    fn view_any_mut(&mut self) -> Option<&mut dyn Any>;
    fn tabs_any(&self) -> &dyn Any;
    fn tabs_any_mut(&mut self) -> &mut dyn Any;
    fn plugin_and_tabs_any(&self) -> (&dyn Any, &dyn Any);
    fn plugin_and_tabs_any_mut(&mut self) -> (&mut dyn Any, &mut dyn Any);

    fn init_from_disk(&mut self, ctx: &PluginContext) -> Task<RouterMessage>;
    fn serialize_exported_settings(&self) -> Option<String>;
    fn export_settings_value(&self) -> Option<serde_json::Value>;
    fn validate_settings_value(&self, value: &serde_json::Value) -> Result<(), String>;
    fn apply_imported_settings_in_memory(&mut self, value: &serde_json::Value) -> Result<(), String>;
    fn apply_default_settings_in_memory(&mut self);

    fn encode_typed_any_route(&self, route_any: &dyn Any) -> Option<PluginRoute>;

    fn parse_url_erased(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
    ) -> Option<(NavAction<PluginRoute>, Task<RouterMessage>)>;

    fn routes_match_erased(&self, a: &PluginRoute, b: &PluginRoute) -> bool;
    fn standalone_default_tabs_erased(&self) -> Vec<(String, PluginRoute)>;
    fn sidebar_header_actions(&self, active_route: Option<&PluginRoute>) -> Vec<PluginHeaderAction>;
    fn sync_open_panels_erased(&mut self, panels: Vec<OpenPanelInfo>);
    fn open_panels(&self) -> &[OpenPanelInfo];
    fn keybind_specs(&self) -> Vec<PluginKeybindSpec>;
    fn settings_sections(&self) -> Vec<PluginSettingsSection>;

    fn sync_live_private_tabs(&mut self, live_private_ids: &HashSet<TabId>);
    fn stash_tab(&mut self, tab_id: TabId, is_private: bool);
    fn remove_tab(&mut self, tab_id: TabId);
    fn prune_closed(&mut self, retained_closed_ids: &HashSet<TabId>);
    fn purge_all_private(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn update_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        payload: Box<dyn DynPluginMessage>,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn dispatch_event_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        event: PluginEvent<PluginRoute>,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn dispatch_input_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>>;

    fn view_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage>;

    fn supports_custom_container(&self) -> bool;

    fn view_container_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>>;

    fn feed_items_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaCache,
    ) -> Vec<FeedItem>;

    fn is_panel_active_erased(
        &self,
        workspace: &ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &MediaCache,
    ) -> bool;

    #[allow(clippy::too_many_arguments)]
    fn view_panel_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &'a MediaCache,
        window_size: iced::Size,
        is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, RouterMessage>>;

    fn search_status(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        query: &str,
        media: &MediaCache,
    ) -> SearchStatus;

    fn view_settings_section_erased<'a>(
        &'a self,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage>;

    fn settings_text_area_text(&self, _area_id: &str) -> Option<String> {
        None
    }

    fn build_settings_text_area_event(
        &self,
        _section_id: &str,
        _area_id: &str,
        _action: iced::widget::text_editor::Action,
    ) -> Option<RouterMessage> {
        None
    }

    fn build_settings_path_browse_event(
        &self,
        _section_id: &str,
        _label: &str,
    ) -> Option<RouterMessage> {
        None
    }

    fn render_screenshot_erased(
        &mut self,
        _workspace: &ShellWorkspace,
        _tab_id: Option<TabId>,
        _payload: &(dyn Any + Send + Sync),
        _media: &MediaCache,
        _palette: AppPalette,
    ) -> Result<RenderedScreenshot, String> {
        Err("Screenshot rasterizer not implemented for this view".to_string())
    }

    fn subscription_erased(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaCache,
    ) -> Subscription<RouterMessage>;

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand];
    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32>;
}

// =========================================================================
// Paired `(PluginCore, PluginView)` Adapter
// =========================================================================

struct PairedPluginWrapper<C: PluginCore, V: PluginView<C>> {
    core: C,
    view: V,
    tabs: PluginTabStore<C::TabState>,
    last_routes: HashMap<TabId, C::Route>,
    open_panels_cache: Vec<OpenPanelInfo>,
    settings_text_areas: HashMap<String, (String, iced::widget::text_editor::Content)>,
    empty_editor_content: iced::widget::text_editor::Content,
}

impl<C: PluginCore, V: PluginView<C>> PairedPluginWrapper<C, V> {
    fn new(core: C, view: V) -> Self {
        let mut wrapper = Self {
            core,
            view,
            tabs: PluginTabStore::new(),
            last_routes: HashMap::new(),
            open_panels_cache: Vec::new(),
            settings_text_areas: HashMap::new(),
            empty_editor_content: iced::widget::text_editor::Content::new(),
        };
        wrapper.sync_settings_text_areas();
        wrapper
    }

    fn sync_settings_text_areas(&mut self) {
        use bough_runtime::SettingsControlSpec;

        for sec in self.core.settings_sections() {
            let spec = self.core.settings_section_spec(&sec.id);
            for ctrl in spec.iter_controls() {
                if let SettingsControlSpec::TextArea { id, value, .. } = ctrl {
                    let needs_reset = match self.settings_text_areas.get(id) {
                        Some((last_val, _)) => last_val != value,
                        None => true,
                    };
                    if needs_reset {
                        self.settings_text_areas.insert(
                            id.clone(),
                            (
                                value.clone(),
                                iced::widget::text_editor::Content::with_text(value),
                            ),
                        );
                    }
                }
            }
        }
    }

    fn topology<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        active_tab: Option<TabId>,
    ) -> PluginTopology<'a, C::Route> {
        PluginTopology::new(
            workspace,
            self.core.id(),
            active_tab,
            &self.open_panels_cache,
        )
    }

    fn iced_snapshot<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        active_tab: Option<TabId>,
        media: &'a MediaCache,
    ) -> PluginSnapshot<'a, C::Route, C::TabState> {
        PluginSnapshot {
            tabs: &self.tabs,
            topology: self.topology(workspace, active_tab),
            media,
        }
    }

    fn core_snapshot<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        active_tab: Option<TabId>,
        media: &'a MediaCache,
    ) -> CorePluginSnapshot<'a, C::Route, C::TabState> {
        CorePluginSnapshot {
            tabs: &self.tabs,
            topology: self.topology(workspace, active_tab),
            media: media.store(),
        }
    }

    fn encode_route(&self, r: &C::Route) -> Option<PluginRoute> {
        PluginRoute::from_typed(self.core.id(), self.core.route_meta(r), r)
    }

    fn map_nav(&self, nav: NavAction<C::Route>) -> Option<NavAction<PluginRoute>> {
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

    fn map_core_outcome(
        &self,
        outcome: CorePluginOutcome<C::Route, C::Message>,
        view_task: Task<ViewEvent<C::Message, V::ViewMessage>>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let pid = self.core.id();
        let core_task = plugin_task_to_iced(outcome.tasks).map(move |m| RouterMessage::new(pid, m));
        let mapped_view_task = view_task.map(move |ev| RouterMessage::new(pid, ev));
        let nav_actions = outcome
            .nav_actions
            .into_iter()
            .filter_map(|(src, nav)| Some((src, self.map_nav(nav)?)))
            .collect();
        let mut route_updates = Vec::with_capacity(outcome.route_updates.len());
        for upd in outcome.route_updates {
            if let Some(encoded) = self.encode_route(&upd.route) {
                route_updates.push(RouteInPlaceUpdate {
                    tab_id: upd.tab_id,
                    route: encoded,
                    new_title: upd.new_title,
                    record_history: upd.record_history,
                });
            }
        }
        PluginOutcome {
            task: Task::batch(vec![core_task, mapped_view_task]),
            focus_cycle: outcome.focus_cycle,
            focus_target: outcome.focus_target,
            clipboard_write: outcome.clipboard_write.and_then(clipboard_payload_to_iced),
            clipboard_reads: outcome
                .clipboard_reads
                .into_iter()
                .map(|r| r.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            file_dialogs: outcome
                .file_dialogs
                .into_iter()
                .map(|d| d.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            screenshot_requests: outcome
                .screenshot_requests
                .into_iter()
                .map(|s| s.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            nav_actions,
            cross_url_actions: outcome.cross_url_actions,
            badge_updates: outcome.badge_updates,
            title_updates: outcome.title_updates,
            route_updates,
            shell_commands: outcome.shell_commands,
            open_settings_section: outcome.open_settings_section,
            settings_status: outcome.settings_status,
            panel_actions: outcome.panel_actions,
            save_settings: outcome.save_settings,
        }
    }

    fn run_core_message(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        msg: C::Message,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let core_ctx = ctx.to_core_context();
        let out = {
            let topology = PluginTopology::new(
                workspace,
                self.core.id(),
                core_ctx.active_tab,
                &self.open_panels_cache,
            );
            let state = CorePluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media: media.store_mut(),
            };
            self.core.update(core_ctx, state, msg)
        };
        self.sync_settings_text_areas();
        let view_task = {
            let topology = PluginTopology::new(
                workspace,
                self.core.id(),
                core_ctx.active_tab,
                &self.open_panels_cache,
            );
            let iced_state = PluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media,
            };
            self.view
                .on_core_outcome(&self.core, core_ctx, iced_state, &out.scroll_intents)
        };
        self.map_core_outcome(out, view_task)
    }

    fn decode_event(&self, event: PluginEvent<PluginRoute>) -> Option<PluginEvent<C::Route>> {
        match event {
            PluginEvent::ProfilePathsChanged(ctx) => Some(PluginEvent::ProfilePathsChanged(ctx)),
            PluginEvent::SessionTreeLoaded(items) => {
                let decoded = items
                    .into_iter()
                    .filter_map(|(tid, r, b, priv_flag)| {
                        Some((tid, r.decode_payload::<C::Route>()?, b, priv_flag))
                    })
                    .collect();
                Some(PluginEvent::SessionTreeLoaded(decoded))
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => Some(PluginEvent::TabActivated {
                tab_id,
                route: route.decode_payload::<C::Route>()?,
                is_private,
            }),
            PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            } => Some(PluginEvent::TabOpenedBackground {
                tab_id,
                route: route.decode_payload::<C::Route>()?,
                is_private,
            }),
            PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => Some(PluginEvent::TabRestored {
                tab_id,
                route: route.decode_payload::<C::Route>()?,
                is_private,
            }),
            PluginEvent::AllPrivateClosed => Some(PluginEvent::AllPrivateClosed),
            PluginEvent::ContainerActivated {
                container_id,
                descendants,
                is_private,
            } => {
                let decoded = descendants
                    .into_iter()
                    .filter_map(|(tid, r)| Some((tid, r.decode_payload::<C::Route>()?)))
                    .collect();
                Some(PluginEvent::ContainerActivated {
                    container_id,
                    descendants: decoded,
                    is_private,
                })
            }
            PluginEvent::ContainerChildrenChanged {
                container_id,
                descendants,
                is_private,
            } => {
                let decoded = descendants
                    .into_iter()
                    .filter_map(|(tid, r)| Some((tid, r.decode_payload::<C::Route>()?)))
                    .collect();
                Some(PluginEvent::ContainerChildrenChanged {
                    container_id,
                    descendants: decoded,
                    is_private,
                })
            }
            PluginEvent::HeaderAction(act) => Some(PluginEvent::HeaderAction(act)),
            PluginEvent::KeybindAction(act) => Some(PluginEvent::KeybindAction(act)),
            PluginEvent::WindowResized {
                active_tab,
                content_width,
                content_height,
            } => Some(PluginEvent::WindowResized {
                active_tab,
                content_width,
                content_height,
            }),
            PluginEvent::FileDropped {
                window_id,
                active_tab,
                path,
            } => Some(PluginEvent::FileDropped {
                window_id,
                active_tab,
                path,
            }),
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                Some(PluginEvent::SearchQueryChanged { tab_id, query })
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => Some(PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            }),
            PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
                Some(PluginEvent::SearchToggleHighlight { tab_id, enabled })
            }
            PluginEvent::SearchClosed { tab_id } => Some(PluginEvent::SearchClosed { tab_id }),
            PluginEvent::PanelClosed {
                panel_key,
                target_tab,
            } => Some(PluginEvent::PanelClosed {
                panel_key,
                target_tab,
            }),
            PluginEvent::PanelPinChanged {
                panel_key,
                pinned_tab_id,
            } => Some(PluginEvent::PanelPinChanged {
                panel_key,
                pinned_tab_id,
            }),
        }
    }
}

impl<C: PluginCore, V: PluginView<C>> ErasedViewPlugin for PairedPluginWrapper<C, V> {
    fn id(&self) -> &'static str {
        self.core.id()
    }

    fn name(&self) -> &'static str {
        self.core.name()
    }

    fn description(&self) -> &'static str {
        self.core.description()
    }

    fn plugin_any(&self) -> &dyn Any {
        &self.core
    }

    fn plugin_any_mut(&mut self) -> &mut dyn Any {
        &mut self.core
    }

    fn view_any(&self) -> Option<&dyn Any> {
        Some(&self.view)
    }

    fn view_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(&mut self.view)
    }

    fn tabs_any(&self) -> &dyn Any {
        &self.tabs
    }

    fn tabs_any_mut(&mut self) -> &mut dyn Any {
        &mut self.tabs
    }

    fn plugin_and_tabs_any(&self) -> (&dyn Any, &dyn Any) {
        (&self.core, &self.tabs)
    }

    fn plugin_and_tabs_any_mut(&mut self) -> (&mut dyn Any, &mut dyn Any) {
        (&mut self.core, &mut self.tabs)
    }

    fn init_from_disk(&mut self, ctx: &PluginContext) -> Task<RouterMessage> {
        let loaded = std::fs::read_to_string(&ctx.config_file)
            .ok()
            .and_then(|s| serde_json::from_str::<C::Settings>(&s).ok())
            .unwrap_or_else(|| self.core.settings());
        let pid = self.core.id();
        let task = self.core.init(ctx, loaded, &mut self.tabs);
        self.view.on_init(&self.core, &self.tabs);
        self.sync_settings_text_areas();
        plugin_task_to_iced(task).map(move |m| RouterMessage::new(pid, m))
    }

    fn serialize_exported_settings(&self) -> Option<String> {
        serde_json::to_string_pretty(&self.core.export_settings()).ok()
    }

    fn export_settings_value(&self) -> Option<serde_json::Value> {
        serde_json::to_value(self.core.export_settings()).ok()
    }

    fn validate_settings_value(&self, value: &serde_json::Value) -> Result<(), String> {
        serde_json::from_value::<C::Settings>(value.clone())
            .map(|_| ())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.core.id()))
    }

    fn apply_imported_settings_in_memory(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let parsed: C::Settings = serde_json::from_value(value.clone())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.core.id()))?;
        self.core.apply_settings(parsed, &mut self.tabs);
        self.view.on_settings_changed(&self.core, &self.tabs);
        self.sync_settings_text_areas();
        Ok(())
    }

    fn apply_default_settings_in_memory(&mut self) {
        self.core
            .apply_settings(C::Settings::default(), &mut self.tabs);
        self.view.on_settings_changed(&self.core, &self.tabs);
        self.sync_settings_text_areas();
    }

    fn encode_typed_any_route(&self, route_any: &dyn Any) -> Option<PluginRoute> {
        let typed = route_any.downcast_ref::<C::Route>()?;
        self.encode_route(typed)
    }

    fn parse_url_erased(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
    ) -> Option<(NavAction<PluginRoute>, Task<RouterMessage>)> {
        let decoded_active = active_route.and_then(|r| r.typed::<C::Route>());
        let (nav, task) = self.core.parse_url(input, decoded_active, is_private)?;
        let mapped_nav = self.map_nav(nav)?;
        let pid = self.core.id();
        let mapped_task = plugin_task_to_iced(task).map(move |m| RouterMessage::new(pid, m));
        Some((mapped_nav, mapped_task))
    }

    fn routes_match_erased(&self, a: &PluginRoute, b: &PluginRoute) -> bool {
        match (a.typed::<C::Route>(), b.typed::<C::Route>()) {
            (Some(ra), Some(rb)) => self.core.routes_match(ra, rb),
            _ => a == b,
        }
    }

    fn standalone_default_tabs_erased(&self) -> Vec<(String, PluginRoute)> {
        self.core
            .standalone_default_tabs()
            .into_iter()
            .filter_map(|(title, r)| Some((title, self.encode_route(&r)?)))
            .collect()
    }

    fn sidebar_header_actions(&self, active_route: Option<&PluginRoute>) -> Vec<PluginHeaderAction> {
        let filtered = active_route.filter(|r| r.plugin_id == self.core.id());
        self.core
            .sidebar_header_actions(PluginHeaderContext::new(&self.open_panels_cache, filtered))
    }

    fn sync_open_panels_erased(&mut self, panels: Vec<OpenPanelInfo>) {
        self.open_panels_cache = panels;
    }

    fn open_panels(&self) -> &[OpenPanelInfo] {
        &self.open_panels_cache
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        self.core.keybind_specs()
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        self.core.settings_sections()
    }

    fn sync_live_private_tabs(&mut self, live_private_ids: &HashSet<TabId>) {
        self.tabs.sync_live_private_tabs(live_private_ids);
    }

    fn stash_tab(&mut self, tab_id: TabId, is_private: bool) {
        self.tabs.stash_tab(tab_id, is_private);
        self.view.on_tab_stashed(tab_id, is_private);
    }

    fn remove_tab(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
        self.last_routes.remove(&tab_id);
        self.view.on_tab_closed(tab_id);
    }

    fn prune_closed(&mut self, retained_closed_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_closed_ids);
        self.last_routes
            .retain(|id, _| self.tabs.contains_live(*id) || retained_closed_ids.contains(id));
        let mut retained = retained_closed_ids.clone();
        for (id, _) in self.tabs.iter_live() {
            retained.insert(id);
        }
        self.view.on_prune_closed(&retained);
    }

    fn purge_all_private(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        self.tabs.purge_all_private();
        self.last_routes
            .retain(|id, _| self.tabs.contains_live(*id) || self.tabs.contains_stashed(*id));
        self.view.on_all_private_closed();
        let core_ctx = ctx.to_core_context();
        let out = {
            let topology = PluginTopology::new(
                workspace,
                self.core.id(),
                core_ctx.active_tab,
                &self.open_panels_cache,
            );
            let state = CorePluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media: media.store_mut(),
            };
            self.core
                .on_event(core_ctx, state, PluginEvent::AllPrivateClosed)
        };
        self.sync_settings_text_areas();
        self.map_core_outcome(out, Task::none())
    }

    fn update_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        payload: Box<dyn DynPluginMessage>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let any_box = payload.into_any();
        let any_box = match any_box.downcast::<C::Message>() {
            Ok(msg) => return self.run_core_message(workspace, ctx, media, *msg),
            Err(rem) => rem,
        };
        let any_box = match any_box.downcast::<ViewEvent<C::Message, V::ViewMessage>>() {
            Ok(ev) => {
                return match *ev {
                    ViewEvent::Core(m) => self.run_core_message(workspace, ctx, media, m),
                    ViewEvent::View(vmsg) => {
                        let pid = self.core.id();
                        let core_ctx = ctx.to_core_context();
                        let (maybe_core_out, view_task) = {
                            let topology = PluginTopology::new(
                                workspace,
                                pid,
                                core_ctx.active_tab,
                                &self.open_panels_cache,
                            );
                            let iced_state = PluginStateRef {
                                tabs: &mut self.tabs,
                                topology,
                                media,
                            };
                            self.view
                                .handle_view_message(&mut self.core, core_ctx, iced_state, vmsg)
                        };
                        self.sync_settings_text_areas();
                        if let Some(core_out) = maybe_core_out {
                            let extra_view_task = {
                                let topology = PluginTopology::new(
                                    workspace,
                                    pid,
                                    core_ctx.active_tab,
                                    &self.open_panels_cache,
                                );
                                let iced_state = PluginStateRef {
                                    tabs: &mut self.tabs,
                                    topology,
                                    media,
                                };
                                self.view.on_core_outcome(
                                    &self.core,
                                    core_ctx,
                                    iced_state,
                                    &core_out.scroll_intents,
                                )
                            };
                            self.map_core_outcome(
                                core_out,
                                Task::batch(vec![view_task, extra_view_task]),
                            )
                        } else {
                            PluginOutcome::from_task(
                                view_task.map(move |e| RouterMessage::new(pid, e)),
                            )
                        }
                    }
                };
            }
            Err(rem) => rem,
        };
        if let Ok(settings_ev) = any_box.downcast::<DeclarativeSettingsEvent<C::Message>>() {
            return match *settings_ev {
                DeclarativeSettingsEvent::Plugin(m) => {
                    self.run_core_message(workspace, ctx, media, m)
                }
                DeclarativeSettingsEvent::TextAreaAction {
                    id,
                    action,
                    on_change,
                } => {
                    let is_edit = action.is_edit();
                    let entry = self.settings_text_areas.entry(id).or_insert_with(|| {
                        (String::new(), iced::widget::text_editor::Content::new())
                    });
                    entry.1.perform(action);
                    if is_edit {
                        let new_text = entry.1.text();
                        entry.0 = new_text.clone();
                        let msg = on_change(new_text);
                        self.run_core_message(workspace, ctx, media, msg)
                    } else {
                        PluginOutcome::none()
                    }
                }
                DeclarativeSettingsEvent::BrowseDialog(dlg) => {
                    let pid = self.core.id();
                    let mut out = PluginOutcome::none();
                    out.file_dialogs
                        .push(dlg.map(move |m| RouterMessage::new(pid, m)));
                    out
                }
            };
        }
        PluginOutcome::none()
    }

    fn dispatch_event_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        event: PluginEvent<PluginRoute>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(typed_event) = self.decode_event(event) else {
            return PluginOutcome::none();
        };

        match &typed_event {
            PluginEvent::SessionTreeLoaded(items) => {
                for &(tab_id, ref route, _, is_private) in items {
                    self.tabs.entry_or_default(tab_id, is_private);
                    self.last_routes.insert(tab_id, route.clone());
                }
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            }
            | PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            } => {
                let reset = self
                    .last_routes
                    .get(tab_id)
                    .is_some_and(|prev| !self.core.routes_match(prev, route));
                self.tabs.activate_or_open(*tab_id, *is_private, reset);
                if reset {
                    self.view.on_tab_reset(*tab_id);
                }
                self.last_routes.insert(*tab_id, route.clone());
            }
            PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => {
                self.tabs.restore_tab(*tab_id, *is_private);
                self.last_routes.insert(*tab_id, route.clone());
            }
            PluginEvent::AllPrivateClosed => {
                self.tabs.purge_all_private();
                self.last_routes.retain(|id, _| {
                    self.tabs.contains_live(*id) || self.tabs.contains_stashed(*id)
                });
                self.view.on_all_private_closed();
            }
            _ => {}
        }

        let core_ctx = ctx.to_core_context();
        let out = {
            let topology = PluginTopology::new(
                workspace,
                self.core.id(),
                core_ctx.active_tab,
                &self.open_panels_cache,
            );
            let state = CorePluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media: media.store_mut(),
            };
            self.core.on_event(core_ctx, state, typed_event.clone())
        };
        self.sync_settings_text_areas();
        let view_task = {
            let topology = PluginTopology::new(
                workspace,
                self.core.id(),
                core_ctx.active_tab,
                &self.open_panels_cache,
            );
            let iced_state = PluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media,
            };
            self.view.on_core_event(
                &self.core,
                core_ctx,
                iced_state,
                &typed_event,
                &out.scroll_intents,
            )
        };
        self.map_core_outcome(out, view_task)
    }

    fn dispatch_input_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let core_ctx = ctx.to_core_context();
        let out = {
            let topology = PluginTopology::new(
                workspace,
                self.core.id(),
                core_ctx.active_tab,
                &self.open_panels_cache,
            );
            let state = CorePluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media: media.store_mut(),
            };
            self.core.on_input(core_ctx, state, input)?
        };
        self.sync_settings_text_areas();
        let view_task = {
            let topology = PluginTopology::new(
                workspace,
                self.core.id(),
                core_ctx.active_tab,
                &self.open_panels_cache,
            );
            let iced_state = PluginStateRef {
                tabs: &mut self.tabs,
                topology,
                media,
            };
            self.view
                .on_core_outcome(&self.core, core_ctx, iced_state, &out.scroll_intents)
        };
        Some(self.map_core_outcome(out, view_task))
    }

    fn view_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        let p = ctx.palette;
        let Some(typed) = route.typed::<C::Route>() else {
            return container(
                text(format!("Invalid route payload for '{}'", self.core.id()))
                    .size(14)
                    .color(p.danger),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .boxed();
        };
        let pid = self.core.id();
        let snap = self.iced_snapshot(workspace, Some(tab_id), media);
        self.view
            .view(&self.core, tab_id, typed, snap, ctx)
            .map(move |ev| RouterMessage::new(pid, ev))
            .boxed()
    }

    fn supports_custom_container(&self) -> bool {
        self.view.supports_custom_container_view(&self.core)
    }

    fn view_container_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        let decoded: Vec<(TabId, C::Route)> = descendants
            .iter()
            .filter_map(|(tid, r)| Some((*tid, r.decode_payload::<C::Route>()?)))
            .collect();
        let pid = self.core.id();
        let snap = self.iced_snapshot(workspace, Some(container_id), media);
        self.view
            .view_container(&self.core, container_id, &decoded, snap, ctx)
            .map(|el| el.map(move |ev| RouterMessage::new(pid, ev)).boxed())
    }

    fn feed_items_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaCache,
    ) -> Vec<FeedItem> {
        let Some(typed) = route.typed::<C::Route>() else {
            return Vec::new();
        };
        self.core
            .feed_items(tab_id, typed, self.core_snapshot(workspace, Some(tab_id), media))
    }

    fn is_panel_active_erased(
        &self,
        workspace: &ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &MediaCache,
    ) -> bool {
        self.core.is_panel_active(
            panel_key,
            target_tab,
            self.core_snapshot(workspace, target_tab, media),
        )
    }

    fn view_panel_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &'a MediaCache,
        window_size: iced::Size,
        is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, RouterMessage>> {
        let pid = self.core.id();
        let snap = self.iced_snapshot(workspace, target_tab, media);
        self.view
            .view_panel(
                &self.core,
                panel_key,
                target_tab,
                snap,
                window_size,
                is_detached,
                palette,
            )
            .map(|content| content.map(move |ev| RouterMessage::new(pid, ev)))
    }

    fn search_status(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        query: &str,
        media: &MediaCache,
    ) -> SearchStatus {
        self.core
            .search_status(tab_id, query, self.core_snapshot(workspace, Some(tab_id), media))
    }

    fn view_settings_section_erased<'a>(
        &'a self,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage> {
        let pid = self.core.id();
        let spec = self.core.settings_section_spec(section_id);
        render_settings_section_spec(
            spec,
            &self.settings_text_areas,
            &self.empty_editor_content,
            viewport_size,
            &palette,
        )
        .map(move |ev| RouterMessage::new(pid, ev))
        .boxed()
    }

    fn settings_text_area_text(&self, area_id: &str) -> Option<String> {
        self.settings_text_areas
            .get(area_id)
            .map(|(_, content)| content.text())
    }

    fn build_settings_text_area_event(
        &self,
        section_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Option<RouterMessage> {
        use bough_runtime::SettingsControlSpec;
        let spec = self.core.settings_section_spec(section_id);
        let ctrl = spec.find_text_area(area_id)?;
        if let SettingsControlSpec::TextArea { id, on_change, .. } = ctrl {
            Some(RouterMessage::new(
                self.core.id(),
                DeclarativeSettingsEvent::TextAreaAction {
                    id: id.clone(),
                    action,
                    on_change: Arc::clone(on_change),
                },
            ))
        } else {
            None
        }
    }

    fn build_settings_path_browse_event(
        &self,
        section_id: &str,
        label: &str,
    ) -> Option<RouterMessage> {
        use bough_runtime::SettingsControlSpec;
        let spec = self.core.settings_section_spec(section_id);
        for ctrl in spec.iter_controls() {
            if let SettingsControlSpec::PathRow(data) = ctrl
                && data.label == label
            {
                if let Some(ref dlg) = data.browse_dialog {
                    return Some(RouterMessage::new(
                        self.core.id(),
                        DeclarativeSettingsEvent::<C::Message>::BrowseDialog(dlg.clone()),
                    ));
                }
                if let Some(ref msg) = data.on_browse {
                    return Some(RouterMessage::new(
                        self.core.id(),
                        DeclarativeSettingsEvent::Plugin(msg.clone()),
                    ));
                }
            }
        }
        None
    }

    fn render_screenshot_erased(
        &mut self,
        workspace: &ShellWorkspace,
        tab_id: Option<TabId>,
        payload: &(dyn Any + Send + Sync),
        media: &MediaCache,
        palette: AppPalette,
    ) -> Result<RenderedScreenshot, String> {
        let snap = PluginSnapshot {
            tabs: &self.tabs,
            topology: PluginTopology::new(
                workspace,
                self.core.id(),
                tab_id,
                &self.open_panels_cache,
            ),
            media,
        };
        self.view
            .render_screenshot(&self.core, tab_id, payload, snap, palette)
    }

    fn subscription_erased(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaCache,
    ) -> Subscription<RouterMessage> {
        let pid = self.core.id();
        let mut subs = Vec::new();
        let core_subs = self
            .core
            .subscriptions(self.core_snapshot(workspace, active_tab, media));
        for timer in core_subs.timers {
            subs.push(
                iced::time::every(timer.every)
                    .with(TimerTickMapper {
                        plugin_id: pid,
                        id: timer.id,
                        on_tick: timer.on_tick,
                    })
                    .map(map_timer_tick),
            );
        }
        for wakeup in core_subs.wakeups {
            subs.push(Subscription::run_with(
                WakeupSubData {
                    plugin_id: pid,
                    id: wakeup.id,
                    notify: wakeup.notify,
                    on_wake: wakeup.on_wake,
                },
                build_plugin_wakeup_stream,
            ));
        }
        subs.push(
            self.view
                .visual_subscription(&self.core, self.iced_snapshot(workspace, active_tab, media))
                .with(pid)
                .map(|(pid, ev)| RouterMessage::new(pid, ev)),
        );
        Subscription::batch(subs)
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        self.core.cli_subcommands()
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.core.execute_cli(ctx, subcommand, args)
    }
}

// =========================================================================
// Legacy `ViewPlugin` Wrapper
// =========================================================================

struct PluginWrapper<P: ViewPlugin> {
    plugin: P,
    tabs: PluginTabStore<P::TabState>,
    last_routes: HashMap<TabId, P::Route>,
    open_panels_cache: Vec<OpenPanelInfo>,
    settings_text_areas: HashMap<String, (String, iced::widget::text_editor::Content)>,
    empty_editor_content: iced::widget::text_editor::Content,
}

impl<P: ViewPlugin> PluginWrapper<P> {
    fn new(plugin: P) -> Self {
        let mut wrapper = Self {
            plugin,
            tabs: PluginTabStore::new(),
            last_routes: HashMap::new(),
            open_panels_cache: Vec::new(),
            settings_text_areas: HashMap::new(),
            empty_editor_content: iced::widget::text_editor::Content::new(),
        };
        wrapper.sync_settings_text_areas();
        wrapper
    }

    fn sync_settings_text_areas(&mut self) {
        use bough_runtime::SettingsControlSpec;

        for sec in self.plugin.settings_sections() {
            let Some(spec) = self.plugin.settings_section_spec(&sec.id) else {
                continue;
            };
            for ctrl in spec.iter_controls() {
                if let SettingsControlSpec::TextArea { id, value, .. } = ctrl {
                    let needs_reset = match self.settings_text_areas.get(id) {
                        Some((last_val, _)) => last_val != value,
                        None => true,
                    };
                    if needs_reset {
                        self.settings_text_areas.insert(
                            id.clone(),
                            (
                                value.clone(),
                                iced::widget::text_editor::Content::with_text(value),
                            ),
                        );
                    }
                }
            }
        }
    }

    fn run_plugin_message(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        msg: P::Message,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let topology = PluginTopology::new(
            workspace,
            self.plugin.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let out = self.plugin.update(ctx, state, msg);
        self.sync_settings_text_areas();
        self.map_outcome(out)
    }

    fn topology<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        active_tab: Option<TabId>,
    ) -> PluginTopology<'a, P::Route> {
        PluginTopology::new(
            workspace,
            self.plugin.id(),
            active_tab,
            &self.open_panels_cache,
        )
    }

    fn snapshot<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        active_tab: Option<TabId>,
        media: &'a MediaCache,
    ) -> PluginSnapshot<'a, P::Route, P::TabState> {
        PluginSnapshot {
            tabs: &self.tabs,
            topology: self.topology(workspace, active_tab),
            media,
        }
    }

    fn encode_route(&self, r: &P::Route) -> Option<PluginRoute> {
        PluginRoute::from_typed(self.plugin.id(), self.plugin.route_meta(r), r)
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
        &mut self,
        outcome: PluginOutcome<P::Route, P::Message>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let pid = self.plugin.id();
        let nav_actions = outcome
            .nav_actions
            .into_iter()
            .filter_map(|(src, nav)| Some((src, self.map_nav(nav)?)))
            .collect();
        let mut route_updates = Vec::with_capacity(outcome.route_updates.len());
        for upd in outcome.route_updates {
            if let Some(encoded) = self.encode_route(&upd.route) {
                route_updates.push(RouteInPlaceUpdate {
                    tab_id: upd.tab_id,
                    route: encoded,
                    new_title: upd.new_title,
                    record_history: upd.record_history,
                });
            }
        }

        PluginOutcome {
            task: outcome.task.map(move |m| RouterMessage::new(pid, m)),
            focus_cycle: outcome.focus_cycle,
            focus_target: outcome.focus_target,
            clipboard_write: outcome.clipboard_write,
            clipboard_reads: outcome
                .clipboard_reads
                .into_iter()
                .map(|r| r.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            file_dialogs: outcome
                .file_dialogs
                .into_iter()
                .map(|d| d.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            screenshot_requests: outcome
                .screenshot_requests
                .into_iter()
                .map(|s| s.map(move |m| RouterMessage::new(pid, m)))
                .collect(),
            nav_actions,
            cross_url_actions: outcome.cross_url_actions,
            badge_updates: outcome.badge_updates,
            title_updates: outcome.title_updates,
            route_updates,
            shell_commands: outcome.shell_commands,
            open_settings_section: outcome.open_settings_section,
            settings_status: outcome.settings_status,
            panel_actions: outcome.panel_actions,
            save_settings: outcome.save_settings,
        }
    }

    fn decode_event(&self, event: PluginEvent<PluginRoute>) -> Option<PluginEvent<P::Route>> {
        match event {
            PluginEvent::ProfilePathsChanged(ctx) => Some(PluginEvent::ProfilePathsChanged(ctx)),
            PluginEvent::SessionTreeLoaded(items) => {
                let decoded = items
                    .into_iter()
                    .filter_map(|(tid, r, b, priv_flag)| {
                        Some((tid, r.decode_payload::<P::Route>()?, b, priv_flag))
                    })
                    .collect();
                Some(PluginEvent::SessionTreeLoaded(decoded))
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => Some(PluginEvent::TabActivated {
                tab_id,
                route: route.decode_payload::<P::Route>()?,
                is_private,
            }),
            PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            } => Some(PluginEvent::TabOpenedBackground {
                tab_id,
                route: route.decode_payload::<P::Route>()?,
                is_private,
            }),
            PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => Some(PluginEvent::TabRestored {
                tab_id,
                route: route.decode_payload::<P::Route>()?,
                is_private,
            }),
            PluginEvent::AllPrivateClosed => Some(PluginEvent::AllPrivateClosed),
            PluginEvent::ContainerActivated {
                container_id,
                descendants,
                is_private,
            } => {
                let decoded = descendants
                    .into_iter()
                    .filter_map(|(tid, r)| Some((tid, r.decode_payload::<P::Route>()?)))
                    .collect();
                Some(PluginEvent::ContainerActivated {
                    container_id,
                    descendants: decoded,
                    is_private,
                })
            }
            PluginEvent::ContainerChildrenChanged {
                container_id,
                descendants,
                is_private,
            } => {
                let decoded = descendants
                    .into_iter()
                    .filter_map(|(tid, r)| Some((tid, r.decode_payload::<P::Route>()?)))
                    .collect();
                Some(PluginEvent::ContainerChildrenChanged {
                    container_id,
                    descendants: decoded,
                    is_private,
                })
            }
            PluginEvent::HeaderAction(act) => Some(PluginEvent::HeaderAction(act)),
            PluginEvent::KeybindAction(act) => Some(PluginEvent::KeybindAction(act)),
            PluginEvent::WindowResized {
                active_tab,
                content_width,
                content_height,
            } => Some(PluginEvent::WindowResized {
                active_tab,
                content_width,
                content_height,
            }),
            PluginEvent::FileDropped {
                window_id,
                active_tab,
                path,
            } => Some(PluginEvent::FileDropped {
                window_id,
                active_tab,
                path,
            }),
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                Some(PluginEvent::SearchQueryChanged { tab_id, query })
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => Some(PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            }),
            PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
                Some(PluginEvent::SearchToggleHighlight { tab_id, enabled })
            }
            PluginEvent::SearchClosed { tab_id } => Some(PluginEvent::SearchClosed { tab_id }),
            PluginEvent::PanelClosed {
                panel_key,
                target_tab,
            } => Some(PluginEvent::PanelClosed {
                panel_key,
                target_tab,
            }),
            PluginEvent::PanelPinChanged {
                panel_key,
                pinned_tab_id,
            } => Some(PluginEvent::PanelPinChanged {
                panel_key,
                pinned_tab_id,
            }),
        }
    }
}

impl<P: ViewPlugin> ErasedViewPlugin for PluginWrapper<P> {
    fn id(&self) -> &'static str {
        self.plugin.id()
    }

    fn name(&self) -> &'static str {
        self.plugin.name()
    }

    fn description(&self) -> &'static str {
        self.plugin.description()
    }

    fn plugin_any(&self) -> &dyn Any {
        &self.plugin
    }

    fn plugin_any_mut(&mut self) -> &mut dyn Any {
        &mut self.plugin
    }

    fn view_any(&self) -> Option<&dyn Any> {
        None
    }

    fn view_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }

    fn tabs_any(&self) -> &dyn Any {
        &self.tabs
    }

    fn tabs_any_mut(&mut self) -> &mut dyn Any {
        &mut self.tabs
    }

    fn plugin_and_tabs_any(&self) -> (&dyn Any, &dyn Any) {
        (&self.plugin, &self.tabs)
    }

    fn plugin_and_tabs_any_mut(&mut self) -> (&mut dyn Any, &mut dyn Any) {
        (&mut self.plugin, &mut self.tabs)
    }

    fn init_from_disk(&mut self, ctx: &PluginContext) -> Task<RouterMessage> {
        let loaded = std::fs::read_to_string(&ctx.config_file)
            .ok()
            .and_then(|s| serde_json::from_str::<P::Settings>(&s).ok())
            .unwrap_or_else(|| self.plugin.settings());
        let pid = self.plugin.id();
        let task = self
            .plugin
            .init(ctx, loaded, &mut self.tabs)
            .map(move |m| RouterMessage::new(pid, m));
        self.sync_settings_text_areas();
        task
    }

    fn serialize_exported_settings(&self) -> Option<String> {
        serde_json::to_string_pretty(&self.plugin.export_settings()).ok()
    }

    fn export_settings_value(&self) -> Option<serde_json::Value> {
        serde_json::to_value(self.plugin.export_settings()).ok()
    }

    fn validate_settings_value(&self, value: &serde_json::Value) -> Result<(), String> {
        serde_json::from_value::<P::Settings>(value.clone())
            .map(|_| ())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.plugin.id()))
    }

    fn apply_imported_settings_in_memory(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let parsed: P::Settings = serde_json::from_value(value.clone())
            .map_err(|e| format!("Invalid settings for plugin '{}': {e}", self.plugin.id()))?;
        self.plugin.apply_settings(parsed, &mut self.tabs);
        self.sync_settings_text_areas();
        Ok(())
    }

    fn apply_default_settings_in_memory(&mut self) {
        self.plugin
            .apply_settings(P::Settings::default(), &mut self.tabs);
        self.sync_settings_text_areas();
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
        let decoded_active = active_route.and_then(|r| r.typed::<P::Route>());
        let (nav, task) = self
            .plugin
            .parse_url(input, decoded_active, is_private)?;
        let mapped_nav = self.map_nav(nav)?;
        let pid = self.plugin.id();
        let mapped_task = task.map(move |m| RouterMessage::new(pid, m));
        Some((mapped_nav, mapped_task))
    }

    fn routes_match_erased(&self, a: &PluginRoute, b: &PluginRoute) -> bool {
        match (a.typed::<P::Route>(), b.typed::<P::Route>()) {
            (Some(ra), Some(rb)) => self.plugin.routes_match(ra, rb),
            _ => a == b,
        }
    }

    fn standalone_default_tabs_erased(&self) -> Vec<(String, PluginRoute)> {
        self.plugin
            .standalone_default_tabs()
            .into_iter()
            .filter_map(|(title, r)| Some((title, self.encode_route(&r)?)))
            .collect()
    }

    fn sidebar_header_actions(&self, active_route: Option<&PluginRoute>) -> Vec<PluginHeaderAction> {
        let filtered = active_route.filter(|r| r.plugin_id == self.plugin.id());
        self.plugin
            .sidebar_header_actions(PluginHeaderContext::new(&self.open_panels_cache, filtered))
    }

    fn sync_open_panels_erased(&mut self, panels: Vec<OpenPanelInfo>) {
        self.open_panels_cache = panels;
    }

    fn open_panels(&self) -> &[OpenPanelInfo] {
        &self.open_panels_cache
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        self.plugin.keybind_specs()
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        self.plugin.settings_sections()
    }

    fn sync_live_private_tabs(&mut self, live_private_ids: &HashSet<TabId>) {
        self.tabs.sync_live_private_tabs(live_private_ids);
    }

    fn stash_tab(&mut self, tab_id: TabId, is_private: bool) {
        self.tabs.stash_tab(tab_id, is_private);
        self.plugin.on_tab_stashed(tab_id, is_private);
    }

    fn remove_tab(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
        self.last_routes.remove(&tab_id);
        self.plugin.on_tab_closed(tab_id);
    }

    fn prune_closed(&mut self, retained_closed_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_closed_ids);
        self.last_routes
            .retain(|id, _| self.tabs.contains_live(*id) || retained_closed_ids.contains(id));
        let mut retained = retained_closed_ids.clone();
        for (id, _) in self.tabs.iter_live() {
            retained.insert(id);
        }
        self.plugin.on_prune_closed(&retained);
    }

    fn purge_all_private(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        self.tabs.purge_all_private();
        self.last_routes
            .retain(|id, _| self.tabs.contains_live(*id) || self.tabs.contains_stashed(*id));
        let topology = PluginTopology::new(
            workspace,
            self.plugin.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let out = self
            .plugin
            .on_event(ctx, state, PluginEvent::AllPrivateClosed);
        self.sync_settings_text_areas();
        self.map_outcome(out)
    }

    fn update_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        payload: Box<dyn DynPluginMessage>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let any_box = payload.into_any();
        let any_box = match any_box.downcast::<P::Message>() {
            Ok(typed_msg) => return self.run_plugin_message(workspace, ctx, media, *typed_msg),
            Err(rem) => rem,
        };
        if let Ok(settings_ev) = any_box.downcast::<DeclarativeSettingsEvent<P::Message>>() {
            return match *settings_ev {
                DeclarativeSettingsEvent::Plugin(m) => {
                    self.run_plugin_message(workspace, ctx, media, m)
                }
                DeclarativeSettingsEvent::TextAreaAction {
                    id,
                    action,
                    on_change,
                } => {
                    let is_edit = action.is_edit();
                    let entry = self.settings_text_areas.entry(id).or_insert_with(|| {
                        (String::new(), iced::widget::text_editor::Content::new())
                    });
                    entry.1.perform(action);
                    if is_edit {
                        let new_text = entry.1.text();
                        entry.0 = new_text.clone();
                        let msg = on_change(new_text);
                        self.run_plugin_message(workspace, ctx, media, msg)
                    } else {
                        PluginOutcome::none()
                    }
                }
                DeclarativeSettingsEvent::BrowseDialog(dlg) => {
                    let pid = self.plugin.id();
                    let mut out = PluginOutcome::none();
                    out.file_dialogs
                        .push(dlg.map(move |m| RouterMessage::new(pid, m)));
                    out
                }
            };
        }
        PluginOutcome::none()
    }

    fn dispatch_event_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        event: PluginEvent<PluginRoute>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(typed_event) = self.decode_event(event) else {
            return PluginOutcome::none();
        };

        match &typed_event {
            PluginEvent::SessionTreeLoaded(items) => {
                for &(tab_id, ref route, _, is_private) in items {
                    self.tabs.entry_or_default(tab_id, is_private);
                    self.last_routes.insert(tab_id, route.clone());
                }
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            }
            | PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            } => {
                let reset = self
                    .last_routes
                    .get(tab_id)
                    .is_some_and(|prev| !self.plugin.routes_match(prev, route));
                self.tabs.activate_or_open(*tab_id, *is_private, reset);
                if reset {
                    self.plugin.on_tab_reset(*tab_id);
                }
                self.last_routes.insert(*tab_id, route.clone());
            }
            PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => {
                self.tabs.restore_tab(*tab_id, *is_private);
                self.last_routes.insert(*tab_id, route.clone());
            }
            PluginEvent::AllPrivateClosed => {
                self.tabs.purge_all_private();
                self.last_routes.retain(|id, _| {
                    self.tabs.contains_live(*id) || self.tabs.contains_stashed(*id)
                });
            }
            _ => {}
        }

        let topology = PluginTopology::new(
            workspace,
            self.plugin.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let out = self.plugin.on_event(ctx, state, typed_event);
        self.sync_settings_text_areas();
        self.map_outcome(out)
    }

    fn dispatch_input_erased(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let topology = PluginTopology::new(
            workspace,
            self.plugin.id(),
            ctx.active_tab,
            &self.open_panels_cache,
        );
        let state = PluginStateRef {
            tabs: &mut self.tabs,
            topology,
            media,
        };
        let out = self.plugin.on_input(ctx, state, input)?;
        self.sync_settings_text_areas();
        Some(self.map_outcome(out))
    }

    fn view_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        let p = ctx.palette;
        let Some(typed) = route.typed::<P::Route>() else {
            return container(
                text(format!("Invalid route payload for '{}'", self.plugin.id()))
                    .size(14)
                    .color(p.danger),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .boxed();
        };
        let pid = self.plugin.id();
        let snap = self.snapshot(workspace, Some(tab_id), media);
        self.plugin
            .view(tab_id, typed, snap, ctx)
            .map(move |m| RouterMessage::new(pid, m))
            .boxed()
    }

    fn supports_custom_container(&self) -> bool {
        self.plugin.supports_custom_container()
    }

    fn view_container_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        let decoded: Vec<(TabId, P::Route)> = descendants
            .iter()
            .filter_map(|(tid, r)| Some((*tid, r.decode_payload::<P::Route>()?)))
            .collect();
        let pid = self.plugin.id();
        let snap = self.snapshot(workspace, Some(container_id), media);
        self.plugin
            .view_container(container_id, &decoded, snap, ctx)
            .map(|el| el.map(move |m| RouterMessage::new(pid, m)).boxed())
    }

    fn feed_items_erased(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        route: &PluginRoute,
        media: &MediaCache,
    ) -> Vec<FeedItem> {
        let Some(typed) = route.typed::<P::Route>() else {
            return Vec::new();
        };
        self.plugin
            .feed_items(tab_id, typed, self.snapshot(workspace, Some(tab_id), media))
    }

    fn is_panel_active_erased(
        &self,
        workspace: &ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &MediaCache,
    ) -> bool {
        self.plugin.is_panel_active(
            panel_key,
            target_tab,
            self.snapshot(workspace, target_tab, media),
        )
    }

    fn view_panel_erased<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &'a MediaCache,
        window_size: iced::Size,
        is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, RouterMessage>> {
        let pid = self.plugin.id();
        let snap = self.snapshot(workspace, target_tab, media);
        self.plugin
            .view_panel(panel_key, target_tab, snap, window_size, is_detached, palette)
            .map(|content| content.map(move |m| RouterMessage::new(pid, m)))
    }

    fn search_status(
        &self,
        workspace: &ShellWorkspace,
        tab_id: TabId,
        query: &str,
        media: &MediaCache,
    ) -> SearchStatus {
        self.plugin
            .search_status(tab_id, query, self.snapshot(workspace, Some(tab_id), media))
    }

    fn view_settings_section_erased<'a>(
        &'a self,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage> {
        let pid = self.plugin.id();
        if let Some(spec) = self.plugin.settings_section_spec(section_id) {
            return render_settings_section_spec(
                spec,
                &self.settings_text_areas,
                &self.empty_editor_content,
                viewport_size,
                &palette,
            )
            .map(move |ev| RouterMessage::new(pid, ev))
            .boxed();
        }
        self.plugin
            .view_settings_section(section_id, viewport_size, palette)
            .map(move |m| RouterMessage::new(pid, m))
            .boxed()
    }

    fn settings_text_area_text(&self, area_id: &str) -> Option<String> {
        self.settings_text_areas
            .get(area_id)
            .map(|(_, content)| content.text())
    }

    fn build_settings_text_area_event(
        &self,
        section_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Option<RouterMessage> {
        use bough_runtime::SettingsControlSpec;
        let spec = self.plugin.settings_section_spec(section_id)?;
        let ctrl = spec.find_text_area(area_id)?;
        if let SettingsControlSpec::TextArea { id, on_change, .. } = ctrl {
            Some(RouterMessage::new(
                self.plugin.id(),
                DeclarativeSettingsEvent::TextAreaAction {
                    id: id.clone(),
                    action,
                    on_change: Arc::clone(on_change),
                },
            ))
        } else {
            None
        }
    }

    fn build_settings_path_browse_event(
        &self,
        section_id: &str,
        label: &str,
    ) -> Option<RouterMessage> {
        use bough_runtime::SettingsControlSpec;
        let spec = self.plugin.settings_section_spec(section_id)?;
        for ctrl in spec.iter_controls() {
            if let SettingsControlSpec::PathRow(data) = ctrl
                && data.label == label
            {
                if let Some(ref dlg) = data.browse_dialog {
                    return Some(RouterMessage::new(
                        self.plugin.id(),
                        DeclarativeSettingsEvent::<P::Message>::BrowseDialog(dlg.clone()),
                    ));
                }
                if let Some(ref msg) = data.on_browse {
                    return Some(RouterMessage::new(
                        self.plugin.id(),
                        DeclarativeSettingsEvent::Plugin(msg.clone()),
                    ));
                }
            }
        }
        None
    }

    fn subscription_erased(
        &self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaCache,
    ) -> Subscription<RouterMessage> {
        self.plugin
            .subscription(self.snapshot(workspace, active_tab, media))
            .with(self.plugin.id())
            .map(|(pid, m)| RouterMessage::new(pid, m))
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        self.plugin.cli_subcommands()
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.plugin.execute_cli(ctx, subcommand, args)
    }
}

struct PluginEntry {
    plugin: Box<dyn ErasedViewPlugin>,
    compiled_keybinds: CompiledPluginKeybinds,
}

/// Dynamic multi-plugin dispatcher owned by [`crate::shell::BrowserShell`].
/// Hosts `(PluginCore, PluginView)` pairs alongside legacy [`ViewPlugin`]s.
#[derive(Default)]
pub struct ViewRouter {
    entries: Vec<PluginEntry>,
    initial_routes: Vec<(Option<usize>, String, PluginRoute)>,
}

impl ViewRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_plugin<R: IntoRegisteredPlugin>(&mut self, plugin: R) {
        let bundle = plugin.into_registered_plugin();
        let empty_overrides = HashMap::new();
        let compiled = CompiledPluginKeybinds::compile(&bundle.keybind_specs, &empty_overrides);
        self.entries.push(PluginEntry {
            plugin: bundle.plugin,
            compiled_keybinds: compiled,
        });
    }

    pub fn with_plugin<R: IntoRegisteredPlugin>(mut self, plugin: R) -> Self {
        self.register_plugin(plugin);
        self
    }

    pub fn register_core_with_view<C: PluginCore, V: PluginView<C>>(&mut self, core: C, view: V) {
        self.register_plugin(PairedPlugin::new(core, view));
    }

    pub fn with_core_and_view<C: PluginCore, V: PluginView<C>>(mut self, core: C, view: V) -> Self {
        self.register_core_with_view(core, view);
        self
    }

    pub fn with_initial_tab(mut self, parent_idx: Option<usize>, route: PluginRoute) -> Self {
        let title = route.title.clone();
        self.initial_routes.push((parent_idx, title, route));
        self
    }

    pub fn with_initial_typed_tab<P: RegisteredPluginTypes>(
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

    pub fn encode_route<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
        route: &P::Route,
    ) -> Option<PluginRoute> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry.plugin.encode_typed_any_route(route)
    }

    pub fn plugin<P: 'static>(&self, plugin_id: &str) -> Option<&P> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.plugin_any().downcast_ref::<P>())
    }

    pub fn plugin_mut<P: 'static>(&mut self, plugin_id: &str) -> Option<&mut P> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.plugin_any_mut().downcast_mut::<P>())
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.view_any())
            .and_then(|v| v.downcast_ref::<V>())
    }

    pub fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.view_any_mut())
            .and_then(|v| v.downcast_mut::<V>())
    }

    pub fn plugin_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<&PluginTabStore<P::TabState>> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| {
                e.plugin
                    .tabs_any()
                    .downcast_ref::<PluginTabStore<P::TabState>>()
            })
    }

    pub fn plugin_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<&mut PluginTabStore<P::TabState>> {
        self.entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| {
                e.plugin
                    .tabs_any_mut()
                    .downcast_mut::<PluginTabStore<P::TabState>>()
            })
    }

    pub fn plugin_with_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<(&P, &PluginTabStore<P::TabState>)> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        let (p_any, t_any) = entry.plugin.plugin_and_tabs_any();
        Some((
            p_any.downcast_ref::<P>()?,
            t_any.downcast_ref::<PluginTabStore<P::TabState>>()?,
        ))
    }

    pub fn plugin_with_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<(&mut P, &mut PluginTabStore<P::TabState>)> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)?;
        let (p_any, t_any) = entry.plugin.plugin_and_tabs_any_mut();
        Some((
            p_any.downcast_mut::<P>()?,
            t_any.downcast_mut::<PluginTabStore<P::TabState>>()?,
        ))
    }

    pub fn plugin_settings_text_area_text(
        &self,
        plugin_id: &str,
        area_id: &str,
    ) -> Option<String> {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .and_then(|e| e.plugin.settings_text_area_text(area_id))
    }

    pub(crate) fn build_settings_text_area_event(
        &self,
        plugin_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Option<RouterMessage> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        for sec in entry.plugin.settings_sections() {
            if let Some(ev) =
                entry
                    .plugin
                    .build_settings_text_area_event(&sec.id, area_id, action.clone())
            {
                return Some(ev);
            }
        }
        None
    }

    pub(crate) fn build_settings_path_browse_event(
        &self,
        plugin_id: &str,
        section_id: &str,
        label: &str,
    ) -> Option<RouterMessage> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry
            .plugin
            .build_settings_path_browse_event(section_id, label)
    }

    pub(crate) fn render_plugin_screenshot(
        &mut self,
        plugin_id: &str,
        workspace: &ShellWorkspace,
        tab_id: Option<TabId>,
        payload: &(dyn Any + Send + Sync),
        media: &MediaCache,
        palette: AppPalette,
    ) -> Result<RenderedScreenshot, String> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == plugin_id)
        else {
            return Err(format!("No plugin registered for '{plugin_id}'"));
        };
        entry
            .plugin
            .render_screenshot_erased(workspace, tab_id, payload, media, palette)
    }

    pub fn cli_subcommand_specs(&self) -> Vec<(&'static str, &'static [PluginCliSubcommand])> {
        self.entries
            .iter()
            .map(|e| (e.plugin.id(), e.plugin.cli_subcommands()))
            .collect()
    }

    pub fn format_help(&self, profile: &ShellProfile) -> String {
        let specs = self.cli_subcommand_specs();
        format_shell_help(
            &profile.app_id,
            &profile.app_name,
            profile.is_standalone,
            &specs,
        )
    }

    pub fn execute_plugin_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id) else {
            return Err(1);
        };
        let ctx = profile.plugin_context_for(plugin_id, shell_settings);
        entry.plugin.execute_cli(&ctx, subcommand, args)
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
            let ctx = profile.plugin_context_for(entry.plugin.id(), shell_settings);
            tasks.push(entry.plugin.init_from_disk(&ctx));
        }
        Task::batch(tasks)
    }

    pub fn save_plugin_settings(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) {
        self.save_plugin_settings_with_writer(
            plugin_id,
            profile,
            shell_settings,
            |path, json| {
                crate::profile::persist_file_nonblocking(
                    path.to_path_buf(),
                    json.to_string(),
                    profile.is_sandboxed,
                );
            },
        );
    }

    pub(crate) fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&std::path::Path, &str),
    ) {
        if let Some(entry) = self.entries.iter().find(|e| e.plugin.id() == plugin_id)
            && let Some(json) = entry.plugin.serialize_exported_settings()
        {
            let ctx = profile.plugin_context_for(plugin_id, shell_settings);
            write_file(&ctx.config_file, &json);
        }
    }

    pub fn rebind_profile(
        &mut self,
        workspace: &ShellWorkspace,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        persist_settings: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        self.rebind_profile_with_writer(
            workspace,
            profile,
            shell_settings,
            ctx,
            media,
            persist_settings,
            |path, json| {
                crate::profile::persist_file_nonblocking(
                    path.to_path_buf(),
                    json.to_string(),
                    profile.is_sandboxed,
                );
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn rebind_profile_with_writer(
        &mut self,
        workspace: &ShellWorkspace,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        persist_settings: bool,
        mut write_file: impl FnMut(&std::path::Path, &str),
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let mut outcomes = Vec::with_capacity(self.entries.len());
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            let pctx = profile.plugin_context_for(pid, shell_settings);
            let out = entry.plugin.dispatch_event_erased(
                workspace,
                ctx,
                media,
                PluginEvent::ProfilePathsChanged(Box::new(pctx.clone())),
            );
            if persist_settings && let Some(json) = entry.plugin.serialize_exported_settings() {
                write_file(&pctx.config_file, &json);
            }
            outcomes.push((pid.to_string(), out));
        }
        outcomes
    }

    pub fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        let mut map = HashMap::new();
        for entry in &self.entries {
            if let Some(val) = entry.plugin.export_settings_value() {
                map.insert(entry.plugin.id().to_string(), val);
            }
        }
        map
    }

    pub fn import_all_plugin_settings(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) -> Result<usize, String> {
        self.import_all_plugin_settings_with_writer(
            plugins,
            profile,
            shell_settings,
            |path, json| {
                crate::profile::persist_file_nonblocking(
                    path.to_path_buf(),
                    json.to_string(),
                    profile.is_sandboxed,
                );
            },
        )
    }

    pub(crate) fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&std::path::Path, &str),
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
                let ctx = profile.plugin_context_for(pid, shell_settings);
                entry.plugin.apply_imported_settings_in_memory(val)?;
                if let Some(json) = entry.plugin.serialize_exported_settings() {
                    write_file(&ctx.config_file, &json);
                }
                applied += 1;
            }
        }
        Ok(applied)
    }

    pub fn reset_all_plugin_settings(
        &mut self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) {
        self.reset_all_plugin_settings_with_writer(profile, shell_settings, |path, json| {
            crate::profile::persist_file_nonblocking(
                path.to_path_buf(),
                json.to_string(),
                profile.is_sandboxed,
            );
        });
    }

    pub(crate) fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&std::path::Path, &str),
    ) {
        for entry in &mut self.entries {
            let ctx = profile.plugin_context_for(entry.plugin.id(), shell_settings);
            entry.plugin.apply_default_settings_in_memory();
            if let Some(json) = entry.plugin.serialize_exported_settings() {
                write_file(&ctx.config_file, &json);
            }
        }
    }

    pub fn reset_plugin_settings(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) -> bool {
        self.reset_plugin_settings_with_writer(plugin_id, profile, shell_settings, |path, json| {
            crate::profile::persist_file_nonblocking(
                path.to_path_buf(),
                json.to_string(),
                profile.is_sandboxed,
            );
        })
    }

    pub(crate) fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        mut write_file: impl FnMut(&std::path::Path, &str),
    ) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return false;
        };
        let ctx = profile.plugin_context_for(plugin_id, shell_settings);
        entry.plugin.apply_default_settings_in_memory();
        if let Some(json) = entry.plugin.serialize_exported_settings() {
            write_file(&ctx.config_file, &json);
        }
        true
    }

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
        bough_runtime::RuntimeRouter::parse_system_settings_url(input)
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
        active_route: Option<&PluginRoute>,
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
            for act in entry.plugin.sidebar_header_actions(active_route) {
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

    pub fn dispatch_event(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        event: PluginEvent<PluginRoute>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id) else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .dispatch_event_erased(workspace, ctx, media, event)
    }

    pub fn dispatch_input(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let entry = self.entries.iter_mut().find(|e| e.plugin.id() == plugin_id)?;
        entry
            .plugin
            .dispatch_input_erased(workspace, ctx, media, input)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reconcile(
        &mut self,
        workspace: &ShellWorkspace,
        fx: &WorkspaceEffects<RuntimeWindowId, PluginRoute>,
        modifiers: iced::keyboard::Modifiers,
        media: &mut MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let mut outcomes: Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> = Vec::new();
        let make_ctx = |wid_opt: Option<RuntimeWindowId>| -> PluginUpdateContext {
            let eff_wid = wid_opt
                .filter(|w| workspace.contains_window(*w))
                .or_else(|| workspace.focused_id());
            let (active_tab, is_private, window_size) = eff_wid
                .and_then(|w| workspace.window(w))
                .map(|win| {
                    let act = win.active_tab_id();
                    let priv_flag = win.tab_tree().is_private_context(act);
                    let sz = iced::Size::new(win.geometry.width, win.geometry.height);
                    (act, priv_flag, sz)
                })
                .unwrap_or((None, false, iced::Size::new(1280.0, 840.0)));
            PluginUpdateContext {
                active_tab,
                is_private,
                current_window: eff_wid,
                window_size,
                modifiers,
            }
        };

        for (tid, maybe_route, is_priv) in &fx.stashed_tabs {
            if let Some(r) = maybe_route {
                if let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == r.plugin_id)
                {
                    entry.plugin.stash_tab(*tid, *is_priv);
                }
            } else {
                for entry in &mut self.entries {
                    entry.plugin.stash_tab(*tid, *is_priv);
                }
            }
        }

        for &tid in &fx.discarded_tabs {
            for entry in &mut self.entries {
                entry.plugin.remove_tab(tid);
            }
        }

        for (wid, tid, route, is_priv) in &fx.restored_tabs {
            if route.plugin_id == SYSTEM_PLUGIN_ID {
                continue;
            }
            let mut ctx = make_ctx(Some(*wid));
            ctx.is_private = *is_priv;
            let out = self.dispatch_event(
                workspace,
                &route.plugin_id,
                ctx,
                media,
                PluginEvent::TabRestored {
                    tab_id: *tid,
                    route: route.clone(),
                    is_private: *is_priv,
                },
            );
            outcomes.push((route.plugin_id.clone(), out));
        }

        let live_private = workspace.all_private_live_tab_ids();
        for entry in &mut self.entries {
            entry.plugin.sync_live_private_tabs(&live_private);
        }

        if fx.closed_history_changed || !fx.stashed_tabs.is_empty() || !fx.discarded_tabs.is_empty()
        {
            let retained = workspace.retained_closed_tab_ids();
            for entry in &mut self.entries {
                entry.plugin.prune_closed(&retained);
            }
        }

        if fx.all_private_closed {
            media.clear_private();
            let ctx = make_ctx(None);
            for entry in &mut self.entries {
                let pid = entry.plugin.id().to_string();
                let out = entry.plugin.purge_all_private(workspace, ctx, media);
                outcomes.push((pid, out));
            }
        }

        if !fx.session_loaded_windows.is_empty() {
            let ctx = make_ctx(fx.session_loaded_windows.first().copied());
            for entry in &mut self.entries {
                let pid = entry.plugin.id();
                let mut matching: Vec<(TabId, PluginRoute, TabBadge, bool)> = Vec::new();
                for &wid in &fx.session_loaded_windows {
                    if let Some(win) = workspace.window(wid) {
                        let tree = win.tab_tree();
                        for (&tid, node) in &tree.nodes {
                            if let ShellTabKind::View(route) = &node.kind
                                && route.plugin_id == pid
                            {
                                let is_priv = tree.is_private_window || node.is_private;
                                matching.push((tid, route.clone(), node.badge.clone(), is_priv));
                            }
                        }
                    }
                }
                if !matching.is_empty() {
                    let out = entry.plugin.dispatch_event_erased(
                        workspace,
                        ctx,
                        media,
                        PluginEvent::SessionTreeLoaded(matching),
                    );
                    outcomes.push((pid.to_string(), out));
                }
            }
        }

        for (wid, tid, route, is_priv) in &fx.background_opened_tabs {
            for entry in &mut self.entries {
                if entry.plugin.id() != route.plugin_id {
                    entry.plugin.remove_tab(*tid);
                }
            }
            if route.plugin_id == SYSTEM_PLUGIN_ID
                || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
            {
                continue;
            }
            let mut ctx = make_ctx(Some(*wid));
            ctx.is_private = *is_priv;
            let out = self.dispatch_event(
                workspace,
                &route.plugin_id,
                ctx,
                media,
                PluginEvent::TabOpenedBackground {
                    tab_id: *tid,
                    route: route.clone(),
                    is_private: *is_priv,
                },
            );
            outcomes.push((route.plugin_id.clone(), out));
        }

        for (wid, tid, kind, is_priv) in &fx.activated_tabs {
            let mut ctx = make_ctx(Some(*wid));
            ctx.active_tab = Some(*tid);
            ctx.is_private = *is_priv;
            match kind {
                ShellTabKind::View(route) => {
                    for entry in &mut self.entries {
                        if entry.plugin.id() != route.plugin_id {
                            entry.plugin.remove_tab(*tid);
                        }
                    }
                    if route.plugin_id != SYSTEM_PLUGIN_ID
                        && self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
                    {
                        let out = self.dispatch_event(
                            workspace,
                            &route.plugin_id,
                            ctx,
                            media,
                            PluginEvent::TabActivated {
                                tab_id: *tid,
                                route: route.clone(),
                                is_private: *is_priv,
                            },
                        );
                        outcomes.push((route.plugin_id.clone(), out));
                    }
                }
                ShellTabKind::Container => {
                    if let Some(win) = workspace.window(*wid) {
                        let owner_pid = self
                            .homogeneous_container_plugin(
                                win.tab_tree(),
                                *tid,
                                shell_settings,
                                is_standalone,
                            )
                            .map(|(pid, _)| pid.to_string());
                        for entry in &mut self.entries {
                            if owner_pid.as_deref() != Some(entry.plugin.id()) {
                                entry.plugin.remove_tab(*tid);
                            }
                        }
                        outcomes.extend(self.dispatch_container_tree_event(
                            workspace,
                            win.tab_tree(),
                            *tid,
                            *is_priv,
                            ctx,
                            media,
                            shell_settings,
                            is_standalone,
                            false,
                        ));
                    }
                }
                ShellTabKind::Blank => {
                    for entry in &mut self.entries {
                        entry.plugin.remove_tab(*tid);
                    }
                }
            }
        }

        for (wid, cid, is_priv) in &fx.dirty_containers {
            if let Some(win) = workspace.window(*wid) {
                let mut ctx = make_ctx(Some(*wid));
                ctx.is_private = *is_priv;
                outcomes.extend(self.dispatch_container_tree_event(
                    workspace,
                    win.tab_tree(),
                    *cid,
                    *is_priv,
                    ctx,
                    media,
                    shell_settings,
                    is_standalone,
                    true,
                ));
            }
        }

        outcomes
    }

    pub fn activate_window_current_tab(
        &mut self,
        workspace: &ShellWorkspace,
        wid: RuntimeWindowId,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let Some(win) = workspace.window(wid) else {
            return Vec::new();
        };
        let Some(active) = win.active_tab() else {
            return Vec::new();
        };
        let is_priv = win.is_private_window() || active.is_private;
        match &active.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID
                    || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
                {
                    return Vec::new();
                }
                let pid = route.plugin_id.clone();
                let out = self.dispatch_event(
                    workspace,
                    &pid,
                    ctx,
                    media,
                    PluginEvent::TabActivated {
                        tab_id: active.id,
                        route: route.clone(),
                        is_private: is_priv,
                    },
                );
                vec![(pid, out)]
            }
            ShellTabKind::Container => self.dispatch_container_tree_event(
                workspace,
                win.tab_tree(),
                active.id,
                is_priv,
                ctx,
                media,
                shell_settings,
                is_standalone,
                false,
            ),
            ShellTabKind::Blank => Vec::new(),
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

    #[allow(clippy::too_many_arguments)]
    fn dispatch_container_tree_event(
        &mut self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        is_private: bool,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        is_children_changed: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let mut descendants = Vec::new();
        collect_view_descendants(tab_tree, container_id, &mut descendants);
        let Some(first_pid) = descendants.first().map(|(_, r)| r.plugin_id.clone()) else {
            return Vec::new();
        };
        let is_homogeneous = first_pid != SYSTEM_PLUGIN_ID
            && self.is_plugin_enabled(&first_pid, shell_settings, is_standalone)
            && descendants.iter().all(|(_, r)| r.plugin_id == first_pid);
        if is_homogeneous
            && let Some(entry) = self.entries.iter_mut().find(|e| e.plugin.id() == first_pid)
            && entry.plugin.supports_custom_container()
        {
            let owned_desc: Vec<(TabId, PluginRoute)> = descendants
                .into_iter()
                .map(|(tid, r)| (tid, r.clone()))
                .collect();
            let ev = if is_children_changed {
                PluginEvent::ContainerChildrenChanged {
                    container_id,
                    descendants: owned_desc,
                    is_private,
                }
            } else {
                PluginEvent::ContainerActivated {
                    container_id,
                    descendants: owned_desc,
                    is_private,
                }
            };
            let out = entry
                .plugin
                .dispatch_event_erased(workspace, ctx, media, ev);
            return vec![(first_pid, out)];
        }

        let mut outcomes = Vec::new();
        for (tid, route) in descendants {
            if route.plugin_id == SYSTEM_PLUGIN_ID
                || !self.is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
            {
                continue;
            }
            let child_priv =
                is_private || tab_tree.nodes.get(&tid).is_some_and(|n| n.is_private);
            let pid = route.plugin_id.clone();
            let out = self.dispatch_event(
                workspace,
                &pid,
                ctx,
                media,
                PluginEvent::TabOpenedBackground {
                    tab_id: tid,
                    route: route.clone(),
                    is_private: child_priv,
                },
            );
            outcomes.push((pid, out));
        }
        outcomes
    }

    pub fn collect_feed_items(
        &self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        media: &MediaCache,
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
                let tab_items = entry.plugin.feed_items_erased(workspace, tid, route, media);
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
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        msg: RouterMessage,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.plugin.id() == msg.plugin_id)
        else {
            return PluginOutcome::none();
        };
        entry
            .plugin
            .update_erased(workspace, ctx, media, msg.payload)
    }

    pub fn view_route<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        if let Some(entry) = self
            .entries
            .iter()
            .find(|e| e.plugin.id() == route.plugin_id)
        {
            entry
                .plugin
                .view_erased(workspace, tab_id, route, media, ctx)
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
        workspace: &'a ShellWorkspace,
        plugin_id: &str,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry
            .plugin
            .view_container_erased(workspace, container_id, descendants, media, ctx)
    }

    pub fn sync_open_panels(&mut self, dockable_panels: &HashMap<DockablePanelId, DockablePanelState>) {
        for entry in &mut self.entries {
            let pid = entry.plugin.id();
            let mut panels: Vec<OpenPanelInfo> = dockable_panels
                .iter()
                .filter(|(id, st)| id.plugin_id == pid && st.is_open)
                .map(|(id, st)| OpenPanelInfo {
                    panel_key: id.panel_key.clone(),
                    tab_id: id.tab_id,
                    pinned_tab_id: st.pinned_tab_id,
                    is_detached: st.is_detached,
                })
                .collect();
            panels.sort_by(|a, b| (&a.panel_key, a.tab_id).cmp(&(&b.panel_key, b.tab_id)));
            entry.plugin.sync_open_panels_erased(panels);
        }
    }

    pub fn open_panels_for(&self, plugin_id: &str) -> &[OpenPanelInfo] {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.open_panels())
            .unwrap_or(&[])
    }

    #[allow(clippy::too_many_arguments)]
    pub fn is_plugin_panel_active(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> bool {
        if !self.is_plugin_enabled(plugin_id, shell_settings, is_standalone) {
            return false;
        }
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .is_some_and(|e| {
                e.plugin
                    .is_panel_active_erased(workspace, panel_key, target_tab, media)
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view_plugin_panel<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &'a MediaCache,
        window_size: iced::Size,
        is_detached: bool,
        palette: AppPalette,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<DockablePanelContent<'a, RouterMessage>> {
        if !self.is_plugin_enabled(plugin_id, shell_settings, is_standalone) {
            return None;
        }
        let entry = self.entries.iter().find(|e| e.plugin.id() == plugin_id)?;
        entry.plugin.view_panel_erased(
            workspace,
            panel_key,
            target_tab,
            media,
            window_size,
            is_detached,
            palette,
        )
    }

    pub fn notify_window_resized(
        &mut self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let mut outcomes = Vec::with_capacity(self.entries.len());
        for entry in &mut self.entries {
            let pid = entry.plugin.id().to_string();
            let out = entry.plugin.dispatch_event_erased(
                workspace,
                ctx,
                media,
                PluginEvent::WindowResized {
                    active_tab,
                    content_width,
                    content_height,
                },
            );
            outcomes.push((pid, out));
        }
        outcomes
    }

    pub fn search_status(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        tab_id: TabId,
        query: &str,
        media: &MediaCache,
    ) -> SearchStatus {
        self.entries
            .iter()
            .find(|e| e.plugin.id() == plugin_id)
            .map(|e| e.plugin.search_status(workspace, tab_id, query, media))
            .unwrap_or_default()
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
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Subscription<RouterMessage> {
        let mut subs = Vec::new();
        for entry in &self.entries {
            let pid = entry.plugin.id();
            if !self.is_plugin_enabled(pid, shell_settings, is_standalone) {
                continue;
            }
            subs.push(
                entry
                    .plugin
                    .subscription_erased(workspace, active_tab, media),
            );
        }
        Subscription::batch(subs)
    }
}
