//! `ViewRouter` composing `scry_runtime::RuntimeRouter` with immediate-mode `PluginView`s.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::path::Path;

use scry_core::{
    KeyModifiers, PluginCliSubcommand, PluginKeybindSpec, ShellSettings, ShellTabKind, TabId,
    WorkspaceEffects,
};
use scry_runtime::{
    CliDispatchHost, FocusTarget, MediaStore, PluginCore, PluginEvent, PluginOutcome, PluginRoute,
    PluginRouteMeta, PluginSettingsSummary, PluginSnapshot, PluginTopology, PluginUpdateContext,
    RouterMessage, RuntimeRouter, RuntimeWindowId, SYSTEM_PLUGIN_ID, ScrollIntent,
    SettingsPluginHost, ShellProfile, ShellWorkspace, ViewLifecycleStep, collect_view_descendants,
};

use crate::plugin::{
    EguiPanelMeta, EguiViewContext, OffscreenScreenshotRenderer, PlaceholderPluginView, PluginView,
    ViewPlugin, unimplemented_route_placeholder,
};
use crate::theme::AppPalette;

#[allow(clippy::too_many_arguments)]
trait ErasedEguiPluginView: Send + 'static {
    fn view_any(&self) -> &dyn Any;
    fn view_any_mut(&mut self) -> &mut dyn Any;

    fn supports_custom_container_view(&self, runtime: &RuntimeRouter) -> bool;

    fn ui_erased(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        tab_id: TabId,
        route: &PluginRoute,
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    );

    fn ui_container_erased(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    ) -> bool;

    fn panel_meta_erased(
        &self,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta>;

    fn ui_panel_erased(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        panel_key: &str,
        target_tab: Option<TabId>,
        palette: &AppPalette,
        is_detached: bool,
        out_messages: &mut Vec<RouterMessage>,
    ) -> Option<EguiPanelMeta>;

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer>;

    fn on_scroll_intent(&mut self, intent: &ScrollIntent);
    fn on_focus_target(&mut self, target: &FocusTarget, ctx: &egui::Context);
    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool);
    fn on_tab_closed(&mut self, tab_id: TabId);
    fn on_tab_reset(&mut self, tab_id: TabId);
    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>);
    fn on_all_private_closed(&mut self);
}

struct ViewSlotWrapper<C: PluginCore, V: PluginView<C>> {
    plugin_id: &'static str,
    view: V,
    _marker: PhantomData<fn() -> C>,
}

impl<C: PluginCore, V: PluginView<C>> ViewSlotWrapper<C, V> {
    fn new(plugin_id: &'static str, view: V) -> Self {
        Self {
            plugin_id,
            view,
            _marker: PhantomData,
        }
    }
}

fn route_to_meta(route: &PluginRoute) -> PluginRouteMeta {
    PluginRouteMeta {
        canonical_uri: (!route.uri.is_empty()).then(|| route.uri.clone()),
        default_title: route.title.clone(),
        icon: route.icon.clone(),
        display_type: route.display_type.clone(),
    }
}

impl<C: PluginCore, V: PluginView<C>> ErasedEguiPluginView for ViewSlotWrapper<C, V> {
    fn view_any(&self) -> &dyn Any {
        &self.view
    }

    fn view_any_mut(&mut self) -> &mut dyn Any {
        &mut self.view
    }

    fn supports_custom_container_view(&self, runtime: &RuntimeRouter) -> bool {
        let Some(core) = runtime.plugin::<C>(self.plugin_id) else {
            return false;
        };
        core.supports_custom_container() && self.view.supports_custom_container_view(core)
    }

    fn ui_erased(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        tab_id: TabId,
        route: &PluginRoute,
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    ) {
        let Some((core, tabs)) = runtime.plugin_with_tabs::<C>(self.plugin_id) else {
            return;
        };
        let Some(typed_route) = route.typed::<C::Route>() else {
            unimplemented_route_placeholder(ui, &route_to_meta(route), &ctx.palette);
            return;
        };
        let open_panels = runtime.open_panels_for(self.plugin_id);
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, self.plugin_id, Some(tab_id), open_panels),
            media,
        };
        let pid = self.plugin_id;
        let mut emit = |msg: C::Message| {
            out_messages.push(RouterMessage::new(pid, msg));
        };
        self.view
            .ui(ui, core, tab_id, typed_route, snap, ctx, &mut emit);
    }

    fn ui_container_erased(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    ) -> bool {
        let Some((core, tabs)) = runtime.plugin_with_tabs::<C>(self.plugin_id) else {
            return false;
        };
        if !core.supports_custom_container() || !self.view.supports_custom_container_view(core) {
            return false;
        }
        let typed_desc: Vec<(TabId, C::Route)> = descendants
            .iter()
            .filter_map(|(tid, r)| Some((*tid, r.typed::<C::Route>()?.clone())))
            .collect();
        let open_panels = runtime.open_panels_for(self.plugin_id);
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(
                workspace,
                self.plugin_id,
                Some(container_id),
                open_panels,
            ),
            media,
        };
        let pid = self.plugin_id;
        let mut emit = |msg: C::Message| {
            out_messages.push(RouterMessage::new(pid, msg));
        };
        self.view.ui_container(
            ui,
            core,
            container_id,
            &typed_desc,
            snap,
            ctx,
            &mut emit,
        )
    }

    fn panel_meta_erased(
        &self,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta> {
        let (core, tabs) = runtime.plugin_with_tabs::<C>(self.plugin_id)?;
        let open_panels = runtime.open_panels_for(self.plugin_id);
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, self.plugin_id, target_tab, open_panels),
            media,
        };
        self.view.panel_meta(core, panel_key, target_tab, snap)
    }

    fn ui_panel_erased(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        panel_key: &str,
        target_tab: Option<TabId>,
        palette: &AppPalette,
        is_detached: bool,
        out_messages: &mut Vec<RouterMessage>,
    ) -> Option<EguiPanelMeta> {
        let (core, tabs) = runtime.plugin_with_tabs::<C>(self.plugin_id)?;
        let open_panels = runtime.open_panels_for(self.plugin_id);
        let snap = PluginSnapshot {
            tabs,
            topology: PluginTopology::new(workspace, self.plugin_id, target_tab, open_panels),
            media,
        };
        let pid = self.plugin_id;
        let mut emit = |msg: C::Message| {
            out_messages.push(RouterMessage::new(pid, msg));
        };
        self.view.ui_panel(
            ui,
            core,
            panel_key,
            target_tab,
            snap,
            palette,
            is_detached,
            &mut emit,
        )
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        self.view.render_screenshot()
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        self.view.on_scroll_intent(intent);
    }

    fn on_focus_target(&mut self, target: &FocusTarget, ctx: &egui::Context) {
        self.view.on_focus_target(target, ctx);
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

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.view.on_prune_closed(retained_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.view.on_all_private_closed();
    }
}

/// Type-erased `(PluginCore, PluginView)` registration bundle for [`ViewRouter`].
pub struct RegisteredPluginBundle {
    register_fn: Box<dyn FnOnce(&mut ViewRouter) + Send>,
}

impl RegisteredPluginBundle {
    pub fn from_core_and_view<C: PluginCore, V: PluginView<C>>(core: C, view: V) -> Self {
        Self {
            register_fn: Box::new(move |router: &mut ViewRouter| {
                router.register_core_and_view(core, view);
            }),
        }
    }

    pub fn from_core_only<C: PluginCore>(core: C) -> Self {
        Self::from_core_and_view(core, PlaceholderPluginView::<C>::new())
    }
}

/// Trait implemented by plugins (under `feature = "egui"`) or [`ViewPlugin<C, V>`] so they can be
/// passed directly to [`ViewRouter::register_plugin`] and [`ViewRouter::with_plugin`].
pub trait IntoRegisteredPlugin {
    fn into_registered_plugin(self) -> RegisteredPluginBundle;
}

impl IntoRegisteredPlugin for RegisteredPluginBundle {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        self
    }
}

impl<C: PluginCore, V: PluginView<C>> IntoRegisteredPlugin for ViewPlugin<C, V> {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self.core, self.view)
    }
}

/// Disjoint immediate-mode `PluginView` table owned alongside [`scry_runtime::ShellCore`] inside
/// [`crate::BrowserShell`] so `&ShellCore` and `&mut EguiViewTable` borrow simultaneously with zero
/// borrow conflict.
#[derive(Default)]
pub(crate) struct EguiViewTable {
    views: HashMap<String, Box<dyn ErasedEguiPluginView>>,
}

impl EguiViewTable {
    pub(crate) fn insert<C: PluginCore, V: PluginView<C>>(&mut self, plugin_id: &'static str, view: V) {
        self.views.insert(
            plugin_id.to_string(),
            Box::new(ViewSlotWrapper::new(plugin_id, view)),
        );
    }

    pub(crate) fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.views
            .get(plugin_id)
            .and_then(|v| v.view_any().downcast_ref::<V>())
    }

    pub(crate) fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.views
            .get_mut(plugin_id)
            .and_then(|v| v.view_any_mut().downcast_mut::<V>())
    }

    pub(crate) fn supports_custom_container_view(
        &self,
        runtime: &RuntimeRouter,
        plugin_id: &str,
    ) -> bool {
        self.views
            .get(plugin_id)
            .is_some_and(|v| v.supports_custom_container_view(runtime))
    }

    pub(crate) fn custom_container_plugin_set(&self, runtime: &RuntimeRouter) -> HashSet<String> {
        self.views
            .iter()
            .filter(|(_, v)| v.supports_custom_container_view(runtime))
            .map(|(pid, _)| pid.clone())
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ui_plugin_tab(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        tab_id: TabId,
        route: &PluginRoute,
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    ) {
        if let Some(view) = self.views.get_mut(&route.plugin_id) {
            view.ui_erased(
                ui,
                runtime,
                workspace,
                media,
                tab_id,
                route,
                ctx,
                out_messages,
            );
        } else {
            unimplemented_route_placeholder(ui, &route_to_meta(route), &ctx.palette);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ui_plugin_container(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        plugin_id: &str,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    ) -> bool {
        let Some(view) = self.views.get_mut(plugin_id) else {
            return false;
        };
        view.ui_container_erased(
            ui,
            runtime,
            workspace,
            media,
            container_id,
            descendants,
            ctx,
            out_messages,
        )
    }

    pub(crate) fn panel_meta(
        &self,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta> {
        let view = self.views.get(plugin_id)?;
        view.panel_meta_erased(runtime, workspace, media, panel_key, target_tab)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ui_plugin_panel(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &RuntimeRouter,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
        palette: &AppPalette,
        is_detached: bool,
        out_messages: &mut Vec<RouterMessage>,
    ) -> Option<EguiPanelMeta> {
        let view = self.views.get_mut(plugin_id)?;
        view.ui_panel_erased(
            ui,
            runtime,
            workspace,
            media,
            panel_key,
            target_tab,
            palette,
            is_detached,
            out_messages,
        )
    }

    pub(crate) fn plugin_screenshot_renderer(
        &self,
        plugin_id: &str,
    ) -> Result<Option<OffscreenScreenshotRenderer>, String> {
        let Some(view) = self.views.get(plugin_id) else {
            return Err(format!("Unknown plugin '{plugin_id}' for screenshot"));
        };
        Ok(view.render_screenshot())
    }

    pub(crate) fn notify_scroll_intents(&mut self, plugin_id: &str, intents: &[ScrollIntent]) {
        if let Some(view) = self.views.get_mut(plugin_id) {
            for intent in intents {
                view.on_scroll_intent(intent);
            }
        }
    }

    pub(crate) fn notify_focus_target(
        &mut self,
        plugin_id: &str,
        target: &FocusTarget,
        ctx: &egui::Context,
    ) {
        if let Some(view) = self.views.get_mut(plugin_id) {
            view.on_focus_target(target, ctx);
        }
    }

    pub(crate) fn apply_view_lifecycle(
        &mut self,
        step: &ViewLifecycleStep,
        workspace: &ShellWorkspace,
    ) {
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
                    for v in self.views.values_mut() {
                        v.on_tab_stashed(*tab_id, *is_private);
                    }
                }
            }
            ViewLifecycleStep::NotifyPrivateTabClosed {
                except_plugin_id,
                tab_id,
            } => {
                for (pid, v) in &mut self.views {
                    if pid != except_plugin_id {
                        v.on_tab_closed(*tab_id);
                    }
                }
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
            }
            ViewLifecycleStep::PruneClosed => {
                let mut retained = workspace.all_live_tab_ids();
                retained.extend(workspace.retained_closed_tab_ids());
                for v in self.views.values_mut() {
                    v.on_prune_closed(&retained);
                }
            }
            ViewLifecycleStep::PurgeAllPrivate => {
                for v in self.views.values_mut() {
                    v.on_all_private_closed();
                }
            }
            ViewLifecycleStep::PluginEvent {
                plugin_id,
                tab_reset: Some(tid),
                ..
            } => {
                if let Some(v) = self.views.get_mut(plugin_id) {
                    v.on_tab_reset(*tid);
                }
            }
            ViewLifecycleStep::PluginEvent { .. }
            | ViewLifecycleStep::ShellSettingsChanged
            | ViewLifecycleStep::PluginSettingsSynced
            | ViewLifecycleStep::PluginUpdated { .. } => {}
        }
    }
}

/// Borrowed read-only handle combining [`RuntimeRouter`] and [`EguiViewTable`] returned by
/// [`crate::BrowserShell::router`].
pub struct ViewRouterRef<'a> {
    pub(crate) runtime: &'a RuntimeRouter,
    pub(crate) views: &'a EguiViewTable,
}

impl Deref for ViewRouterRef<'_> {
    type Target = RuntimeRouter;

    fn deref(&self) -> &Self::Target {
        self.runtime
    }
}

impl ViewRouterRef<'_> {
    pub fn runtime(&self) -> &RuntimeRouter {
        self.runtime
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.views.plugin_view::<V>(plugin_id)
    }

    pub fn supports_custom_container_view(&self, plugin_id: &str) -> bool {
        self.views
            .supports_custom_container_view(self.runtime, plugin_id)
    }

    pub fn panel_meta(
        &self,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta> {
        self.views
            .panel_meta(self.runtime, workspace, media, plugin_id, panel_key, target_tab)
    }

    pub fn plugin_screenshot_renderer(
        &self,
        plugin_id: &str,
    ) -> Result<Option<OffscreenScreenshotRenderer>, String> {
        self.views.plugin_screenshot_renderer(plugin_id)
    }
}

impl CliDispatchHost for ViewRouterRef<'_> {
    fn cli_subcommand_specs(&self) -> Vec<(&'static str, &'static [PluginCliSubcommand])> {
        self.runtime.cli_subcommand_specs()
    }

    fn claim_plugin_for_cli_url(
        &self,
        profile: &ShellProfile,
        url: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        explicit_config: Option<&std::path::Path>,
    ) -> Option<&'static str> {
        self.runtime.claim_plugin_for_cli_url(
            profile,
            url,
            shell_settings,
            is_standalone,
            explicit_config,
        )
    }

    fn execute_shell_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.runtime
            .execute_shell_cli(profile, shell_settings, subcommand, args)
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

/// Borrowed mutable handle combining [`RuntimeRouter`] and [`EguiViewTable`] returned by
/// [`crate::BrowserShell::router_mut`].
pub struct ViewRouterMut<'a> {
    pub(crate) runtime: &'a mut RuntimeRouter,
    pub(crate) views: &'a mut EguiViewTable,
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

    pub fn supports_custom_container_view(&self, plugin_id: &str) -> bool {
        self.views
            .supports_custom_container_view(self.runtime, plugin_id)
    }
}

impl SettingsPluginHost for ViewRouterMut<'_> {
    fn registered_ids(&self) -> Vec<&str> {
        self.runtime.registered_ids()
    }

    fn settings_summaries(
        &self,
        settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        self.runtime.settings_summaries(settings, is_standalone)
    }

    fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec> {
        self.runtime.plugin_keybind_specs(plugin_id)
    }

    fn legacy_shared_keybind_migrations(
        &self,
    ) -> Vec<(&str, &'static [(&'static str, &'static str)])> {
        self.runtime
            .legacy_shared_keybind_migrations()
            .into_iter()
            .map(|(pid, m)| (pid as &str, m))
            .collect()
    }

    fn recompile_plugin_keybinds(&mut self, settings: &ShellSettings) {
        self.runtime.recompile_plugin_keybinds(settings);
    }

    fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        self.runtime.export_all_plugin_settings()
    }

    fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> Result<usize, String> {
        self.runtime
            .import_all_plugin_settings_with_writer(plugins, profile, settings, write_fn)
    }

    fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.runtime
            .save_plugin_settings_with_writer(plugin_id, profile, settings, write_fn);
    }

    fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> bool {
        self.runtime
            .reset_plugin_settings_with_writer(plugin_id, profile, settings, write_fn)
    }

    fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.runtime
            .reset_all_plugin_settings_with_writer(profile, settings, write_fn);
    }

    fn plugin_cookie_store(&self, plugin_id: &str) -> Option<scry_runtime::SharedCookieStore> {
        self.runtime.plugin_cookie_store(plugin_id)
    }

    fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<scry_core::CookieDomainSpec> {
        self.runtime.plugin_cookie_domains(plugin_id)
    }

    fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.runtime.notify_plugin_cookies_updated(plugin_id);
    }

    fn sync_shell_settings(&mut self, settings: &ShellSettings) {
        self.runtime.sync_shell_settings(settings);
    }

    fn enabled_plugin_cookie_targets(
        &self,
        settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<scry_runtime::PluginCookieTarget> {
        self.runtime
            .enabled_plugin_cookie_targets(settings, is_standalone)
    }
}

/// Multi-plugin `egui` routing coordinator composing [`RuntimeRouter`] with per-plugin [`PluginView`]s.
#[derive(Default)]
pub struct ViewRouter {
    runtime: RuntimeRouter,
    views: EguiViewTable,
    last_routes_by_plugin: HashMap<String, HashMap<TabId, PluginRoute>>,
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

impl ViewRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn into_parts(self) -> (RuntimeRouter, EguiViewTable, HashSet<String>) {
        let custom = self.views.custom_container_plugin_set(&self.runtime);
        (self.runtime, self.views, custom)
    }

    pub fn runtime(&self) -> &RuntimeRouter {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut RuntimeRouter {
        &mut self.runtime
    }

    pub fn register_core_and_view<C: PluginCore, V: PluginView<C>>(&mut self, core: C, view: V) {
        let pid = core.id();
        self.runtime.register_plugin(core);
        self.views.insert(pid, view);
    }

    pub fn with_core_and_view<C: PluginCore, V: PluginView<C>>(mut self, core: C, view: V) -> Self {
        self.register_core_and_view(core, view);
        self
    }

    pub fn register_core_only<C: PluginCore>(&mut self, core: C) {
        self.register_core_and_view(core, PlaceholderPluginView::<C>::new());
    }

    pub fn with_core_only<C: PluginCore>(mut self, core: C) -> Self {
        self.register_core_only(core);
        self
    }

    pub fn register_plugin<P: IntoRegisteredPlugin>(&mut self, plugin: P) {
        let bundle = plugin.into_registered_plugin();
        (bundle.register_fn)(self);
    }

    pub fn with_plugin<P: IntoRegisteredPlugin>(mut self, plugin: P) -> Self {
        self.register_plugin(plugin);
        self
    }

    pub fn with_initial_tab(mut self, parent_idx: Option<usize>, route: PluginRoute) -> Self {
        self.runtime = std::mem::take(&mut self.runtime).with_initial_tab(parent_idx, route);
        self
    }

    pub fn with_initial_typed_tab<C: PluginCore>(
        mut self,
        plugin_id: &str,
        parent_idx: Option<usize>,
        route: &C::Route,
    ) -> Self {
        self.runtime =
            std::mem::take(&mut self.runtime).with_initial_typed_tab::<C>(plugin_id, parent_idx, route);
        self
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.views.plugin_view::<V>(plugin_id)
    }

    pub fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.views.plugin_view_mut::<V>(plugin_id)
    }

    pub fn supports_custom_container_view(&self, plugin_id: &str) -> bool {
        self.views
            .supports_custom_container_view(&self.runtime, plugin_id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui_plugin_tab(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        tab_id: TabId,
        route: &PluginRoute,
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    ) {
        self.views.ui_plugin_tab(
            ui,
            &self.runtime,
            workspace,
            media,
            tab_id,
            route,
            ctx,
            out_messages,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui_plugin_container(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        plugin_id: &str,
        container_id: TabId,
        descendants: &[(TabId, &PluginRoute)],
        ctx: &EguiViewContext<'_>,
        out_messages: &mut Vec<RouterMessage>,
    ) -> bool {
        self.views.ui_plugin_container(
            ui,
            &self.runtime,
            workspace,
            media,
            plugin_id,
            container_id,
            descendants,
            ctx,
            out_messages,
        )
    }

    pub fn panel_meta(
        &self,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta> {
        self.views
            .panel_meta(&self.runtime, workspace, media, plugin_id, panel_key, target_tab)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui_plugin_panel(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &ShellWorkspace,
        media: &MediaStore,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
        palette: &AppPalette,
        is_detached: bool,
        out_messages: &mut Vec<RouterMessage>,
    ) -> Option<EguiPanelMeta> {
        self.views.ui_plugin_panel(
            ui,
            &self.runtime,
            workspace,
            media,
            plugin_id,
            panel_key,
            target_tab,
            palette,
            is_detached,
            out_messages,
        )
    }

    pub fn plugin_screenshot_renderer(
        &self,
        plugin_id: &str,
    ) -> Result<Option<OffscreenScreenshotRenderer>, String> {
        self.views.plugin_screenshot_renderer(plugin_id)
    }

    pub fn notify_scroll_intents(&mut self, plugin_id: &str, intents: &[ScrollIntent]) {
        self.views.notify_scroll_intents(plugin_id, intents);
    }

    pub fn notify_focus_target(
        &mut self,
        plugin_id: &str,
        target: &FocusTarget,
        ctx: &egui::Context,
    ) {
        self.views.notify_focus_target(plugin_id, target, ctx);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_all(
        &mut self,
        workspace: &ShellWorkspace,
        fx: &WorkspaceEffects<RuntimeWindowId, PluginRoute>,
        modifiers: KeyModifiers,
        media: &mut MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        for (tid, maybe_route, is_priv) in &fx.stashed_tabs {
            if let Some(r) = maybe_route {
                if let Some(v) = self.views.views.get_mut(&r.plugin_id) {
                    v.on_tab_stashed(*tid, *is_priv);
                }
                if *is_priv {
                    for (pid, v) in &mut self.views.views {
                        if pid != &r.plugin_id {
                            v.on_tab_closed(*tid);
                        }
                    }
                }
            } else {
                for v in self.views.views.values_mut() {
                    v.on_tab_stashed(*tid, *is_priv);
                }
            }
        }

        for &tid in &fx.discarded_tabs {
            for v in self.views.views.values_mut() {
                v.on_tab_closed(tid);
            }
            for map in self.last_routes_by_plugin.values_mut() {
                map.remove(&tid);
            }
        }

        for (_, tid, kind, _) in &fx.activated_tabs {
            match kind {
                ShellTabKind::View(route) => {
                    for (pid, v) in &mut self.views.views {
                        if pid != &route.plugin_id {
                            v.on_tab_closed(*tid);
                        }
                    }
                    let prev_map = self
                        .last_routes_by_plugin
                        .entry(route.plugin_id.clone())
                        .or_default();
                    let was_reset = prev_map
                        .get(tid)
                        .is_some_and(|prev| !self.runtime.routes_match(prev, route));
                    if was_reset && let Some(v) = self.views.views.get_mut(&route.plugin_id) {
                        v.on_tab_reset(*tid);
                    }
                    prev_map.insert(*tid, route.clone());
                }
                ShellTabKind::Container => {
                    let keep_pid = workspace
                        .window_ids()
                        .iter()
                        .filter_map(|w| workspace.window(*w))
                        .find(|win| win.tab_tree().nodes.contains_key(tid))
                        .and_then(|win| {
                            self.runtime.homogeneous_container_plugin(
                                win.tab_tree(),
                                *tid,
                                shell_settings,
                                is_standalone,
                            )
                        })
                        .map(|(pid, _)| pid.to_string());
                    for (pid, v) in &mut self.views.views {
                        if keep_pid.as_deref() != Some(pid.as_str()) {
                            v.on_tab_closed(*tid);
                        }
                    }
                }
                ShellTabKind::Blank => {
                    for v in self.views.views.values_mut() {
                        v.on_tab_closed(*tid);
                    }
                }
            }
        }

        if fx.closed_history_changed || !fx.stashed_tabs.is_empty() || !fx.discarded_tabs.is_empty()
        {
            let mut retained = workspace.all_live_tab_ids();
            retained.extend(workspace.retained_closed_tab_ids());
            for v in self.views.views.values_mut() {
                v.on_prune_closed(&retained);
            }
        }

        if fx.all_private_closed {
            for v in self.views.views.values_mut() {
                v.on_all_private_closed();
            }
        }

        self.runtime.reconcile(
            workspace,
            fx,
            modifiers,
            media,
            shell_settings,
            is_standalone,
        )
    }

    pub fn activate_window_current_tab(
        &mut self,
        workspace: &ShellWorkspace,
        wid: RuntimeWindowId,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let Some(win) = workspace.window(wid) else {
            return Vec::new();
        };
        let Some(active_id) = win.active_tab_id() else {
            return Vec::new();
        };
        let tree = win.tab_tree();
        let is_priv = tree.is_private_context(Some(active_id));
        let Some(node) = tree.nodes.get(&active_id) else {
            return Vec::new();
        };
        match &node.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID
                    || !self
                        .runtime
                        .is_plugin_enabled(&route.plugin_id, shell_settings, is_standalone)
                {
                    return Vec::new();
                }
                let out = self.runtime.dispatch_event(
                    workspace,
                    &route.plugin_id,
                    ctx,
                    media,
                    PluginEvent::TabActivated {
                        tab_id: active_id,
                        route: route.clone(),
                        is_private: is_priv,
                    },
                );
                vec![(route.plugin_id.clone(), out)]
            }
            ShellTabKind::Container => {
                let mut descendants = Vec::new();
                collect_view_descendants(tree, active_id, &mut descendants);
                if let Some((pid, _)) = self.runtime.homogeneous_container_plugin(
                    tree,
                    active_id,
                    shell_settings,
                    is_standalone,
                ) {
                    let owned_desc = descendants
                        .into_iter()
                        .map(|(tid, r)| (tid, r.clone()))
                        .collect();
                    let out = self.runtime.dispatch_event(
                        workspace,
                        pid,
                        ctx,
                        media,
                        PluginEvent::ContainerActivated {
                            container_id: active_id,
                            descendants: owned_desc,
                            is_private: is_priv,
                        },
                    );
                    return vec![(pid.to_string(), out)];
                }
                Vec::new()
            }
            ShellTabKind::Blank => Vec::new(),
        }
    }

    pub fn notify_window_resized(
        &mut self,
        workspace: &ShellWorkspace,
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
        ctx: PluginUpdateContext,
        media: &mut MediaStore,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        let pids: Vec<String> = self
            .runtime
            .registered_ids()
            .into_iter()
            .map(str::to_string)
            .collect();
        let mut out = Vec::with_capacity(pids.len());
        for pid in pids {
            let pout = self.runtime.dispatch_event(
                workspace,
                &pid,
                ctx,
                media,
                PluginEvent::WindowResized {
                    active_tab,
                    content_width,
                    content_height,
                },
            );
            out.push((pid, pout));
        }
        out
    }

    pub fn plugin_cookie_store(
        &self,
        plugin_id: &str,
    ) -> Option<scry_runtime::SharedCookieStore> {
        self.runtime.plugin_cookie_store(plugin_id)
    }

    pub fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<scry_core::CookieDomainSpec> {
        self.runtime.plugin_cookie_domains(plugin_id)
    }

    pub fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.runtime.notify_plugin_cookies_updated(plugin_id);
    }

    pub fn enabled_plugin_cookie_targets(
        &self,
        shell_settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<scry_runtime::PluginCookieTarget> {
        self.runtime
            .enabled_plugin_cookie_targets(shell_settings, is_standalone)
    }
}

impl CliDispatchHost for ViewRouter {
    fn cli_subcommand_specs(&self) -> Vec<(&'static str, &'static [PluginCliSubcommand])> {
        self.runtime.cli_subcommand_specs()
    }

    fn claim_plugin_for_cli_url(
        &self,
        profile: &ShellProfile,
        url: &str,
        shell_settings: &ShellSettings,
        is_standalone: bool,
        explicit_config: Option<&std::path::Path>,
    ) -> Option<&'static str> {
        self.runtime.claim_plugin_for_cli_url(
            profile,
            url,
            shell_settings,
            is_standalone,
            explicit_config,
        )
    }

    fn execute_shell_cli(
        &self,
        profile: &ShellProfile,
        shell_settings: &ShellSettings,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        self.runtime
            .execute_shell_cli(profile, shell_settings, subcommand, args)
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

impl SettingsPluginHost for ViewRouter {
    fn registered_ids(&self) -> Vec<&str> {
        self.runtime.registered_ids()
    }

    fn settings_summaries(
        &self,
        settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        self.runtime.settings_summaries(settings, is_standalone)
    }

    fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec> {
        self.runtime.plugin_keybind_specs(plugin_id)
    }

    fn legacy_shared_keybind_migrations(
        &self,
    ) -> Vec<(&str, &'static [(&'static str, &'static str)])> {
        self.runtime
            .legacy_shared_keybind_migrations()
            .into_iter()
            .map(|(pid, m)| (pid as &str, m))
            .collect()
    }

    fn recompile_plugin_keybinds(&mut self, settings: &ShellSettings) {
        self.runtime.recompile_plugin_keybinds(settings);
    }

    fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        self.runtime.export_all_plugin_settings()
    }

    fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> Result<usize, String> {
        self.runtime
            .import_all_plugin_settings_with_writer(plugins, profile, settings, write_fn)
    }

    fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.runtime
            .save_plugin_settings_with_writer(plugin_id, profile, settings, write_fn);
    }

    fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> bool {
        self.runtime
            .reset_plugin_settings_with_writer(plugin_id, profile, settings, write_fn)
    }

    fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.runtime
            .reset_all_plugin_settings_with_writer(profile, settings, write_fn);
    }

    fn plugin_cookie_store(&self, plugin_id: &str) -> Option<scry_runtime::SharedCookieStore> {
        self.runtime.plugin_cookie_store(plugin_id)
    }

    fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<scry_core::CookieDomainSpec> {
        self.runtime.plugin_cookie_domains(plugin_id)
    }

    fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.runtime.notify_plugin_cookies_updated(plugin_id);
    }

    fn sync_shell_settings(&mut self, settings: &ShellSettings) {
        self.runtime.sync_shell_settings(settings);
    }

    fn enabled_plugin_cookie_targets(
        &self,
        settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<scry_runtime::PluginCookieTarget> {
        self.runtime
            .enabled_plugin_cookie_targets(settings, is_standalone)
    }
}
