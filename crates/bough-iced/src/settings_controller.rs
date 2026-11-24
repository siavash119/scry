use std::collections::HashMap;
use std::path::Path;

use bough_core::{MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH};
#[cfg(test)]
use bough_core::{DomainKeyCode, KeyPressInput};
use iced::{Element, Size, Task, Widget};

pub use bough_runtime::{
    ALL_PLUGINS_COOKIE_SCOPE, ActiveKeybindRecording, DEFAULT_KEYBIND_RECORD_TIMEOUT,
    KeybindDraftKey, PendingSettingsReset, PluginSettingsSummary, ProfilePathKind, RecordingTarget,
    SettingsAsyncFuture, SettingsBackupStatus, SettingsController, SettingsEvent, SettingsOutcome,
    SettingsPickerKind, SettingsPluginHost, ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE,
    ordered_settings_sections,
};

use crate::input_capture::capture_focused_keyboard;
use crate::media::MediaCache;
use crate::plugin::{PluginOutcome, PluginRoute, PluginUpdateContext};
use crate::profile::{
    pick_directory, pick_open_cookie_import_file, pick_open_settings_file, pick_save_file,
    pick_save_settings_file,
};
use crate::router::{RouterMessage, ViewRouter, ViewRouterMut, ViewRouterRef};
use crate::settings_form::render_stateless_settings_section_spec;
use crate::settings_view::{SettingsViewContext, settings_detail_pane_size, view_settings_tab};
use crate::theme::{AppPalette, CustomColorsExt};
use crate::workspace::ShellWorkspace;

/// Read-only router adapter accepted by [`SettingsControllerIcedExt::view`], implemented for both
/// standalone [`ViewRouter`] and [`ViewRouterRef`].
pub trait IcedSettingsViewRouter<'a>: Copy {
    fn runtime_host(self) -> &'a bough_runtime::RuntimeRouter;
    fn view_plugin_section(
        self,
        section: &str,
        detail_size: Size,
        palette: AppPalette,
        shell_settings: &'a bough_core::ShellSettings,
        is_standalone: bool,
    ) -> Option<Element<'a, RouterMessage>>;
}

impl<'a> IcedSettingsViewRouter<'a> for &'a ViewRouter {
    fn runtime_host(self) -> &'a bough_runtime::RuntimeRouter {
        self.runtime()
    }

    fn view_plugin_section(
        self,
        section: &str,
        detail_size: Size,
        palette: AppPalette,
        shell_settings: &'a bough_core::ShellSettings,
        is_standalone: bool,
    ) -> Option<Element<'a, RouterMessage>> {
        self.view_plugin_settings_section(
            section,
            detail_size,
            palette,
            shell_settings,
            is_standalone,
        )
    }
}

impl<'a> IcedSettingsViewRouter<'a> for ViewRouterRef<'a> {
    fn runtime_host(self) -> &'a bough_runtime::RuntimeRouter {
        self.runtime()
    }

    fn view_plugin_section(
        self,
        section: &str,
        detail_size: Size,
        palette: AppPalette,
        shell_settings: &'a bough_core::ShellSettings,
        is_standalone: bool,
    ) -> Option<Element<'a, RouterMessage>> {
        self.view_plugin_settings_section(
            section,
            detail_size,
            palette,
            shell_settings,
            is_standalone,
        )
    }
}

/// Identifies which settings surface [`SettingsControllerIcedExt::view`] is rendering.
#[derive(Debug, Clone, Copy)]
pub enum SettingsSurface<'a> {
    /// Standalone singleton `SettingsWindow`.
    Window,
    /// Inline `bough://settings[/<section>]` tab inside a browser window.
    Tab {
        section: &'a str,
        surface_size: Size,
    },
}

/// Iced presentation and `AppPalette` extension methods on [`bough_runtime::SettingsController`].
pub trait SettingsControllerIcedExt {
    fn global_palette(&self) -> AppPalette;
    fn content_palette(&self, plugin_id: Option<&str>) -> AppPalette;
    fn sidebar_palette(&self, plugin_id: Option<&str>) -> AppPalette;
    fn rebind_plugins(
        &self,
        workspace: &ShellWorkspace,
        router: &mut ViewRouter,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        persist_settings: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)>;
    fn view<'a, R: IcedSettingsViewRouter<'a>, M: Clone + 'static>(
        &'a self,
        surface: SettingsSurface<'a>,
        router: R,
        global_palette: AppPalette,
        map_event: fn(SettingsEvent) -> M,
        map_plugin: fn(RouterMessage) -> M,
    ) -> Element<'a, M>;
}

impl SettingsControllerIcedExt for SettingsController {
    fn global_palette(&self) -> AppPalette {
        self.global_colors().to_palette()
    }

    fn content_palette(&self, plugin_id: Option<&str>) -> AppPalette {
        self.content_colors(plugin_id).to_palette()
    }

    fn sidebar_palette(&self, plugin_id: Option<&str>) -> AppPalette {
        self.sidebar_colors(plugin_id).to_palette()
    }

    fn rebind_plugins(
        &self,
        workspace: &ShellWorkspace,
        router: &mut ViewRouter,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        persist_settings: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        router.rebind_profile_with_writer(
            workspace,
            self.profile(),
            self.shell_settings(),
            ctx,
            media,
            persist_settings,
            |path, json| self.write_file_via_io(path, json),
        )
    }

    fn view<'a, R: IcedSettingsViewRouter<'a>, M: Clone + 'static>(
        &'a self,
        surface: SettingsSurface<'a>,
        router: R,
        global_palette: AppPalette,
        map_event: fn(SettingsEvent) -> M,
        map_plugin: fn(RouterMessage) -> M,
    ) -> Element<'a, M> {
        let (sec, surface_size, is_standalone_window) = match surface {
            SettingsSurface::Window => (
                self.window_section(),
                Size::new(
                    self.shell_settings()
                        .settings_window_width
                        .max(MIN_SETTINGS_WINDOW_WIDTH),
                    self.shell_settings()
                        .settings_window_height
                        .max(MIN_SETTINGS_WINDOW_HEIGHT),
                ),
                true,
            ),
            SettingsSurface::Tab {
                section,
                surface_size,
            } => (section, surface_size, false),
        };

        let p = global_palette;
        let detail_size = settings_detail_pane_size(surface_size);
        let runtime_host = router.runtime_host();
        let summaries =
            runtime_host.settings_summaries(self.shell_settings(), self.profile().is_standalone);
        let active_plugin = runtime_host.active_plugin_for_settings_section(
            sec,
            self.shell_settings(),
            self.profile().is_standalone,
        );
        let section_body: Element<'a, M> = if let Some(plugin_el) = router
            .view_plugin_section(
                sec,
                detail_size,
                p,
                self.shell_settings(),
                self.profile().is_standalone,
            ) {
            capture_focused_keyboard(plugin_el.map(map_plugin).boxed())
        } else {
            let global_spec = self.global_section_spec(sec, runtime_host);
            capture_focused_keyboard(
                render_stateless_settings_section_spec(global_spec, detail_size, &p)
                    .map(move |smsg| map_event(SettingsEvent::ui(smsg, is_standalone_window)))
                    .boxed(),
            )
        };
        let settings_ctx = SettingsViewContext {
            active_section: sec,
            surface_size,
            is_standalone: self.profile().is_standalone,
            is_standalone_window,
            active_plugin,
            pending_reset: self.pending_reset(),
            settings_status: self.status(),
            smooth_wheel_scrolling: self.shell_settings().smooth_wheel_scrolling,
            ui_font_size: self.shell_settings().ui_font_size,
            plugins: &summaries,
        };
        view_settings_tab(
            settings_ctx,
            section_body,
            move |smsg| map_event(SettingsEvent::ui(smsg, is_standalone_window)),
            &p,
        )
    }
}

/// Pre-parsed [`AppPalette`] cache and singleton OS `SettingsWindow` handle maintained inside
/// [`crate::shell::BrowserShell`] alongside [`bough_runtime::SettingsController`].
#[derive(Debug, Clone)]
pub(crate) struct IcedSettingsChrome {
    color_revision: u64,
    cached_global_palette: AppPalette,
    cached_plugin_palettes: HashMap<String, AppPalette>,
    pub window_id: Option<iced::window::Id>,
}

impl IcedSettingsChrome {
    pub fn from_controller(ctrl: &SettingsController) -> Self {
        let mut s = Self {
            color_revision: 0,
            cached_global_palette: AppPalette::default(),
            cached_plugin_palettes: HashMap::new(),
            window_id: None,
        };
        s.sync_palettes(ctrl);
        s
    }

    pub fn sync_palettes(&mut self, ctrl: &SettingsController) {
        let rev = ctrl.color_revision();
        if self.color_revision == rev {
            return;
        }
        self.color_revision = rev;
        self.cached_global_palette = ctrl.global_colors().to_palette();
        self.cached_plugin_palettes.clear();
        for (pid, colors) in ctrl.plugin_colors_map() {
            self.cached_plugin_palettes
                .insert(pid.clone(), colors.to_palette());
        }
    }

    pub fn global_palette(&self, ctrl: &SettingsController) -> AppPalette {
        if self.color_revision == ctrl.color_revision() {
            self.cached_global_palette
        } else {
            ctrl.global_colors().to_palette()
        }
    }

    pub fn content_palette(
        &self,
        ctrl: &SettingsController,
        plugin_id: Option<&str>,
    ) -> AppPalette {
        if self.color_revision == ctrl.color_revision() {
            plugin_id
                .and_then(|pid| self.cached_plugin_palettes.get(pid).copied())
                .unwrap_or(self.cached_global_palette)
        } else {
            ctrl.content_colors(plugin_id).to_palette()
        }
    }

    pub fn sidebar_palette(&self, ctrl: &SettingsController, plugin_id: Option<&str>) -> AppPalette {
        if ctrl.shell_settings().keep_sidebar_global_theme {
            self.global_palette(ctrl)
        } else {
            self.content_palette(ctrl, plugin_id)
        }
    }

    pub fn is_window(&self, wid: iced::window::Id) -> bool {
        self.window_id == Some(wid)
    }

    pub fn open_window<M: Send + 'static>(
        &mut self,
        ctrl: &mut SettingsController,
        section: Option<&str>,
        on_opened: fn(iced::window::Id) -> M,
    ) -> Task<M> {
        ctrl.mark_window_open(section);
        if let Some(existing_id) = self.window_id {
            return iced::window::gain_focus(existing_id);
        }
        let w = ctrl
            .shell_settings()
            .settings_window_width
            .max(MIN_SETTINGS_WINDOW_WIDTH);
        let h = ctrl
            .shell_settings()
            .settings_window_height
            .max(MIN_SETTINGS_WINDOW_HEIGHT);
        #[allow(unused_variables)]
        let app_id_full = format!("{},settings", ctrl.profile().app_id);
        let (win_id, open_task) = iced::window::open(iced::window::Settings {
            size: Size::new(w, h),
            min_size: Some(Size::new(
                MIN_SETTINGS_WINDOW_WIDTH,
                MIN_SETTINGS_WINDOW_HEIGHT,
            )),
            position: iced::window::Position::Centered,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: app_id_full,
                override_redirect: false,
            },
            ..Default::default()
        });
        self.window_id = Some(win_id);
        open_task.map(on_opened)
    }

    pub fn close_window<M: Send + 'static>(&mut self, ctrl: &mut SettingsController) -> Task<M> {
        ctrl.mark_window_closed();
        if let Some(wid) = self.window_id.take() {
            iced::window::close(wid)
        } else {
            Task::none()
        }
    }

    pub fn on_window_resized(
        &self,
        ctrl: &mut SettingsController,
        window_id: iced::window::Id,
        width: f32,
        height: f32,
    ) -> bool {
        if self.window_id != Some(window_id) {
            return false;
        }
        ctrl.on_settings_window_resized(width, height);
        true
    }

    pub fn on_window_closed(
        &mut self,
        ctrl: &mut SettingsController,
        window_id: iced::window::Id,
    ) -> bool {
        if self.window_id != Some(window_id) {
            return false;
        }
        self.window_id = None;
        ctrl.mark_window_closed();
        true
    }
}

/// Converts a toolkit-free [`SettingsPickerKind`] into an asynchronous `rfd` [`Task<SettingsEvent>`].
pub(crate) fn run_settings_picker_task(req: SettingsPickerKind) -> Task<SettingsEvent> {
    match req {
        SettingsPickerKind::BackupFile { default_path } => Task::perform(
            pick_save_settings_file(default_path),
            SettingsEvent::backup_file_picked,
        ),
        SettingsPickerKind::ExportFile { default_path } => Task::perform(
            pick_save_settings_file(default_path),
            SettingsEvent::export_file_picked,
        ),
        SettingsPickerKind::ImportFile { default_path } => Task::perform(
            pick_open_settings_file(default_path),
            SettingsEvent::import_file_picked,
        ),
        SettingsPickerKind::CookieImportFile { start_dir } => Task::perform(
            pick_open_cookie_import_file(start_dir),
            SettingsEvent::cookie_import_file_picked,
        ),
        SettingsPickerKind::ProfilePath { kind, start } => match kind {
            ProfilePathKind::ConfigDir => Task::perform(
                pick_directory("Select Config Directory", start),
                move |p| SettingsEvent::profile_path_picked(kind, p),
            ),
            ProfilePathKind::DataDir => Task::perform(
                pick_directory("Select Data Directory", start),
                move |p| SettingsEvent::profile_path_picked(kind, p),
            ),
            ProfilePathKind::SessionFile => Task::perform(
                pick_save_file("Select Session File", start, "JSON Files", &["json"]),
                move |p| SettingsEvent::profile_path_picked(kind, p),
            ),
        },
    }
}

impl SettingsPluginHost for ViewRouter {
    fn registered_ids(&self) -> Vec<&str> {
        self.runtime().registered_ids()
    }

    fn settings_summaries(
        &self,
        settings: &bough_core::ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        self.runtime().settings_summaries(settings, is_standalone)
    }

    fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<bough_core::PluginKeybindSpec> {
        self.runtime().plugin_keybind_specs(plugin_id)
    }

    fn recompile_plugin_keybinds(&mut self, settings: &bough_core::ShellSettings) {
        self.runtime_mut().recompile_plugin_keybinds(settings);
    }

    fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        self.runtime().export_all_plugin_settings()
    }

    fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> Result<usize, String> {
        self.import_all_plugin_settings_with_writer(plugins, profile, settings, |p, j| {
            write_fn(p, j);
        })
    }

    fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.runtime()
            .save_plugin_settings_with_writer(plugin_id, profile, settings, |p, j| {
                write_fn(p, j);
            });
    }

    fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> bool {
        self.reset_plugin_settings_with_writer(plugin_id, profile, settings, |p, j| {
            write_fn(p, j);
        })
    }

    fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.reset_all_plugin_settings_with_writer(profile, settings, |p, j| {
            write_fn(p, j);
        });
    }

    fn plugin_cookie_store(&self, plugin_id: &str) -> Option<bough_runtime::SharedCookieStore> {
        self.runtime().plugin_cookie_store(plugin_id)
    }

    fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<bough_core::CookieDomainSpec> {
        self.runtime().plugin_cookie_domains(plugin_id)
    }

    fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.notify_plugin_cookies_updated(plugin_id);
    }

    fn sync_shell_settings(&mut self, settings: &bough_core::ShellSettings) {
        self.sync_shell_settings(settings);
    }

    fn enabled_plugin_cookie_targets(
        &self,
        settings: &bough_core::ShellSettings,
        is_standalone: bool,
    ) -> Vec<bough_runtime::PluginCookieTarget> {
        self.runtime()
            .enabled_plugin_cookie_targets(settings, is_standalone)
    }
}

impl SettingsPluginHost for ViewRouterMut<'_> {
    fn registered_ids(&self) -> Vec<&str> {
        self.runtime().registered_ids()
    }

    fn settings_summaries(
        &self,
        settings: &bough_core::ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        self.runtime().settings_summaries(settings, is_standalone)
    }

    fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<bough_core::PluginKeybindSpec> {
        self.runtime().plugin_keybind_specs(plugin_id)
    }

    fn recompile_plugin_keybinds(&mut self, settings: &bough_core::ShellSettings) {
        self.runtime_mut().recompile_plugin_keybinds(settings);
    }

    fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        self.runtime().export_all_plugin_settings()
    }

    fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> Result<usize, String> {
        self.import_all_plugin_settings_with_writer(plugins, profile, settings, |p, j| {
            write_fn(p, j);
        })
    }

    fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.runtime()
            .save_plugin_settings_with_writer(plugin_id, profile, settings, |p, j| {
                write_fn(p, j);
            });
    }

    fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> bool {
        self.reset_plugin_settings_with_writer(plugin_id, profile, settings, |p, j| {
            write_fn(p, j);
        })
    }

    fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &crate::profile::ShellProfile,
        settings: &bough_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.reset_all_plugin_settings_with_writer(profile, settings, |p, j| {
            write_fn(p, j);
        });
    }

    fn plugin_cookie_store(&self, plugin_id: &str) -> Option<bough_runtime::SharedCookieStore> {
        self.runtime().plugin_cookie_store(plugin_id)
    }

    fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<bough_core::CookieDomainSpec> {
        self.runtime().plugin_cookie_domains(plugin_id)
    }

    fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.notify_plugin_cookies_updated(plugin_id);
    }

    fn sync_shell_settings(&mut self, settings: &bough_core::ShellSettings) {
        self.sync_shell_settings(settings);
    }

    fn enabled_plugin_cookie_targets(
        &self,
        settings: &bough_core::ShellSettings,
        is_standalone: bool,
    ) -> Vec<bough_runtime::PluginCookieTarget> {
        self.runtime()
            .enabled_plugin_cookie_targets(settings, is_standalone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{
        CorePluginOutcome, CorePluginStateRef, CoreUpdateContext, PluginCore, PluginRouteMeta,
        PluginSnapshot, PluginTask, PluginView, PluginViewContext, ViewEvent,
    };
    use crate::theme::resolve_palette;
    use bough_core::{
        CustomColors, KeySequenceState, NavAction, PluginKeybindSpec, SequenceMatchOutcome,
        SettingsBundle, TabId, TestSandbox,
    };
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;

    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
    struct MockPluginSettings {
        pub font_size: u16,
        pub tag: String,
    }

    #[derive(Debug, Default)]
    struct MockPlugin {
        settings: MockPluginSettings,
    }

    impl PluginCore for MockPlugin {
        type Route = String;
        type Settings = MockPluginSettings;
        type Message = ();
        type TabState = ();

        fn id(&self) -> &'static str {
            "mock"
        }

        fn name(&self) -> &'static str {
            "Mock Plugin"
        }

        fn settings(&self) -> Self::Settings {
            self.settings.clone()
        }

        fn export_settings(&self) -> Self::Settings {
            self.settings.clone()
        }

        fn apply_settings(
            &mut self,
            settings: Self::Settings,
            _tabs: &mut bough_core::PluginTabStore<Self::TabState>,
        ) {
            self.settings = settings;
        }

        fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
            vec![
                PluginKeybindSpec {
                    action_id: "refresh".to_string(),
                    label: "Refresh".to_string(),
                    category: Some("General".to_string()),
                    default_sequences: vec!["r".to_string()],
                    allow_while_input_focused: false,
                },
                PluginKeybindSpec {
                    action_id: "bookmark".to_string(),
                    label: "Bookmark".to_string(),
                    category: Some("General".to_string()),
                    default_sequences: vec!["b".to_string()],
                    allow_while_input_focused: false,
                },
            ]
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("mock://{route}")),
                default_title: route.clone(),
                icon: "🧪".to_string(),
                display_type: "Mock".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let rest = input.strip_prefix("mock://")?;
            Some((
                NavAction::FocusOrOpen {
                    route: rest.to_string(),
                    title: rest.to_string(),
                    focus: true,
                },
                PluginTask::none(),
            ))
        }

        fn update(
            &mut self,
            _ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> CorePluginOutcome<Self::Route, Self::Message> {
            CorePluginOutcome::none()
        }
    }

    #[derive(Default)]
    struct MockPluginView;

    impl PluginView<MockPlugin> for MockPluginView {
        type ViewMessage = ();

        fn view<'a>(
            &'a self,
            _core: &'a MockPlugin,
            _tab_id: TabId,
            route: &String,
            _snap: PluginSnapshot<'a, String, ()>,
            _ctx: PluginViewContext<'a>,
        ) -> Element<'a, ViewEvent<()>> {
            iced::widget::text(route.clone()).boxed()
        }
    }

    #[test]
    fn test_in_memory_theme_switching_custom_seeding_malformed_hex_and_cached_palettes() {
        let mut ctrl = SettingsController::in_memory();
        assert_eq!(ctrl.theme, "dark");
        assert_eq!(ctrl.global_palette(), resolve_palette("dark", None));

        // Switch preset -> updates cached global palette
        let out = ctrl.set_global_theme("nord");
        assert_eq!(out.rebind_plugins, Some(false));
        let nord_pal = resolve_palette("nord", None);
        assert_eq!(ctrl.global_palette(), nord_pal);
        assert_eq!(ctrl.content_palette(Some("mock")), nord_pal);

        // Switching to "custom" seeds custom_colors from previously active Nord palette
        let _ = ctrl.set_global_theme("custom");
        assert_eq!(ctrl.theme, "custom");
        assert_eq!(
            ctrl.custom_colors,
            Some(CustomColors::from_palette(&nord_pal))
        );
        assert_eq!(ctrl.global_palette(), nord_pal);

        // Malformed hex retains raw draft without corrupting active palette or custom_colors
        let prev_accent = ctrl.global_palette().accent;
        let out_bad = ctrl.set_custom_color("accent", "#zzzzzz");
        assert_eq!(out_bad.rebind_plugins, None);
        assert_eq!(ctrl.global_color_draft("accent"), Some("#zzzzzz"));
        assert_eq!(ctrl.global_palette().accent, prev_accent);

        // Valid hex normalizes, promotes theme to custom, and updates cached palette immediately
        let out_good = ctrl.set_custom_color("accent", "#ff5500");
        assert_eq!(out_good.rebind_plugins, Some(false));
        assert_eq!(
            ctrl.custom_colors.as_ref().map(|c| c.accent.as_str()),
            Some("#ff5500")
        );
        assert_ne!(ctrl.global_palette().accent, prev_accent);

        // Plugin theme override + keep_sidebar_global_theme
        let _ = ctrl.set_plugin_theme_override("mock", Some("solarized_light".to_string()));
        let sol_pal = resolve_palette("solarized_light", None);
        assert_eq!(ctrl.content_palette(Some("mock")), sol_pal);
        assert_eq!(ctrl.sidebar_palette(Some("mock")), sol_pal);

        ctrl.set_keep_sidebar_global(true);
        assert_eq!(ctrl.content_palette(Some("mock")), sol_pal);
        assert_eq!(ctrl.sidebar_palette(Some("mock")), ctrl.global_palette());
    }

    #[test]
    fn test_in_memory_keybind_editing_malformed_draft_conflict_stripping_and_reset() {
        let mut ctrl = SettingsController::in_memory();
        let mut router = ViewRouter::new().with_plugin((MockPlugin::default(), MockPluginView));

        ctrl.set_shell_keybind("new_tab", "Ctrl+NotARealKey!!!");
        assert_eq!(
            ctrl.shell_keybind_draft("new_tab"),
            Some("Ctrl+NotARealKey!!!")
        );
        assert!(!ctrl.shell_keybinds.contains_key("new_tab"));

        ctrl.set_shell_keybind("new_tab", "Ctrl+B");
        assert_eq!(
            ctrl.shell_keybinds.get("new_tab"),
            Some(&vec!["Ctrl+B".to_string()])
        );
        ctrl.set_shell_keybind("open_search", "Ctrl+B");
        assert_eq!(
            ctrl.shell_keybinds.get("open_search"),
            Some(&vec!["Ctrl+B".to_string()])
        );
        assert_eq!(ctrl.shell_keybinds.get("new_tab"), Some(&Vec::new()));
        assert_eq!(ctrl.shell_keybind_draft("new_tab"), None);

        ctrl.set_plugin_keybind("mock", "bookmark", "r", &mut router);
        assert_eq!(
            ctrl.plugin_keybinds
                .get("mock")
                .and_then(|m| m.get("bookmark")),
            Some(&vec!["r".to_string()])
        );
        assert_eq!(
            ctrl.plugin_keybinds
                .get("mock")
                .and_then(|m| m.get("refresh")),
            Some(&Vec::new())
        );

        ctrl.set_stream_keybind("stream_next", "d");
        assert_eq!(
            ctrl.stream_keybinds.get("stream_next"),
            Some(&vec!["d".to_string()])
        );
        ctrl.reset_all_keybinds(&mut router);
        assert!(ctrl.shell_keybinds.is_empty());
        assert!(ctrl.stream_keybinds.is_empty());
        assert!(ctrl.plugin_keybinds.is_empty());
        assert_eq!(ctrl.shell_keybind_draft("open_search"), None);
        assert_eq!(ctrl.plugin_keybind_draft("mock", "bookmark"), None);
    }

    #[test]
    fn test_stream_keybinds_customization_conflict_stripping_persistence_and_reset() {
        let mut ctrl = SettingsController::in_memory();
        let router = ViewRouter::new();
        let mut seq = KeySequenceState::default();

        ctrl.set_stream_keybind("stream_next", "Ctrl+NotARealKey!!!");
        let kb_spec = ctrl.global_section_spec("keybindings", &router);
        assert!(kb_spec.iter_controls().any(|c| matches!(
            c,
            bough_runtime::SettingsControlSpec::KeybindCaptureRow {
                csv_value,
                is_invalid: true,
                ..
            } if csv_value == "Ctrl+NotARealKey!!!"
        )));
        assert!(!ctrl.stream_keybinds.contains_key("stream_next"));

        ctrl.set_stream_keybind("stream_next", "d");
        assert_eq!(
            ctrl.compiled_stream_keybinds().match_input(
                "__unified_feed__",
                &KeyPressInput::char("d", DomainKeyCode::KeyD),
                false,
                &mut seq,
            ),
            SequenceMatchOutcome::Matched("stream_next".to_string())
        );

        ctrl.set_stream_keybind("stream_prev", "d");
        assert_eq!(ctrl.stream_keybinds.get("stream_next"), Some(&Vec::new()));
        assert_eq!(
            ctrl.stream_keybinds.get("stream_prev"),
            Some(&vec!["d".to_string()])
        );

        let reloaded = ctrl.reload_from_io();
        assert_eq!(
            reloaded.stream_keybinds.get("stream_prev"),
            Some(&vec!["d".to_string()])
        );
        assert_eq!(
            reloaded.compiled_stream_keybinds().match_input(
                "__unified_feed__",
                &KeyPressInput::char("d", DomainKeyCode::KeyD),
                false,
                &mut seq,
            ),
            SequenceMatchOutcome::Matched("stream_prev".to_string())
        );

        ctrl.reset_stream_keybind("stream_prev");
        assert!(!ctrl.stream_keybinds.contains_key("stream_prev"));
        ctrl.reset_all_stream_keybinds();
        assert!(ctrl.stream_keybinds.is_empty());
        assert_eq!(
            ctrl.compiled_stream_keybinds().match_input(
                "__unified_feed__",
                &KeyPressInput::char("j", DomainKeyCode::KeyJ),
                false,
                &mut seq,
            ),
            SequenceMatchOutcome::Matched("stream_next".to_string())
        );
    }

    #[test]
    fn test_unified_pending_reset_confirmation_and_escape_cancellation() {
        let mut ctrl = SettingsController::in_memory();
        let mut router = ViewRouter::new().with_plugin((
            MockPlugin {
                settings: MockPluginSettings {
                    font_size: 22,
                    tag: "edited".to_string(),
                },
            },
            MockPluginView,
        ));
        let _ = ctrl.set_global_theme("dracula");

        assert_eq!(ctrl.pending_reset(), None);
        assert!(!ctrl.cancel_pending_reset());

        ctrl.request_reset(PendingSettingsReset::AllSettings);
        assert_eq!(ctrl.pending_reset(), Some(&PendingSettingsReset::AllSettings));
        assert!(ctrl.cancel_pending_reset());
        assert_eq!(ctrl.pending_reset(), None);
        assert_eq!(ctrl.theme, "dracula");

        let _ = ctrl.set_plugin_theme_override("mock", Some("nord".to_string()));
        ctrl.request_reset(PendingSettingsReset::PluginSettings {
            plugin_id: "mock".to_string(),
            plugin_name: "Mock Plugin".to_string(),
        });
        let out = ctrl.confirm_pending_reset(&mut router);
        assert!(out.activate_current_tab);
        assert_eq!(ctrl.pending_reset(), None);
        assert!(!ctrl.plugin_themes.contains_key("mock"));
        assert_eq!(
            router.plugin::<MockPlugin>("mock").map(|p| p.settings.font_size),
            Some(0)
        );
        assert_eq!(ctrl.theme, "dracula");

        ctrl.request_reset(PendingSettingsReset::AllSettings);
        let out_all = ctrl.confirm_pending_reset(&mut router);
        assert!(out_all.activate_current_tab);
        assert!(out_all.save_session);
        assert_eq!(ctrl.theme, "dark");
        assert_eq!(ctrl.pending_reset(), None);
    }

    #[test]
    fn test_profile_path_relocation_dual_writes_bootstrap_and_reloads_cleanly() {
        let sandbox = TestSandbox::new("settings-ctrl-relocate");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let default_bootstrap = ctrl.profile().bootstrap_shell_settings_path();

        let reloc_cfg = sandbox.path().join("relocated-cfg");
        let reloc_data = sandbox.path().join("relocated-data");
        let reloc_sess = sandbox.path().join("sessions").join("custom.json");

        let out_cfg =
            ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, Some(reloc_cfg.clone()));
        assert_eq!(out_cfg.rebind_plugins, Some(true));
        assert_eq!(ctrl.profile().config_dir, reloc_cfg);

        let out_data =
            ctrl.relocate_profile_path(ProfilePathKind::DataDir, Some(reloc_data.clone()));
        assert_eq!(out_data.rebind_plugins, Some(true));
        assert!(out_data.save_session);

        let out_sess =
            ctrl.relocate_profile_path(ProfilePathKind::SessionFile, Some(reloc_sess.clone()));
        assert!(out_sess.save_session);

        let _ = ctrl.set_global_theme("gruvbox_dark");

        assert!(reloc_cfg.join("shell.json").is_file());
        assert!(default_bootstrap.is_file());

        let reloaded = SettingsController::sandboxed(sandbox.path());
        assert_eq!(reloaded.profile().config_dir, reloc_cfg);
        assert_eq!(reloaded.profile().data_dir, reloc_data);
        assert_eq!(reloaded.profile().session_file_path(), reloc_sess);
        assert_eq!(reloaded.theme, "gruvbox_dark");
    }

    #[test]
    fn test_portable_settings_bundle_export_import_preserves_local_path_overrides() {
        let mut src_ctrl = SettingsController::in_memory();
        let src_router = ViewRouter::new().with_plugin((
            MockPlugin {
                settings: MockPluginSettings {
                    font_size: 18,
                    tag: "portable".to_string(),
                },
            },
            MockPluginView,
        ));
        let _ = src_ctrl.relocate_profile_path(
            ProfilePathKind::DataDir,
            Some(PathBuf::from("/machine-a/data")),
        );
        let _ = src_ctrl.set_global_theme("tokyo_night");
        src_ctrl.set_fallback_browser("firefox --new-tab %u");

        let bundle_path = PathBuf::from("/bough-in-memory/exported-bundle.json");
        let _ = src_ctrl.export_to_path(&bundle_path, &src_router);
        let raw_json = src_ctrl
            .virtual_file(&bundle_path)
            .expect("virtual bundle written");
        let exported = SettingsBundle::from_json_str(&raw_json).expect("valid bundle");
        assert_eq!(exported.shell.custom_data_dir, None);

        let mut dst_ctrl = SettingsController::in_memory();
        let mut dst_router =
            ViewRouter::new().with_plugin((MockPlugin::default(), MockPluginView));
        let machine_b_data = PathBuf::from("/machine-b/local-data");
        let _ = dst_ctrl
            .relocate_profile_path(ProfilePathKind::DataDir, Some(machine_b_data.clone()));

        let out = dst_ctrl.import_bundle(&bundle_path, exported, &mut dst_router);
        assert_eq!(out.rebind_plugins, Some(true));
        assert!(out.activate_current_tab);
        assert_eq!(dst_ctrl.theme, "tokyo_night");
        assert_eq!(
            dst_ctrl.fallback_browser_command.as_deref(),
            Some("firefox --new-tab %u")
        );
        assert_eq!(dst_ctrl.profile().data_dir, machine_b_data);
        assert_eq!(
            dst_router.plugin::<MockPlugin>("mock").map(|p| &p.settings),
            Some(&MockPluginSettings {
                font_size: 18,
                tag: "portable".to_string(),
            })
        );
    }

    #[test]
    fn test_iced_view_router_cookie_hooks_and_all_private_closed_overlay_purge() {
        use crate::media::MediaCache;
        use crate::plugin::{PluginEvent, PluginUpdateContext};
        use crate::workspace::ShellWorkspace;
        use bough_core::{CookieDomainSpec, ShellSettings, ShellTabKind, TabTree, WindowGeometry};
        use bough_runtime::SharedCookieStore;

        struct IcedCookieCore {
            store: SharedCookieStore,
            domains: Vec<CookieDomainSpec>,
            updated: usize,
        }

        impl PluginCore for IcedCookieCore {
            type Route = String;
            type Settings = ();
            type Message = ();
            type TabState = ();

            fn id(&self) -> &'static str {
                "iced_cookie"
            }

            fn name(&self) -> &'static str {
                "Iced Cookie"
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("ic://{r}")),
                    default_title: r.clone(),
                    icon: "🍪".to_string(),
                    display_type: "Cookie".to_string(),
                }
            }

            fn parse_url(
                &mut self,
                input: &str,
                _active: Option<&Self::Route>,
                _is_private: bool,
            ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
                let s = input.strip_prefix("ic://")?;
                Some((
                    NavAction::OpenNew {
                        route: s.to_string(),
                        title: s.to_string(),
                    },
                    PluginTask::none(),
                ))
            }

            fn update(
                &mut self,
                _ctx: CoreUpdateContext,
                _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
                _msg: Self::Message,
            ) -> CorePluginOutcome<Self::Route, Self::Message> {
                CorePluginOutcome::none()
            }

            fn cookie_store(&self) -> Option<SharedCookieStore> {
                Some(self.store.clone())
            }

            fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
                self.domains.clone()
            }

            fn on_cookies_updated(&mut self) {
                self.updated += 1;
            }
        }

        struct IcedCookieView;
        impl PluginView<IcedCookieCore> for IcedCookieView {
            type ViewMessage = ();
            fn view<'a>(
                &'a self,
                _core: &'a IcedCookieCore,
                _tab_id: TabId,
                route: &String,
                _snap: PluginSnapshot<'a, String, ()>,
                _ctx: PluginViewContext<'a>,
            ) -> Element<'a, ViewEvent<()>> {
                iced::widget::text(route.clone()).boxed()
            }
        }

        let specs = vec![CookieDomainSpec::new("iced.example")];
        let store = SharedCookieStore::in_memory_with_specs("iced.example", &specs);
        let _ = store.import_from_str(
            "Cookie: cf_clearance=persisted_cf",
            Some("iced.example"),
            "cf_clearance",
            false,
        );
        store.ingest_set_cookie_headers_for_url(
            "https://iced.example/",
            &["__cf_bm=priv_bm; Domain=.iced.example; Path=/; Secure".to_string()],
            false,
            true,
        );
        assert_eq!(
            store
                .cookie_header_for_url("https://iced.example/", true, false)
                .as_deref(),
            Some("__cf_bm=priv_bm; cf_clearance=persisted_cf")
        );

        let mut router = ViewRouter::new().with_core_and_view(
            IcedCookieCore {
                store: store.clone(),
                domains: specs,
                updated: 0,
            },
            IcedCookieView,
        );
        assert_eq!(
            router
                .enabled_plugin_cookie_targets(&ShellSettings::default(), false)
                .len(),
            1
        );
        router.notify_plugin_cookies_updated("iced_cookie");
        assert_eq!(
            router.plugin::<IcedCookieCore>("iced_cookie").unwrap().updated,
            1
        );

        let wid = bough_runtime::RuntimeWindowId::unique();
        let mut tree = TabTree::new();
        tree.add_tab(None, "Blank".to_string(), ShellTabKind::Blank);
        let (ws, _) = ShellWorkspace::from_single_tree(wid, tree, WindowGeometry::default());
        let mut media = MediaCache::new();
        let _ = router.dispatch_event(
            &ws,
            "iced_cookie",
            PluginUpdateContext {
                active_tab: None,
                is_private: false,
                current_window: Some(wid),
                window_size: iced::Size::new(1280.0, 800.0),
                modifiers: iced::keyboard::Modifiers::empty(),
            },
            &mut media,
            PluginEvent::AllPrivateClosed,
        );
        assert_eq!(
            store
                .cookie_header_for_url("https://iced.example/", true, false)
                .as_deref(),
            Some("cf_clearance=persisted_cf")
        );
    }
}
