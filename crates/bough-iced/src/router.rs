//! Iced `ViewRouter` built directly on [`bough_runtime::RuntimeRouter`] plus a disjoint
//! type-erased [`PluginView`] map (`views: HashMap<String, Box<dyn ErasedIcedPluginView>>`) so
//! `&RuntimeRouter` and `&PluginView` / `&mut PluginView` borrow without conflict.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::Arc;

use bough_core::{
    FeedItem, NavAction, PluginCliSubcommand, ShellSettings, ShellTabKind, TabId, TabTree,
    WorkspaceEffects,
};
use iced::widget::{container, text};
use iced::{Element, Length, Subscription, Task, Widget};

pub use bough_runtime::{
    CliDispatchHost, DynPluginMessage, RouterHeaderAction, RouterMessage, RuntimeRouter,
    collect_view_descendants, format_runtime_shell_help,
};

use crate::dockable_panel::{DockablePanelContent, DockablePanelId, DockablePanelState};
use crate::media::MediaCache;
use crate::plugin::{
    CorePluginOutcome, CoreUpdateContext, OffscreenScreenshotRenderer, OpenPanelInfo, PluginCore,
    PluginEvent, PluginInputEvent, PluginInputRole, PluginOutcome, PluginRoute, PluginRouteMeta,
    PluginSnapshot, PluginStateRef, PluginTask, PluginTopology, PluginUpdateContext, PluginView,
    PluginViewContext, RegisteredPluginTypes, ViewEvent, clipboard_payload_to_iced,
    modifiers_to_core, unimplemented_route_placeholder,
};
use crate::profile::ShellProfile;
use crate::search_bar::SearchStatus;
use crate::settings_form::{
    DeclarativeSettingsEvent, render_settings_section_spec, render_stateless_settings_section_spec,
};
use crate::sidebar::{SidebarActionSpec, SidebarHeaderButton};
use crate::theme::AppPalette;
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

/// Iced plugin registration pairing a toolkit-independent [`PluginCore`] with an Iced [`PluginView`].
pub struct ViewPlugin<C: PluginCore, V: PluginView<C>>(pub C, pub V);

impl<C: PluginCore, V: PluginView<C>> ViewPlugin<C, V> {
    pub fn new(core: C, view: V) -> Self {
        Self(core, view)
    }
}

/// Alias preserving `PairedPlugin<C, V>` compatibility for `(PluginCore, PluginView)` pairs.
pub type PairedPlugin<C, V> = ViewPlugin<C, V>;

/// Opaque type-erased plugin registration bundle produced by [`IntoRegisteredPlugin`].
pub struct RegisteredPluginBundle {
    register_core: Box<dyn FnOnce(&mut RuntimeRouter) + Send>,
    plugin_id: &'static str,
    view: Option<Box<dyn ErasedIcedPluginView>>,
}

impl RegisteredPluginBundle {
    pub fn from_core_and_view<C: PluginCore, V: PluginView<C>>(core: C, view: V) -> Self {
        let plugin_id = core.id();
        let slot = IcedViewSlot::new(&core, view);
        Self {
            register_core: Box::new(move |runtime| runtime.register_plugin(core)),
            plugin_id,
            view: Some(Box::new(slot)),
        }
    }

    pub fn from_core_only<C: PluginCore>(core: C) -> Self {
        let plugin_id = core.id();
        Self {
            register_core: Box::new(move |runtime| runtime.register_plugin(core)),
            plugin_id,
            view: None,
        }
    }
}

/// Conversion trait accepted by [`ViewRouter::register_plugin`] and [`ViewRouter::with_plugin`].
pub trait IntoRegisteredPlugin {
    fn into_registered_plugin(self) -> RegisteredPluginBundle;
}

impl IntoRegisteredPlugin for RegisteredPluginBundle {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        self
    }
}

impl<C: PluginCore, V: PluginView<C>> IntoRegisteredPlugin for (C, V) {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self.0, self.1)
    }
}

impl<C: PluginCore, V: PluginView<C>> IntoRegisteredPlugin for ViewPlugin<C, V> {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self.0, self.1)
    }
}

fn render_unimplemented_route_card<'a>(
    route: &PluginRoute,
    ctx: PluginViewContext<'a>,
) -> Element<'a, RouterMessage> {
    let meta = PluginRouteMeta {
        canonical_uri: (!route.uri.is_empty()).then(|| route.uri.clone()),
        default_title: route.title.clone(),
        icon: route.icon.clone(),
        display_type: route.display_type.clone(),
    };
    unimplemented_route_placeholder(&meta, &ctx.palette)
}

pub(crate) type HeadlessTaskSink =
    Arc<std::sync::Mutex<Vec<PluginTask<RouterMessage>>>>;

pub(crate) fn plugin_task_to_iced<M: Send + 'static>(task: PluginTask<M>) -> Task<M> {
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

pub(crate) fn convert_or_capture_plugin_task(
    sink: &Option<HeadlessTaskSink>,
    task: PluginTask<RouterMessage>,
) -> Task<RouterMessage> {
    if let Some(sink) = sink {
        if !task.is_empty() {
            sink.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(task);
        }
        Task::none()
    } else {
        plugin_task_to_iced(task)
    }
}

pub(crate) fn map_runtime_outcome_to_iced(
    outcome: CorePluginOutcome<PluginRoute, RouterMessage>,
    extra_task: Task<RouterMessage>,
    task_sink: &Option<HeadlessTaskSink>,
) -> PluginOutcome<PluginRoute, RouterMessage> {
    let core_task = convert_or_capture_plugin_task(task_sink, outcome.tasks);
    PluginOutcome {
        task: Task::batch(vec![core_task, extra_task]),
        focus_cycle: outcome.focus_cycle,
        focus_target: outcome.focus_target,
        clipboard_write: outcome.clipboard_write.and_then(clipboard_payload_to_iced),
        clipboard_reads: outcome.clipboard_reads,
        file_dialogs: outcome.file_dialogs,
        screenshot_requests: outcome.screenshot_requests,
        nav_actions: outcome.nav_actions,
        cross_url_actions: outcome.cross_url_actions,
        badge_updates: outcome.badge_updates,
        title_updates: outcome.title_updates,
        route_updates: outcome.route_updates,
        shell_commands: outcome.shell_commands,
        open_settings_section: outcome.open_settings_section,
        settings_status: outcome.settings_status,
        panel_actions: outcome.panel_actions,
        save_settings: outcome.save_settings,
    }
}

#[derive(Clone)]
struct TimerTickMapper<M> {
    id: &'static str,
    on_tick: Arc<dyn Fn() -> M + Send + Sync>,
}

impl<M> std::hash::Hash for TimerTickMapper<M> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

fn map_timer_tick<M: Clone + std::fmt::Debug + Send + 'static>(
    (mapper, _instant): (TimerTickMapper<M>, std::time::Instant),
) -> M {
    (mapper.on_tick)()
}

#[derive(Clone)]
struct WakeupSubData<M> {
    id: &'static str,
    notify: Arc<tokio::sync::Notify>,
    on_wake: Arc<dyn Fn() -> M + Send + Sync>,
}

impl<M> std::hash::Hash for WakeupSubData<M> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
        Arc::as_ptr(&self.notify).hash(state);
    }
}

fn build_plugin_wakeup_stream<M: Clone + std::fmt::Debug + Send + 'static>(
    data: &WakeupSubData<M>,
) -> impl iced::futures::Stream<Item = M> + use<M> {
    let notify = Arc::clone(&data.notify);
    let on_wake = Arc::clone(&data.on_wake);
    iced::stream::channel(
        32,
        move |mut output: iced::futures::channel::mpsc::Sender<M>| async move {
            use iced::futures::SinkExt;
            loop {
                notify.notified().await;
                let msg = on_wake();
                if output.send(msg).await.is_err() {
                    break;
                }
            }
        },
    )
}

#[allow(clippy::large_enum_variant)]
pub(crate) enum IcedPreprocessedMessage {
    Core(Box<dyn DynPluginMessage>),
    ViewHandled {
        core_outcome: Option<CorePluginOutcome<PluginRoute, RouterMessage>>,
        view_task: Task<RouterMessage>,
    },
    BrowseDialog(bough_runtime::FileDialogRequest<RouterMessage>),
    NoOp,
}

trait ErasedIcedPluginView: Send + 'static {
    fn view_any(&self) -> &dyn Any;
    fn view_any_mut(&mut self) -> &mut dyn Any;

    fn on_init_erased(&mut self, runtime: &RuntimeRouter);
    fn on_settings_changed_erased(&mut self, runtime: &RuntimeRouter);
    fn on_shell_settings_changed(&mut self, settings: &ShellSettings);

    fn sync_settings_text_areas_erased(&mut self, runtime: &RuntimeRouter);
    fn sync_before_view_erased(&mut self, runtime: &RuntimeRouter, media: &mut MediaCache);

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool);
    fn on_tab_closed(&mut self, tab_id: TabId);
    fn on_tab_reset(&mut self, tab_id: TabId);
    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>);
    fn on_all_private_closed(&mut self);

    fn supports_custom_container_erased(&self, runtime: &RuntimeRouter) -> bool;

    fn preprocess_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        payload: Box<dyn DynPluginMessage>,
    ) -> IcedPreprocessedMessage;

    fn on_core_updated_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        scroll_intents: &[bough_runtime::ScrollIntent],
    ) -> Task<RouterMessage>;

    fn on_core_event_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        event: &PluginEvent<PluginRoute>,
        scroll_intents: &[bough_runtime::ScrollIntent],
    ) -> Task<RouterMessage>;

    fn update_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        payload: Box<dyn DynPluginMessage>,
        task_sink: &Option<HeadlessTaskSink>,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    #[allow(clippy::too_many_arguments)]
    fn after_core_event_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        event: &PluginEvent<PluginRoute>,
        outcome: CorePluginOutcome<PluginRoute, RouterMessage>,
        task_sink: &Option<HeadlessTaskSink>,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn after_core_outcome_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        outcome: CorePluginOutcome<PluginRoute, RouterMessage>,
        task_sink: &Option<HeadlessTaskSink>,
    ) -> PluginOutcome<PluginRoute, RouterMessage>;

    fn view_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage>;

    #[allow(clippy::too_many_arguments)]
    fn view_container_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>>;

    #[allow(clippy::too_many_arguments)]
    fn view_panel_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &'a MediaCache,
        window_size: iced::Size,
        is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, RouterMessage>>;

    fn view_settings_section_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage>;

    fn settings_text_area_text(&self, area_id: &str) -> Option<String>;

    fn build_settings_text_area_event(
        &self,
        runtime: &RuntimeRouter,
        section_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Option<RouterMessage>;

    fn build_settings_path_browse_event(
        &self,
        runtime: &RuntimeRouter,
        section_id: &str,
        label: &str,
    ) -> Option<RouterMessage>;

    fn resolve_input_widget_id(&self, role: &PluginInputRole) -> Option<iced::widget::Id>;
    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer>;

    fn visual_subscription_erased(
        &self,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaCache,
    ) -> Subscription<RouterMessage>;
}

struct IcedViewSlot<C: PluginCore, V: PluginView<C>> {
    plugin_id: &'static str,
    view: V,
    settings_text_area_sections: Vec<String>,
    settings_text_areas: HashMap<String, (String, iced::widget::text_editor::Content)>,
    empty_editor_content: iced::widget::text_editor::Content,
    _marker: std::marker::PhantomData<fn() -> C>,
}

impl<C: PluginCore, V: PluginView<C>> IcedViewSlot<C, V> {
    fn new(core: &C, view: V) -> Self {
        let mut slot = Self {
            plugin_id: core.id(),
            view,
            settings_text_area_sections: Vec::new(),
            settings_text_areas: HashMap::new(),
            empty_editor_content: iced::widget::text_editor::Content::new(),
            _marker: std::marker::PhantomData,
        };
        slot.sync_all_settings_text_areas(core);
        slot
    }

    fn sync_all_settings_text_areas(&mut self, core: &C) {
        use bough_runtime::SettingsControlSpec;

        self.settings_text_area_sections.clear();
        for sec in core.settings_sections() {
            let spec = core.settings_section_spec(&sec.id);
            let mut section_has_text_area = false;
            for ctrl in spec.iter_controls() {
                if let SettingsControlSpec::TextArea { id, value, .. } = ctrl {
                    section_has_text_area = true;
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
            if section_has_text_area {
                self.settings_text_area_sections.push(sec.id);
            }
        }
    }

    fn sync_settings_text_areas(&mut self, core: &C) {
        use bough_runtime::SettingsControlSpec;

        if self.settings_text_area_sections.is_empty() {
            return;
        }
        for idx in 0..self.settings_text_area_sections.len() {
            let sec_id = self.settings_text_area_sections[idx].clone();
            let spec = core.settings_section_spec(&sec_id);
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

    fn run_core_message(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        msg: C::Message,
        task_sink: &Option<HeadlessTaskSink>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let out =
            runtime.send_plugin_message::<C>(workspace, ctx, media.store_mut(), self.plugin_id, msg);
        if let Some(core) = runtime.plugin::<C>(self.plugin_id) {
            self.sync_settings_text_areas(core);
        }
        let pid = self.plugin_id;
        let view_task = if let Some((core, tabs, open_panels)) =
            runtime.plugin_with_tabs_and_panels_mut::<C>(pid)
        {
            let topology = PluginTopology::new(workspace, pid, ctx.active_tab, open_panels);
            let iced_state = PluginStateRef {
                tabs,
                topology,
                media,
            };
            self.view
                .on_core_outcome(core, ctx, iced_state, &out.scroll_intents)
                .map(move |ev| RouterMessage::new(pid, ev))
        } else {
            Task::none()
        };
        map_runtime_outcome_to_iced(out, view_task, task_sink)
    }
}

impl<C: PluginCore, V: PluginView<C>> ErasedIcedPluginView for IcedViewSlot<C, V> {
    fn view_any(&self) -> &dyn Any {
        &self.view
    }

    fn view_any_mut(&mut self) -> &mut dyn Any {
        &mut self.view
    }

    fn on_init_erased(&mut self, runtime: &RuntimeRouter) {
        if let Some((core, tabs)) = runtime.plugin_with_tabs::<C>(self.plugin_id) {
            self.view.on_init(core, tabs);
            self.sync_all_settings_text_areas(core);
        }
    }

    fn on_settings_changed_erased(&mut self, runtime: &RuntimeRouter) {
        if let Some((core, tabs)) = runtime.plugin_with_tabs::<C>(self.plugin_id) {
            self.view.on_settings_changed(core, tabs);
            self.sync_all_settings_text_areas(core);
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &ShellSettings) {
        self.view.on_shell_settings_changed(settings);
    }

    fn sync_settings_text_areas_erased(&mut self, runtime: &RuntimeRouter) {
        if let Some(core) = runtime.plugin::<C>(self.plugin_id) {
            self.sync_settings_text_areas(core);
        }
    }

    fn sync_before_view_erased(&mut self, runtime: &RuntimeRouter, media: &mut MediaCache) {
        if let Some((core, tabs)) = runtime.plugin_with_tabs::<C>(self.plugin_id) {
            self.view.sync_before_view(core, tabs, media);
        }
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.view.on_tab_stashed(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.view.on_tab_closed(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.view.on_tab_reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.view.on_prune_closed(retained_live_or_closed_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.view.on_all_private_closed();
    }

    fn supports_custom_container_erased(&self, runtime: &RuntimeRouter) -> bool {
        runtime
            .plugin::<C>(self.plugin_id)
            .is_some_and(|core| self.view.supports_custom_container_view(core))
    }

    fn preprocess_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        payload: Box<dyn DynPluginMessage>,
    ) -> IcedPreprocessedMessage {
        let any_box = payload.into_any();
        let any_box = match any_box.downcast::<C::Message>() {
            Ok(msg) => return IcedPreprocessedMessage::Core(Box::new(*msg)),
            Err(rem) => rem,
        };
        let any_box = match any_box.downcast::<ViewEvent<C::Message, V::ViewMessage>>() {
            Ok(ev) => {
                return match *ev {
                    ViewEvent::Core(m) => IcedPreprocessedMessage::Core(Box::new(m)),
                    ViewEvent::View(vmsg) => {
                        let pid = self.plugin_id;
                        let Some((core, tabs, open_panels)) =
                            runtime.plugin_with_tabs_and_panels_mut::<C>(pid)
                        else {
                            return IcedPreprocessedMessage::NoOp;
                        };
                        let (maybe_core_out, view_task) = {
                            let topology =
                                PluginTopology::new(workspace, pid, ctx.active_tab, open_panels);
                            let iced_state = PluginStateRef {
                                tabs,
                                topology,
                                media,
                            };
                            self.view.handle_view_message(core, ctx, iced_state, vmsg)
                        };
                        if let Some(core_out) = maybe_core_out {
                            if core_out.save_settings || core_out.settings_status.is_some() {
                                self.sync_settings_text_areas(core);
                            }
                            let extra_view_task = {
                                let topology = PluginTopology::new(
                                    workspace,
                                    pid,
                                    ctx.active_tab,
                                    open_panels,
                                );
                                let iced_state = PluginStateRef {
                                    tabs,
                                    topology,
                                    media,
                                };
                                self.view.on_core_outcome(
                                    core,
                                    ctx,
                                    iced_state,
                                    &core_out.scroll_intents,
                                )
                            };
                            let mapped_core_out = runtime.map_plugin_outcome::<C>(pid, core_out);
                            let combined_view = Task::batch(vec![view_task, extra_view_task])
                                .map(move |e| RouterMessage::new(pid, e));
                            IcedPreprocessedMessage::ViewHandled {
                                core_outcome: Some(mapped_core_out),
                                view_task: combined_view,
                            }
                        } else {
                            IcedPreprocessedMessage::ViewHandled {
                                core_outcome: None,
                                view_task: view_task.map(move |e| RouterMessage::new(pid, e)),
                            }
                        }
                    }
                };
            }
            Err(rem) => rem,
        };
        if let Ok(settings_ev) = any_box.downcast::<DeclarativeSettingsEvent<C::Message>>() {
            return match *settings_ev {
                DeclarativeSettingsEvent::Plugin(m) => IcedPreprocessedMessage::Core(Box::new(m)),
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
                        IcedPreprocessedMessage::Core(Box::new(on_change(new_text)))
                    } else {
                        IcedPreprocessedMessage::NoOp
                    }
                }
                DeclarativeSettingsEvent::BrowseDialog(dlg) => {
                    let pid = self.plugin_id;
                    IcedPreprocessedMessage::BrowseDialog(
                        dlg.map(move |m| RouterMessage::new(pid, m)),
                    )
                }
            };
        }
        IcedPreprocessedMessage::NoOp
    }

    fn on_core_updated_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        scroll_intents: &[bough_runtime::ScrollIntent],
    ) -> Task<RouterMessage> {
        let pid = self.plugin_id;
        if let Some(core) = runtime.plugin::<C>(pid) {
            self.sync_settings_text_areas(core);
        }
        if let Some((core, tabs, open_panels)) = runtime.plugin_with_tabs_and_panels_mut::<C>(pid) {
            let topology = PluginTopology::new(workspace, pid, ctx.active_tab, open_panels);
            let iced_state = PluginStateRef {
                tabs,
                topology,
                media,
            };
            self.view
                .on_core_outcome(core, ctx, iced_state, scroll_intents)
                .map(move |ev| RouterMessage::new(pid, ev))
        } else {
            Task::none()
        }
    }

    fn on_core_event_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        event: &PluginEvent<PluginRoute>,
        scroll_intents: &[bough_runtime::ScrollIntent],
    ) -> Task<RouterMessage> {
        let pid = self.plugin_id;
        if let Some(core) = runtime.plugin::<C>(pid) {
            self.sync_settings_text_areas(core);
        }
        if let Some(typed_event) = bough_runtime::decode_plugin_event::<C>(event.clone())
            && let Some((core, tabs, open_panels)) =
                runtime.plugin_with_tabs_and_panels_mut::<C>(pid)
        {
            let topology = PluginTopology::new(workspace, pid, ctx.active_tab, open_panels);
            let iced_state = PluginStateRef {
                tabs,
                topology,
                media,
            };
            self.view
                .on_core_event(core, ctx, iced_state, &typed_event, scroll_intents)
                .map(move |ev| RouterMessage::new(pid, ev))
        } else {
            Task::none()
        }
    }

    fn update_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        payload: Box<dyn DynPluginMessage>,
        task_sink: &Option<HeadlessTaskSink>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let any_box = payload.into_any();
        let any_box = match any_box.downcast::<C::Message>() {
            Ok(msg) => {
                return self.run_core_message(runtime, workspace, ctx, media, *msg, task_sink);
            }
            Err(rem) => rem,
        };
        let any_box = match any_box.downcast::<ViewEvent<C::Message, V::ViewMessage>>() {
            Ok(ev) => {
                return match *ev {
                    ViewEvent::Core(m) => {
                        self.run_core_message(runtime, workspace, ctx, media, m, task_sink)
                    }
                    ViewEvent::View(vmsg) => {
                        let pid = self.plugin_id;
                        let Some((core, tabs, open_panels)) =
                            runtime.plugin_with_tabs_and_panels_mut::<C>(pid)
                        else {
                            return PluginOutcome::none();
                        };
                        let (maybe_core_out, view_task) = {
                            let topology =
                                PluginTopology::new(workspace, pid, ctx.active_tab, open_panels);
                            let iced_state = PluginStateRef {
                                tabs,
                                topology,
                                media,
                            };
                            self.view.handle_view_message(core, ctx, iced_state, vmsg)
                        };
                        if let Some(core_out) = maybe_core_out {
                            if core_out.save_settings || core_out.settings_status.is_some() {
                                self.sync_settings_text_areas(core);
                            }
                            let extra_view_task = {
                                let topology = PluginTopology::new(
                                    workspace,
                                    pid,
                                    ctx.active_tab,
                                    open_panels,
                                );
                                let iced_state = PluginStateRef {
                                    tabs,
                                    topology,
                                    media,
                                };
                                self.view.on_core_outcome(
                                    core,
                                    ctx,
                                    iced_state,
                                    &core_out.scroll_intents,
                                )
                            };
                            let mapped_core_out = runtime.map_plugin_outcome::<C>(pid, core_out);
                            let combined_view = Task::batch(vec![view_task, extra_view_task])
                                .map(move |e| RouterMessage::new(pid, e));
                            map_runtime_outcome_to_iced(mapped_core_out, combined_view, task_sink)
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
                    self.run_core_message(runtime, workspace, ctx, media, m, task_sink)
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
                        self.run_core_message(runtime, workspace, ctx, media, msg, task_sink)
                    } else {
                        PluginOutcome::none()
                    }
                }
                DeclarativeSettingsEvent::BrowseDialog(dlg) => {
                    let pid = self.plugin_id;
                    let mut out = PluginOutcome::none();
                    out.file_dialogs
                        .push(dlg.map(move |m| RouterMessage::new(pid, m)));
                    out
                }
            };
        }
        PluginOutcome::none()
    }

    fn after_core_event_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        event: &PluginEvent<PluginRoute>,
        outcome: CorePluginOutcome<PluginRoute, RouterMessage>,
        task_sink: &Option<HeadlessTaskSink>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let pid = self.plugin_id;
        if (outcome.save_settings || outcome.settings_status.is_some())
            && let Some(core) = runtime.plugin::<C>(pid)
        {
            self.sync_settings_text_areas(core);
        }
        let view_task = if let Some(typed_event) =
            bough_runtime::decode_plugin_event::<C>(event.clone())
            && let Some((core, tabs, open_panels)) =
                runtime.plugin_with_tabs_and_panels_mut::<C>(pid)
        {
            let topology = PluginTopology::new(workspace, pid, ctx.active_tab, open_panels);
            let iced_state = PluginStateRef {
                tabs,
                topology,
                media,
            };
            self.view
                .on_core_event(core, ctx, iced_state, &typed_event, &outcome.scroll_intents)
                .map(move |ev| RouterMessage::new(pid, ev))
        } else {
            Task::none()
        };
        map_runtime_outcome_to_iced(outcome, view_task, task_sink)
    }

    fn after_core_outcome_erased(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        outcome: CorePluginOutcome<PluginRoute, RouterMessage>,
        task_sink: &Option<HeadlessTaskSink>,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let pid = self.plugin_id;
        if (outcome.save_settings || outcome.settings_status.is_some())
            && let Some(core) = runtime.plugin::<C>(pid)
        {
            self.sync_settings_text_areas(core);
        }
        let view_task = if let Some((core, tabs, open_panels)) =
            runtime.plugin_with_tabs_and_panels_mut::<C>(pid)
        {
            let topology = PluginTopology::new(workspace, pid, ctx.active_tab, open_panels);
            let iced_state = PluginStateRef {
                tabs,
                topology,
                media,
            };
            self.view
                .on_core_outcome(core, ctx, iced_state, &outcome.scroll_intents)
                .map(move |ev| RouterMessage::new(pid, ev))
        } else {
            Task::none()
        };
        map_runtime_outcome_to_iced(outcome, view_task, task_sink)
    }

    fn view_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        let p = ctx.palette;
        let pid = self.plugin_id;
        let Some((core, tabs, open_panels)) = runtime.plugin_with_tabs_and_panels::<C>(pid) else {
            return render_unimplemented_route_card(route, ctx);
        };
        let Some(typed) = route.typed::<C::Route>() else {
            return container(
                text(format!("Invalid route payload for '{pid}'"))
                    .size(14)
                    .color(p.danger),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .boxed();
        };
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, pid, Some(tab_id), open_panels),
            media,
        };
        self.view
            .view(core, tab_id, typed, snap, ctx)
            .map(move |ev| RouterMessage::new(pid, ev))
            .boxed()
    }

    fn view_container_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        let pid = self.plugin_id;
        let (core, tabs, open_panels) = runtime.plugin_with_tabs_and_panels::<C>(pid)?;
        let decoded: Vec<(TabId, C::Route)> = descendants
            .iter()
            .filter_map(|(tid, r)| Some((*tid, r.decode_payload::<C::Route>()?)))
            .collect();
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, pid, Some(container_id), open_panels),
            media,
        };
        self.view
            .view_container(core, container_id, &decoded, snap, ctx)
            .map(|el| el.map(move |ev| RouterMessage::new(pid, ev)).boxed())
    }

    fn view_panel_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &'a MediaCache,
        window_size: iced::Size,
        is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, RouterMessage>> {
        let pid = self.plugin_id;
        let (core, tabs, open_panels) = runtime.plugin_with_tabs_and_panels::<C>(pid)?;
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, pid, target_tab, open_panels),
            media,
        };
        self.view
            .view_panel(
                core,
                panel_key,
                target_tab,
                snap,
                window_size,
                is_detached,
                palette,
            )
            .map(|content| content.map(move |ev| RouterMessage::new(pid, ev)))
    }

    fn view_settings_section_erased<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, RouterMessage> {
        let pid = self.plugin_id;
        let Some(core) = runtime.plugin::<C>(pid) else {
            return container(text("")).boxed();
        };
        let spec = core.settings_section_spec(section_id);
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
        runtime: &RuntimeRouter,
        section_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Option<RouterMessage> {
        use bough_runtime::SettingsControlSpec;
        let core = runtime.plugin::<C>(self.plugin_id)?;
        let spec = core.settings_section_spec(section_id);
        let ctrl = spec.find_text_area(area_id)?;
        if let SettingsControlSpec::TextArea { id, on_change, .. } = ctrl {
            Some(RouterMessage::new(
                self.plugin_id,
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
        runtime: &RuntimeRouter,
        section_id: &str,
        label: &str,
    ) -> Option<RouterMessage> {
        use bough_runtime::SettingsControlSpec;
        let core = runtime.plugin::<C>(self.plugin_id)?;
        let spec = core.settings_section_spec(section_id);
        for ctrl in spec.iter_controls() {
            if let SettingsControlSpec::PathRow(data) = ctrl
                && data.label == label
            {
                if let Some(ref dlg) = data.browse_dialog {
                    return Some(RouterMessage::new(
                        self.plugin_id,
                        DeclarativeSettingsEvent::<C::Message>::BrowseDialog(dlg.clone()),
                    ));
                }
                if let Some(ref msg) = data.on_browse {
                    return Some(RouterMessage::new(
                        self.plugin_id,
                        DeclarativeSettingsEvent::Plugin(msg.clone()),
                    ));
                }
            }
        }
        None
    }

    fn resolve_input_widget_id(&self, role: &PluginInputRole) -> Option<iced::widget::Id> {
        self.view.resolve_input_widget_id(role)
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        self.view.render_screenshot()
    }

    fn visual_subscription_erased(
        &self,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaCache,
    ) -> Subscription<RouterMessage> {
        let pid = self.plugin_id;
        let Some((core, tabs, open_panels)) = runtime.plugin_with_tabs_and_panels::<C>(pid) else {
            return Subscription::none();
        };
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, pid, active_tab, open_panels),
            media,
        };
        self.view
            .visual_subscription(core, snap)
            .with(pid)
            .map(|(pid, ev)| RouterMessage::new(pid, ev))
    }
}

/// Iced frontend router embedding [`bough_runtime::RuntimeRouter`] alongside a disjoint
/// `views` map (`HashMap<String, Box<dyn ErasedIcedPluginView>>`).
#[derive(Default)]
pub struct ViewRouter {
    runtime: RuntimeRouter,
    views: HashMap<String, Box<dyn ErasedIcedPluginView>>,
    headless_task_sink: Option<HeadlessTaskSink>,
}

impl Deref for ViewRouter {
    type Target = RuntimeRouter;

    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl DerefMut for ViewRouter {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.runtime
    }
}

impl AsRef<RuntimeRouter> for ViewRouter {
    fn as_ref(&self) -> &RuntimeRouter {
        &self.runtime
    }
}

impl AsMut<RuntimeRouter> for ViewRouter {
    fn as_mut(&mut self) -> &mut RuntimeRouter {
        &mut self.runtime
    }
}

impl CliDispatchHost for ViewRouter {
    fn cli_subcommand_specs(&self) -> Vec<(&'static str, &'static [PluginCliSubcommand])> {
        self.runtime.cli_subcommand_specs()
    }

    fn execute_plugin_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        plugin_id: &str,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.runtime
            .execute_plugin_cli(profile, shell_settings, plugin_id, subcommand, args)
    }
}

impl ViewRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_runtime(runtime: RuntimeRouter) -> Self {
        Self {
            runtime,
            views: HashMap::new(),
            headless_task_sink: None,
        }
    }

    pub fn enable_headless_task_capture(&mut self) {
        if self.headless_task_sink.is_none() {
            self.headless_task_sink = Some(Arc::new(std::sync::Mutex::new(Vec::new())));
        }
    }

    pub fn has_captured_plugin_tasks(&self) -> bool {
        self.headless_task_sink
            .as_ref()
            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|t| !t.is_empty()))
    }

    pub fn runtime(&self) -> &RuntimeRouter {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut RuntimeRouter {
        &mut self.runtime
    }

    /// Borrows the embedded [`RuntimeRouter`] immutably and a registered [`PluginView`] mutably
    /// without conflicting borrows.
    pub fn split_runtime_and_view_mut<V: 'static>(
        &mut self,
        plugin_id: &str,
    ) -> (&RuntimeRouter, Option<&mut V>) {
        let view = self
            .views
            .get_mut(plugin_id)
            .and_then(|v| v.view_any_mut().downcast_mut::<V>());
        (&self.runtime, view)
    }

    pub fn register_plugin<R: IntoRegisteredPlugin>(&mut self, plugin: R) {
        let bundle = plugin.into_registered_plugin();
        (bundle.register_core)(&mut self.runtime);
        if let Some(view) = bundle.view {
            self.views.insert(bundle.plugin_id.to_string(), view);
        }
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

    pub fn register_core_only<C: PluginCore>(&mut self, core: C) {
        self.register_plugin(RegisteredPluginBundle::from_core_only(core));
    }

    pub fn with_core_only<C: PluginCore>(mut self, core: C) -> Self {
        self.register_core_only(core);
        self
    }

    pub fn with_initial_tab(mut self, parent_idx: Option<usize>, route: PluginRoute) -> Self {
        self.runtime = self.runtime.with_initial_tab(parent_idx, route);
        self
    }

    pub fn with_initial_typed_tab<P: RegisteredPluginTypes>(
        mut self,
        plugin_id: &str,
        parent_idx: Option<usize>,
        route: &P::Route,
    ) -> Self {
        self.runtime = self
            .runtime
            .with_initial_typed_tab::<P>(plugin_id, parent_idx, route);
        self
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.views
            .get(plugin_id)
            .and_then(|v| v.view_any().downcast_ref::<V>())
    }

    pub fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.views
            .get_mut(plugin_id)
            .and_then(|v| v.view_any_mut().downcast_mut::<V>())
    }

    pub fn plugin_settings_text_area_text(
        &self,
        plugin_id: &str,
        area_id: &str,
    ) -> Option<String> {
        self.views
            .get(plugin_id)
            .and_then(|v| v.settings_text_area_text(area_id))
    }

    pub fn sync_before_view(&mut self, media: &mut MediaCache) {
        let runtime = &self.runtime;
        for view in self.views.values_mut() {
            view.sync_before_view_erased(runtime, media);
        }
    }

    pub fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.runtime.notify_plugin_cookies_updated(plugin_id);
        if let Some(view) = self.views.get_mut(plugin_id) {
            view.on_settings_changed_erased(&self.runtime);
        }
    }

    pub fn init_all(
        &mut self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
    ) -> Task<RouterMessage> {
        let task = self.runtime.init_all(profile, shell_settings);
        let runtime = &self.runtime;
        for view in self.views.values_mut() {
            view.on_init_erased(runtime);
            view.on_shell_settings_changed(shell_settings);
        }
        convert_or_capture_plugin_task(&self.headless_task_sink, task)
    }

    pub fn sync_shell_settings(&mut self, shell_settings: &ShellSettings) {
        self.runtime.sync_shell_settings(shell_settings);
        for view in self.views.values_mut() {
            view.on_shell_settings_changed(shell_settings);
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
        mut write_file: impl FnMut(&Path, &str),
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let pids = self.runtime.registered_ids();
        let mut outcomes = Vec::with_capacity(pids.len());
        for pid in pids {
            let pctx = profile.plugin_context_for(pid, shell_settings);
            let out = self.dispatch_event(
                workspace,
                pid,
                ctx,
                media,
                PluginEvent::ProfilePathsChanged(Box::new(pctx)),
            );
            if persist_settings {
                self.runtime.save_plugin_settings_with_writer(
                    pid,
                    profile,
                    shell_settings,
                    &mut write_file,
                );
            }
            outcomes.push((pid.to_string(), out));
        }
        outcomes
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
        write_file: impl FnMut(&Path, &str),
    ) -> Result<usize, String> {
        let applied = self.runtime.import_all_plugin_settings_with_writer(
            plugins,
            profile,
            shell_settings,
            write_file,
        )?;
        let runtime = &self.runtime;
        for (pid, view) in &mut self.views {
            if plugins.contains_key(pid) {
                view.on_settings_changed_erased(runtime);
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
        write_file: impl FnMut(&Path, &str),
    ) {
        self.runtime
            .reset_all_plugin_settings_with_writer(profile, shell_settings, write_file);
        let runtime = &self.runtime;
        for view in self.views.values_mut() {
            view.on_settings_changed_erased(runtime);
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
        write_file: impl FnMut(&Path, &str),
    ) -> bool {
        let ok = self.runtime.reset_plugin_settings_with_writer(
            plugin_id,
            profile,
            shell_settings,
            write_file,
        );
        if ok && let Some(view) = self.views.get_mut(plugin_id) {
            view.on_settings_changed_erased(&self.runtime);
        }
        ok
    }

    pub fn parse_system_settings_url(input: &str) -> Option<PluginRoute> {
        RuntimeRouter::parse_system_settings_url(input)
    }

    pub fn parse_url(
        &mut self,
        input: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(NavAction<PluginRoute>, Task<RouterMessage>)> {
        let (nav, task) = self.runtime.parse_url(
            input,
            active_route,
            is_private,
            shell_settings,
            is_standalone,
        )?;
        Some((nav, convert_or_capture_plugin_task(&self.headless_task_sink, task)))
    }

    pub fn header_buttons(
        &self,
        active_route: Option<&PluginRoute>,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        is_settings_active: bool,
    ) -> Vec<SidebarHeaderButton<RouterHeaderAction>> {
        let mut buttons = Vec::new();
        for (pid, act) in
            self.runtime
                .sidebar_header_actions(active_route, shell_settings, is_standalone)
        {
            buttons.push(SidebarHeaderButton::Host(SidebarActionSpec {
                icon: act.icon,
                label: act.label,
                is_active: act.is_active,
                action: RouterHeaderAction::PluginAction {
                    plugin_id: pid,
                    action_id: act.action_id,
                },
            }));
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
        let core_ctx = ctx.to_core_context();
        if matches!(event, PluginEvent::AllPrivateClosed)
            && let Some(view) = self.views.get_mut(plugin_id)
        {
            view.on_all_private_closed();
        }
        let (core_out, tab_reset) = self.runtime.dispatch_event_with_meta(
            workspace,
            plugin_id,
            core_ctx,
            media.store_mut(),
            event.clone(),
        );
        if let Some(view) = self.views.get_mut(plugin_id) {
            if let Some(tid) = tab_reset {
                view.on_tab_reset(tid);
            }
            view.after_core_event_erased(
                &mut self.runtime,
                workspace,
                core_ctx,
                media,
                &event,
                core_out,
                &self.headless_task_sink,
            )
        } else {
            map_runtime_outcome_to_iced(core_out, Task::none(), &self.headless_task_sink)
        }
    }

    pub fn dispatch_input(
        &mut self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<PluginRoute, RouterMessage>> {
        let core_ctx = ctx.to_core_context();
        let core_out =
            self.runtime
                .dispatch_input(workspace, plugin_id, core_ctx, media.store_mut(), input)?;
        if let Some(view) = self.views.get_mut(plugin_id) {
            Some(view.after_core_outcome_erased(
                &mut self.runtime,
                workspace,
                core_ctx,
                media,
                core_out,
                &self.headless_task_sink,
            ))
        } else {
            Some(map_runtime_outcome_to_iced(
                core_out,
                Task::none(),
                &self.headless_task_sink,
            ))
        }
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
        for (tid, maybe_route, is_priv) in &fx.stashed_tabs {
            if let Some(r) = maybe_route {
                for (pid, view) in &mut self.views {
                    if pid == &r.plugin_id {
                        let eff_priv =
                            *is_priv || self.runtime.is_tab_private_in_plugin(pid, *tid);
                        view.on_tab_stashed(*tid, eff_priv);
                    } else if *is_priv {
                        view.on_tab_stashed(*tid, true);
                    }
                }
            } else {
                for (pid, view) in &mut self.views {
                    let eff_priv = *is_priv || self.runtime.is_tab_private_in_plugin(pid, *tid);
                    view.on_tab_stashed(*tid, eff_priv);
                }
            }
        }

        for &tid in &fx.discarded_tabs {
            for view in self.views.values_mut() {
                view.on_tab_closed(tid);
            }
        }

        if fx.all_private_closed {
            for view in self.views.values_mut() {
                view.on_all_private_closed();
            }
        }

        for (_, tid, route, _) in &fx.background_opened_tabs {
            for (pid, view) in &mut self.views {
                if pid != &route.plugin_id {
                    view.on_tab_closed(*tid);
                }
            }
        }

        for (wid, tid, kind, _) in &fx.activated_tabs {
            match kind {
                ShellTabKind::View(route) => {
                    for (pid, view) in &mut self.views {
                        if pid != &route.plugin_id {
                            view.on_tab_closed(*tid);
                        }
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
                            .map(|(p, _)| p.to_string());
                        for (pid, view) in &mut self.views {
                            if owner_pid.as_deref() != Some(pid.as_str()) {
                                view.on_tab_closed(*tid);
                            }
                        }
                    }
                }
                ShellTabKind::Blank => {
                    for view in self.views.values_mut() {
                        view.on_tab_closed(*tid);
                    }
                }
            }
        }

        let core_mods = modifiers_to_core(modifiers);
        let views_ref = &self.views;
        let runtime_ref = &self.runtime;
        let supported_containers: HashSet<String> = views_ref
            .iter()
            .filter_map(|(pid, v)| {
                v.supports_custom_container_erased(runtime_ref)
                    .then_some(pid.clone())
            })
            .collect();

        let steps = self.runtime.reconcile_detailed_with_container_filter(
            workspace,
            fx,
            core_mods,
            media.store_mut(),
            shell_settings,
            is_standalone,
            |pid| supported_containers.contains(pid),
        );

        if fx.closed_history_changed || !fx.stashed_tabs.is_empty() || !fx.discarded_tabs.is_empty()
        {
            let base_retained = workspace.retained_closed_tab_ids();
            let runtime = &self.runtime;
            for (pid, view) in &mut self.views {
                let mut retained = base_retained.clone();
                for live_id in runtime.plugin_live_tab_ids(pid) {
                    retained.insert(live_id);
                }
                view.on_prune_closed(&retained);
            }
        }

        self.finalize_reconciled_steps(workspace, media, steps)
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
        let supported_containers: HashSet<String> = self
            .views
            .iter()
            .filter_map(|(pid, v)| {
                v.supports_custom_container_erased(&self.runtime)
                    .then_some(pid.clone())
            })
            .collect();
        let steps = self
            .runtime
            .activate_window_current_tab_detailed_with_container_filter(
                workspace,
                wid,
                ctx.to_core_context(),
                media.store_mut(),
                shell_settings,
                is_standalone,
                |pid| supported_containers.contains(pid),
            );
        self.finalize_reconciled_steps(workspace, media, steps)
    }

    fn finalize_reconciled_steps(
        &mut self,
        workspace: &ShellWorkspace,
        media: &mut MediaCache,
        steps: Vec<bough_runtime::ReconciledPluginStep>,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let mut outcomes = Vec::with_capacity(steps.len());
        for step in steps {
            let out = if let Some(view) = self.views.get_mut(&step.plugin_id) {
                if let Some(tid) = step.tab_reset {
                    view.on_tab_reset(tid);
                }
                if let Some(ref ev) = step.event {
                    view.after_core_event_erased(
                        &mut self.runtime,
                        workspace,
                        step.ctx,
                        media,
                        ev,
                        step.outcome,
                        &self.headless_task_sink,
                    )
                } else {
                    if step.outcome.save_settings || step.outcome.settings_status.is_some() {
                        view.sync_settings_text_areas_erased(&self.runtime);
                    }
                    map_runtime_outcome_to_iced(
                        step.outcome,
                        Task::none(),
                        &self.headless_task_sink,
                    )
                }
            } else {
                map_runtime_outcome_to_iced(step.outcome, Task::none(), &self.headless_task_sink)
            };
            outcomes.push((step.plugin_id, out));
        }
        outcomes
    }

    pub fn homogeneous_container_plugin<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
        container_id: TabId,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(&'static str, Vec<(TabId, &'a PluginRoute)>)> {
        self.runtime.homogeneous_container_plugin_with_filter(
            tab_tree,
            container_id,
            shell_settings,
            is_standalone,
            |pid| {
                self.views
                    .get(pid)
                    .is_some_and(|v| v.supports_custom_container_erased(&self.runtime))
            },
        )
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
        self.runtime.collect_feed_items(
            workspace,
            tab_tree,
            container_id,
            media.store(),
            shell_settings,
            is_standalone,
        )
    }

    pub fn has_any_feed_items(
        &self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        media: &MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> bool {
        self.runtime.has_any_feed_items(
            workspace,
            tab_tree,
            container_id,
            media.store(),
            shell_settings,
            is_standalone,
        )
    }

    pub fn update_plugin(
        &mut self,
        workspace: &ShellWorkspace,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        msg: RouterMessage,
    ) -> PluginOutcome<PluginRoute, RouterMessage> {
        let core_ctx = ctx.to_core_context();
        if let Some(view) = self.views.get_mut(&msg.plugin_id) {
            view.update_erased(
                &mut self.runtime,
                workspace,
                core_ctx,
                media,
                msg.payload,
                &self.headless_task_sink,
            )
        } else {
            let core_out = self
                .runtime
                .update_plugin(workspace, core_ctx, media.store_mut(), msg);
            map_runtime_outcome_to_iced(core_out, Task::none(), &self.headless_task_sink)
        }
    }

    pub fn view_route<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        if let Some(view) = self.views.get(&route.plugin_id) {
            view.view_erased(&self.runtime, workspace, tab_id, route, media, ctx)
        } else if self.runtime.plugin_name(&route.plugin_id).is_some() {
            render_unimplemented_route_card(route, ctx)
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

    #[allow(clippy::too_many_arguments)]
    pub fn view_custom_container<'a>(
        &'a self,
        workspace: &'a ShellWorkspace,
        plugin_id: &str,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        self.views.get(plugin_id)?.view_container_erased(
            &self.runtime,
            workspace,
            container_id,
            descendants,
            media,
            ctx,
        )
    }

    pub fn sync_open_panels(&mut self, dockable_panels: &HashMap<DockablePanelId, DockablePanelState>) {
        let mut by_plugin: HashMap<String, Vec<OpenPanelInfo>> = HashMap::new();
        for (id, st) in dockable_panels {
            if st.is_open {
                by_plugin
                    .entry(id.plugin_id.clone())
                    .or_default()
                    .push(OpenPanelInfo {
                        panel_key: id.panel_key.clone(),
                        tab_id: id.tab_id,
                        pinned_tab_id: st.pinned_tab_id,
                        is_detached: st.is_detached,
                    });
            }
        }
        for panels in by_plugin.values_mut() {
            panels.sort_by(|a, b| (&a.panel_key, a.tab_id).cmp(&(&b.panel_key, b.tab_id)));
        }
        self.runtime.sync_open_panels(&by_plugin);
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
        self.runtime.is_plugin_panel_active(
            workspace,
            plugin_id,
            panel_key,
            target_tab,
            media.store(),
            shell_settings,
            is_standalone,
        )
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
        if !self
            .runtime
            .is_plugin_enabled(plugin_id, shell_settings, is_standalone)
        {
            return None;
        }
        self.views.get(plugin_id)?.view_panel_erased(
            &self.runtime,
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
        let steps = self.runtime.notify_window_resized_detailed(
            workspace,
            active_tab,
            content_width,
            content_height,
            ctx.to_core_context(),
            media.store_mut(),
        );
        self.finalize_reconciled_steps(workspace, media, steps)
    }

    pub fn search_status(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        tab_id: TabId,
        query: &str,
        media: &MediaCache,
    ) -> SearchStatus {
        self.runtime
            .search_status(workspace, plugin_id, tab_id, query, media.store())
    }

    pub fn view_plugin_settings_section<'a>(
        &'a self,
        active_section: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<Element<'a, RouterMessage>> {
        let (pid, sec_id) = if let Some((pid, sec_id)) = active_section.split_once(':') {
            if !self
                .runtime
                .is_plugin_enabled(pid, shell_settings, is_standalone)
            {
                return None;
            }
            self.runtime.plugin_name(pid)?;
            (pid, sec_id.to_string())
        } else {
            if !self
                .runtime
                .is_plugin_enabled(active_section, shell_settings, is_standalone)
            {
                return None;
            }
            let first = self
                .runtime
                .plugin_settings_sections(active_section)
                .into_iter()
                .next()?;
            (active_section, first.id)
        };

        if let Some(view) = self.views.get(pid) {
            Some(view.view_settings_section_erased(&self.runtime, &sec_id, viewport_size, palette))
        } else {
            let spec = self.runtime.plugin_settings_section_spec(
                active_section,
                shell_settings,
                is_standalone,
            )?;
            Some(render_stateless_settings_section_spec(
                spec,
                viewport_size,
                &palette,
            ))
        }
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
        let core_subs = self.runtime.plugin_subscriptions(
            workspace,
            active_tab,
            media.store(),
            shell_settings,
            is_standalone,
        );
        for timer in core_subs.timers {
            subs.push(
                iced::time::every(timer.every)
                    .with(TimerTickMapper {
                        id: timer.id,
                        on_tick: timer.on_tick,
                    })
                    .map(map_timer_tick),
            );
        }
        for wakeup in core_subs.wakeups {
            subs.push(Subscription::run_with(
                WakeupSubData {
                    id: wakeup.id,
                    notify: wakeup.notify,
                    on_wake: wakeup.on_wake,
                },
                build_plugin_wakeup_stream,
            ));
        }
        for pid in self.runtime.registered_ids() {
            if !self
                .runtime
                .is_plugin_enabled(pid, shell_settings, is_standalone)
            {
                continue;
            }
            if let Some(view) = self.views.get(pid) {
                subs.push(view.visual_subscription_erased(
                    &self.runtime,
                    workspace,
                    active_tab,
                    media,
                ));
            }
        }
        Subscription::batch(subs)
    }

    pub(crate) fn into_parts(self) -> (RuntimeRouter, IcedViewTable, HashSet<String>) {
        let custom_containers: HashSet<String> = self
            .views
            .iter()
            .filter_map(|(pid, v)| {
                v.supports_custom_container_erased(&self.runtime)
                    .then_some(pid.clone())
            })
            .collect();
        let table = IcedViewTable {
            views: self.views,
            headless_task_sink: self.headless_task_sink,
        };
        (self.runtime, table, custom_containers)
    }
}

/// Disjoint per-plugin [`PluginView`] map stored alongside [`bough_runtime::ShellCore`] inside
/// [`crate::BrowserShell`] so `&self.core` and `&self.views` / `&mut self.views` borrow without conflict.
#[derive(Default)]
pub struct IcedViewTable {
    views: HashMap<String, Box<dyn ErasedIcedPluginView>>,
    pub(crate) headless_task_sink: Option<HeadlessTaskSink>,
}

impl IcedViewTable {
    pub fn enable_headless_task_capture(&mut self) {
        if self.headless_task_sink.is_none() {
            self.headless_task_sink = Some(Arc::new(std::sync::Mutex::new(Vec::new())));
        }
    }

    pub fn has_captured_plugin_tasks(&self) -> bool {
        self.headless_task_sink
            .as_ref()
            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|t| !t.is_empty()))
    }

    pub(crate) fn take_captured_plugin_tasks(&self) -> Vec<PluginTask<RouterMessage>> {
        self.headless_task_sink
            .as_ref()
            .map(|s| std::mem::take(&mut *s.lock().unwrap_or_else(|e| e.into_inner())))
            .unwrap_or_default()
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.views
            .get(plugin_id)
            .and_then(|v| v.view_any().downcast_ref::<V>())
    }

    pub fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.views
            .get_mut(plugin_id)
            .and_then(|v| v.view_any_mut().downcast_mut::<V>())
    }

    pub fn plugin_settings_text_area_text(
        &self,
        plugin_id: &str,
        area_id: &str,
    ) -> Option<String> {
        self.views
            .get(plugin_id)
            .and_then(|v| v.settings_text_area_text(area_id))
    }

    pub(crate) fn build_settings_text_area_event(
        &self,
        runtime: &RuntimeRouter,
        plugin_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Option<RouterMessage> {
        let view = self.views.get(plugin_id)?;
        for sec in runtime.plugin_settings_sections(plugin_id) {
            if let Some(ev) =
                view.build_settings_text_area_event(runtime, &sec.id, area_id, action.clone())
            {
                return Some(ev);
            }
        }
        None
    }

    pub(crate) fn build_settings_path_browse_event(
        &self,
        runtime: &RuntimeRouter,
        plugin_id: &str,
        section_id: &str,
        label: &str,
    ) -> Option<RouterMessage> {
        self.views
            .get(plugin_id)?
            .build_settings_path_browse_event(runtime, section_id, label)
    }

    pub(crate) fn init_views(&mut self, runtime: &RuntimeRouter, shell_settings: &ShellSettings) {
        for view in self.views.values_mut() {
            view.on_init_erased(runtime);
            view.on_shell_settings_changed(shell_settings);
        }
    }

    pub(crate) fn sync_shell_settings(&mut self, shell_settings: &ShellSettings) {
        for view in self.views.values_mut() {
            view.on_shell_settings_changed(shell_settings);
        }
    }

    pub(crate) fn on_plugin_settings_changed(&mut self, runtime: &RuntimeRouter, plugin_id: &str) {
        if let Some(view) = self.views.get_mut(plugin_id) {
            view.on_settings_changed_erased(runtime);
        }
    }

    pub(crate) fn on_all_plugin_settings_changed(&mut self, runtime: &RuntimeRouter) {
        for view in self.views.values_mut() {
            view.on_settings_changed_erased(runtime);
        }
    }

    pub(crate) fn sync_before_view(&mut self, runtime: &RuntimeRouter, media: &mut MediaCache) {
        for view in self.views.values_mut() {
            view.sync_before_view_erased(runtime, media);
        }
    }

    pub(crate) fn resolve_plugin_input_id(
        &self,
        plugin_id: &str,
        role: &PluginInputRole,
    ) -> Option<iced::widget::Id> {
        self.views
            .get(plugin_id)
            .and_then(|v| v.resolve_input_widget_id(role))
    }

    pub(crate) fn plugin_screenshot_renderer(
        &self,
        runtime: &RuntimeRouter,
        plugin_id: &str,
    ) -> Result<Option<OffscreenScreenshotRenderer>, String> {
        if runtime.plugin_name(plugin_id).is_none() {
            return Err(format!("No plugin registered for '{plugin_id}'"));
        }
        Ok(self
            .views
            .get(plugin_id)
            .and_then(|v| v.render_screenshot()))
    }

    pub(crate) fn preprocess_plugin_message(
        &mut self,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        ctx: CoreUpdateContext,
        media: &mut MediaCache,
        msg: RouterMessage,
    ) -> (String, IcedPreprocessedMessage) {
        let pid = msg.plugin_id;
        if let Some(view) = self.views.get_mut(&pid) {
            let pre = view.preprocess_erased(runtime, workspace, ctx, media, msg.payload);
            (pid, pre)
        } else {
            (pid, IcedPreprocessedMessage::Core(msg.payload))
        }
    }

    pub(crate) fn apply_view_lifecycle(
        &mut self,
        step: &bough_runtime::ViewLifecycleStep,
        runtime: &mut RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &mut MediaCache,
        shell_settings: &ShellSettings,
    ) -> Task<RouterMessage> {
        use bough_runtime::ViewLifecycleStep;

        match step {
            ViewLifecycleStep::TabStashed {
                plugin_id,
                tab_id,
                is_private,
            } => {
                if let Some(pid) = plugin_id {
                    if let Some(v) = self.views.get_mut(pid) {
                        v.on_tab_stashed(*tab_id, *is_private);
                    }
                } else {
                    for (pid, v) in &mut self.views {
                        let eff_priv = *is_private || runtime.is_tab_private_in_plugin(pid, *tab_id);
                        v.on_tab_stashed(*tab_id, eff_priv);
                    }
                }
                Task::none()
            }
            ViewLifecycleStep::NotifyPrivateTabClosed {
                except_plugin_id,
                tab_id,
            } => {
                for (pid, v) in &mut self.views {
                    if pid != except_plugin_id {
                        v.on_tab_stashed(*tab_id, true);
                    }
                }
                Task::none()
            }
            ViewLifecycleStep::TabClosed {
                except_plugin_id,
                tab_id,
            } => {
                for (pid, v) in &mut self.views {
                    if except_plugin_id.as_deref() != Some(pid.as_str()) {
                        v.on_tab_closed(*tab_id);
                    }
                }
                Task::none()
            }
            ViewLifecycleStep::PruneClosed => {
                let base_retained = workspace.retained_closed_tab_ids();
                for (pid, view) in &mut self.views {
                    let mut retained = base_retained.clone();
                    for live_id in runtime.plugin_live_tab_ids(pid) {
                        retained.insert(live_id);
                    }
                    view.on_prune_closed(&retained);
                }
                Task::none()
            }
            ViewLifecycleStep::PurgeAllPrivate => {
                for v in self.views.values_mut() {
                    v.on_all_private_closed();
                }
                Task::none()
            }
            ViewLifecycleStep::ShellSettingsChanged => {
                self.sync_shell_settings(shell_settings);
                Task::none()
            }
            ViewLifecycleStep::PluginSettingsSynced => {
                for v in self.views.values_mut() {
                    v.on_settings_changed_erased(runtime);
                }
                Task::none()
            }
            ViewLifecycleStep::PluginUpdated {
                plugin_id,
                ctx,
                scroll_intents,
            } => {
                if let Some(view) = self.views.get_mut(plugin_id) {
                    view.on_core_updated_erased(runtime, workspace, *ctx, media, scroll_intents)
                } else {
                    Task::none()
                }
            }
            ViewLifecycleStep::PluginEvent {
                plugin_id,
                ctx,
                event,
                tab_reset,
                scroll_intents,
            } => {
                if let Some(view) = self.views.get_mut(plugin_id) {
                    if let Some(tid) = tab_reset {
                        view.on_tab_reset(*tid);
                    }
                    view.on_core_event_erased(
                        runtime,
                        workspace,
                        *ctx,
                        media,
                        event,
                        scroll_intents,
                    )
                } else {
                    Task::none()
                }
            }
        }
    }

    pub fn view_route<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        tab_id: TabId,
        route: &'a PluginRoute,
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, RouterMessage> {
        if let Some(view) = self.views.get(&route.plugin_id) {
            view.view_erased(runtime, workspace, tab_id, route, media, ctx)
        } else if runtime.plugin_name(&route.plugin_id).is_some() {
            render_unimplemented_route_card(route, ctx)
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

    #[allow(clippy::too_many_arguments)]
    pub fn view_custom_container<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        workspace: &'a ShellWorkspace,
        plugin_id: &str,
        container_id: TabId,
        descendants: &[(TabId, &'a PluginRoute)],
        media: &'a MediaCache,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, RouterMessage>> {
        self.views.get(plugin_id)?.view_container_erased(
            runtime,
            workspace,
            container_id,
            descendants,
            media,
            ctx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view_plugin_panel<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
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
        if !runtime.is_plugin_enabled(plugin_id, shell_settings, is_standalone) {
            return None;
        }
        self.views.get(plugin_id)?.view_panel_erased(
            runtime,
            workspace,
            panel_key,
            target_tab,
            media,
            window_size,
            is_detached,
            palette,
        )
    }

    pub fn view_plugin_settings_section<'a>(
        &'a self,
        runtime: &'a RuntimeRouter,
        active_section: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<Element<'a, RouterMessage>> {
        let (pid, sec_id) = if let Some((pid, sec_id)) = active_section.split_once(':') {
            if !runtime.is_plugin_enabled(pid, shell_settings, is_standalone) {
                return None;
            }
            runtime.plugin_name(pid)?;
            (pid, sec_id.to_string())
        } else {
            if !runtime.is_plugin_enabled(active_section, shell_settings, is_standalone) {
                return None;
            }
            let first = runtime
                .plugin_settings_sections(active_section)
                .into_iter()
                .next()?;
            (active_section, first.id)
        };

        if let Some(view) = self.views.get(pid) {
            Some(view.view_settings_section_erased(runtime, &sec_id, viewport_size, palette))
        } else {
            let spec =
                runtime.plugin_settings_section_spec(active_section, shell_settings, is_standalone)?;
            Some(render_stateless_settings_section_spec(
                spec,
                viewport_size,
                &palette,
            ))
        }
    }

    pub fn subscription(
        &self,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        media: &MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Subscription<RouterMessage> {
        let mut subs = Vec::new();
        let core_subs = runtime.plugin_subscriptions(
            workspace,
            active_tab,
            media.store(),
            shell_settings,
            is_standalone,
        );
        for timer in core_subs.timers {
            subs.push(
                iced::time::every(timer.every)
                    .with(TimerTickMapper {
                        id: timer.id,
                        on_tick: timer.on_tick,
                    })
                    .map(map_timer_tick),
            );
        }
        for wakeup in core_subs.wakeups {
            subs.push(Subscription::run_with(
                WakeupSubData {
                    id: wakeup.id,
                    notify: wakeup.notify,
                    on_wake: wakeup.on_wake,
                },
                build_plugin_wakeup_stream,
            ));
        }
        for pid in runtime.registered_ids() {
            if !runtime.is_plugin_enabled(pid, shell_settings, is_standalone) {
                continue;
            }
            if let Some(view) = self.views.get(pid) {
                subs.push(view.visual_subscription_erased(runtime, workspace, active_tab, media));
            }
        }
        Subscription::batch(subs)
    }

    pub fn supports_custom_container_view(&self, runtime: &RuntimeRouter, plugin_id: &str) -> bool {
        self.views
            .get(plugin_id)
            .is_some_and(|v| v.supports_custom_container_erased(runtime))
    }
}

/// Borrowed read-only handle combining [`RuntimeRouter`] and [`IcedViewTable`] returned by
/// [`crate::BrowserShell::router`].
#[derive(Clone, Copy)]
pub struct ViewRouterRef<'a> {
    pub(crate) runtime: &'a RuntimeRouter,
    pub(crate) views: &'a IcedViewTable,
}

impl Deref for ViewRouterRef<'_> {
    type Target = RuntimeRouter;

    fn deref(&self) -> &Self::Target {
        self.runtime
    }
}

impl<'a> ViewRouterRef<'a> {
    pub fn runtime(&self) -> &'a RuntimeRouter {
        self.runtime
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&'a V> {
        self.views.plugin_view::<V>(plugin_id)
    }

    pub fn plugin_settings_text_area_text(
        &self,
        plugin_id: &str,
        area_id: &str,
    ) -> Option<String> {
        self.views.plugin_settings_text_area_text(plugin_id, area_id)
    }

    pub fn header_buttons(
        &self,
        active_route: Option<&PluginRoute>,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        is_settings_active: bool,
    ) -> Vec<SidebarHeaderButton<RouterHeaderAction>> {
        let mut buttons = Vec::new();
        for (pid, act) in
            self.runtime
                .sidebar_header_actions(active_route, shell_settings, is_standalone)
        {
            buttons.push(SidebarHeaderButton::Host(SidebarActionSpec {
                icon: act.icon,
                label: act.label,
                is_active: act.is_active,
                action: RouterHeaderAction::PluginAction {
                    plugin_id: pid,
                    action_id: act.action_id,
                },
            }));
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

    pub fn homogeneous_container_plugin<'t>(
        &self,
        tab_tree: &'t TabTree<PluginRoute>,
        container_id: TabId,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<(&'static str, Vec<(TabId, &'t PluginRoute)>)> {
        self.runtime.homogeneous_container_plugin_with_filter(
            tab_tree,
            container_id,
            shell_settings,
            is_standalone,
            |pid| self.views.supports_custom_container_view(self.runtime, pid),
        )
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
        self.runtime.collect_feed_items(
            workspace,
            tab_tree,
            container_id,
            media.store(),
            shell_settings,
            is_standalone,
        )
    }

    pub fn has_any_feed_items(
        &self,
        workspace: &ShellWorkspace,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        media: &MediaCache,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> bool {
        self.runtime.has_any_feed_items(
            workspace,
            tab_tree,
            container_id,
            media.store(),
            shell_settings,
            is_standalone,
        )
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
        self.runtime.is_plugin_panel_active(
            workspace,
            plugin_id,
            panel_key,
            target_tab,
            media.store(),
            shell_settings,
            is_standalone,
        )
    }

    pub fn search_status(
        &self,
        workspace: &ShellWorkspace,
        plugin_id: &str,
        tab_id: TabId,
        query: &str,
        media: &MediaCache,
    ) -> SearchStatus {
        self.runtime
            .search_status(workspace, plugin_id, tab_id, query, media.store())
    }

    pub fn view_route<'r>(
        &self,
        workspace: &'r ShellWorkspace,
        tab_id: TabId,
        route: &'r PluginRoute,
        media: &'r MediaCache,
        ctx: PluginViewContext<'r>,
    ) -> Element<'r, RouterMessage>
    where
        'a: 'r,
    {
        self.views
            .view_route(self.runtime, workspace, tab_id, route, media, ctx)
    }

    pub fn view_custom_container<'r>(
        &self,
        workspace: &'r ShellWorkspace,
        plugin_id: &str,
        container_id: TabId,
        descendants: &[(TabId, &'r PluginRoute)],
        media: &'r MediaCache,
        ctx: PluginViewContext<'r>,
    ) -> Option<Element<'r, RouterMessage>>
    where
        'a: 'r,
    {
        self.views.view_custom_container(
            self.runtime,
            workspace,
            plugin_id,
            container_id,
            descendants,
            media,
            ctx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view_plugin_panel<'r>(
        &self,
        workspace: &'r ShellWorkspace,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
        media: &'r MediaCache,
        window_size: iced::Size,
        is_detached: bool,
        palette: AppPalette,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<DockablePanelContent<'r, RouterMessage>>
    where
        'a: 'r,
    {
        self.views.view_plugin_panel(
            self.runtime,
            workspace,
            plugin_id,
            panel_key,
            target_tab,
            media,
            window_size,
            is_detached,
            palette,
            shell_settings,
            is_standalone,
        )
    }

    pub fn view_plugin_settings_section<'r>(
        &self,
        active_section: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Option<Element<'r, RouterMessage>>
    where
        'a: 'r,
    {
        self.views.view_plugin_settings_section(
            self.runtime,
            active_section,
            viewport_size,
            palette,
            shell_settings,
            is_standalone,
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
        self.views.subscription(
            self.runtime,
            workspace,
            active_tab,
            media,
            shell_settings,
            is_standalone,
        )
    }
}

/// Borrowed mutable handle combining `&mut RuntimeRouter` and `&mut IcedViewTable` returned by
/// [`crate::BrowserShell::router_mut`].
pub struct ViewRouterMut<'a> {
    pub(crate) runtime: &'a mut RuntimeRouter,
    pub(crate) views: &'a mut IcedViewTable,
}

impl Deref for ViewRouterMut<'_> {
    type Target = RuntimeRouter;

    fn deref(&self) -> &Self::Target {
        self.runtime
    }
}

impl DerefMut for ViewRouterMut<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.runtime
    }
}

impl ViewRouterMut<'_> {
    pub fn runtime(&self) -> &RuntimeRouter {
        self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut RuntimeRouter {
        self.runtime
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.views.plugin_view::<V>(plugin_id)
    }

    pub fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.views.plugin_view_mut::<V>(plugin_id)
    }

    pub fn split_runtime_and_view_mut<V: 'static>(
        &mut self,
        plugin_id: &str,
    ) -> (&RuntimeRouter, Option<&mut V>) {
        let view = self.views.plugin_view_mut::<V>(plugin_id);
        (&*self.runtime, view)
    }

    pub fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.runtime.notify_plugin_cookies_updated(plugin_id);
        self.views.on_plugin_settings_changed(self.runtime, plugin_id);
    }

    pub fn sync_shell_settings(&mut self, shell_settings: &ShellSettings) {
        self.runtime.sync_shell_settings(shell_settings);
        self.views.sync_shell_settings(shell_settings);
    }

    pub(crate) fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        write_file: impl FnMut(&Path, &str),
    ) -> Result<usize, String> {
        let applied = self.runtime.import_all_plugin_settings_with_writer(
            plugins,
            profile,
            shell_settings,
            write_file,
        )?;
        for (pid, view) in &mut self.views.views {
            if plugins.contains_key(pid) {
                view.on_settings_changed_erased(self.runtime);
            }
        }
        Ok(applied)
    }

    pub(crate) fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        write_file: impl FnMut(&Path, &str),
    ) {
        self.runtime
            .reset_all_plugin_settings_with_writer(profile, shell_settings, write_file);
        self.views.on_all_plugin_settings_changed(self.runtime);
    }

    pub(crate) fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        write_file: impl FnMut(&Path, &str),
    ) -> bool {
        let ok = self.runtime.reset_plugin_settings_with_writer(
            plugin_id,
            profile,
            shell_settings,
            write_file,
        );
        if ok {
            self.views.on_plugin_settings_changed(self.runtime, plugin_id);
        }
        ok
    }
}
