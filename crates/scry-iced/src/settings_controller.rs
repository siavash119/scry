use std::collections::HashMap;
use std::path::Path;

use scry_core::{MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH};
#[cfg(test)]
use scry_core::{DomainKeyCode, KeyPressInput};
use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Element, Length, Size, Task, Widget};

pub use scry_runtime::{
    ALL_PLUGINS_COOKIE_SCOPE, ActiveKeybindRecording, DEFAULT_KEYBIND_RECORD_TIMEOUT,
    KeybindDraftKey, PendingSettingsReset, PluginSettingsSummary, ProfilePathKind, RecordingTarget,
    SettingsAsyncFuture, SettingsBackupStatus, SettingsController, SettingsEvent, SettingsOutcome,
    SettingsPickerKind, SettingsPluginHost, SettingsSearchAction, SettingsSearchResults,
    SettingsSearchState, ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE,
    ordered_settings_sections,
};

use crate::input_capture::capture_focused_keyboard;
use crate::router::{RouterMessage, ViewRouterMut, ViewRouterRef};
use crate::settings_form::{
    DeclarativeSettingsEvent, render_settings_section_spec, render_stateless_settings_section_spec,
};
use crate::settings_view::{SettingsViewContext, settings_detail_pane_size, view_settings_tab};
use crate::theme::{AppPalette, CustomColorsExt};
use crate::toolbar::{toolbar_button, toolbar_pill};

/// Identifies which settings surface [`SettingsControllerIcedExt::view`] is rendering.
#[derive(Debug, Clone, Copy)]
pub enum SettingsSurface<'a> {
    /// Standalone singleton `SettingsWindow`.
    Window,
    /// Inline `scry://settings[/<section>]` tab inside a browser window.
    Tab {
        section: &'a str,
        surface_size: Size,
    },
}

/// Iced presentation and `AppPalette` extension methods on [`scry_runtime::SettingsController`].
pub trait SettingsControllerIcedExt {
    fn global_palette(&self) -> AppPalette;
    fn content_palette(&self, plugin_id: Option<&str>) -> AppPalette;
    fn sidebar_palette(&self, plugin_id: Option<&str>) -> AppPalette;
    fn view<'a, M: Clone + 'static>(
        &'a self,
        surface: SettingsSurface<'a>,
        router: ViewRouterRef<'a>,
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

    fn view<'a, M: Clone + 'static>(
        &'a self,
        surface: SettingsSurface<'a>,
        router: ViewRouterRef<'a>,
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
        let runtime_host = router.runtime();
        let summaries =
            runtime_host.settings_summaries(self.shell_settings(), self.profile().is_standalone);
        let active_plugin = runtime_host.active_plugin_for_settings_section(
            sec,
            self.shell_settings(),
            self.profile().is_standalone,
        );
        let search_state = self.search_state(is_standalone_window);
        let section_body: Element<'a, M> = if search_state.is_showing_results() {
            let results = self.search_settings(&search_state.query, runtime_host);
            capture_focused_keyboard(render_stateless_search_results(
                results,
                detail_size,
                &p,
                is_standalone_window,
                map_event,
                map_plugin,
            ))
        } else if let Some(plugin_el) = router.view_plugin_settings_section(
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
            search_query: &search_state.query,
            search_results_active: search_state.is_showing_results(),
        };
        view_settings_tab(
            settings_ctx,
            section_body,
            move |smsg| map_event(SettingsEvent::ui(smsg, is_standalone_window)),
            &p,
        )
    }
}

fn render_search_results_common<'a, M: Clone + 'static>(
    results: SettingsSearchResults,
    palette: &AppPalette,
    is_standalone_window: bool,
    map_event: fn(SettingsEvent) -> M,
    mut render_group_spec: impl FnMut(scry_runtime::SettingsSectionSpec<SettingsSearchAction>) -> Element<'a, M>,
) -> Element<'a, M> {
    let p = *palette;
    let query_trimmed = results.query.trim().to_string();

    if results.is_empty() {
        let empty_card = container(
            column![
                text(format!("No settings match \"{query_trimmed}\"."))
                    .size(14)
                    .color(p.text_primary),
                text("Try a shorter or different keyword, or clear the search to browse sections.")
                    .size(12)
                    .color(p.text_muted),
                toolbar_button(
                    "Clear search",
                    &p,
                    map_event(SettingsEvent::ui(
                        ShellSettingsMessage::ClearSettingsSearch,
                        is_standalone_window,
                    )),
                ),
            ]
            .spacing(10),
        )
        .padding(16)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        });
        return empty_card.boxed();
    }

    let summary_bar = container(
        row![
            text(results.summary_label())
                .size(12)
                .color(p.text_secondary),
            Space::new().width(Length::Fill),
            toolbar_button(
                "Clear",
                &p,
                map_event(SettingsEvent::ui(
                    ShellSettingsMessage::ClearSettingsSearch,
                    is_standalone_window,
                )),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(p.bg_card.into()),
        border: iced::Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });

    let mut col = column![summary_bar].spacing(14).width(Length::Fill);

    for group in results.groups {
        let count_lbl = group.match_count_label();
        let jump_lbl = format!("Open {} →", group.section_title);
        let group_hdr = row![
            text(group.section_title).size(14).color(p.text_primary),
            toolbar_pill(count_lbl, &p),
            Space::new().width(Length::Fill),
            toolbar_button(
                jump_lbl,
                &p,
                map_event(SettingsEvent::ui(
                    ShellSettingsMessage::SelectSection(group.section_id),
                    is_standalone_window,
                )),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let group_body = render_group_spec(group.spec);
        col = col.push(
            column![group_hdr, group_body]
                .spacing(8)
                .width(Length::Fill)
                .boxed(),
        );
    }

    col.boxed()
}

fn render_stateless_search_results<'a, M: Clone + 'static>(
    results: SettingsSearchResults,
    detail_size: Size,
    palette: &AppPalette,
    is_standalone_window: bool,
    map_event: fn(SettingsEvent) -> M,
    map_plugin: fn(RouterMessage) -> M,
) -> Element<'a, M> {
    render_search_results_common(
        results,
        palette,
        is_standalone_window,
        map_event,
        move |spec| {
            render_stateless_settings_section_spec(spec, detail_size, palette)
                .map(move |act| match act {
                    SettingsSearchAction::Shell(smsg) => {
                        map_event(SettingsEvent::ui(smsg, is_standalone_window))
                    }
                    SettingsSearchAction::Plugin(rmsg) => map_plugin(rmsg),
                })
                .boxed()
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn render_interactive_search_results<'a, M: Clone + 'static>(
    results: SettingsSearchResults,
    text_areas: &'a HashMap<String, (String, iced::widget::text_editor::Content)>,
    fallback_editor: &'a iced::widget::text_editor::Content,
    detail_size: Size,
    palette: &AppPalette,
    is_standalone_window: bool,
    map_event: fn(SettingsEvent) -> M,
    map_search_declarative: fn(DeclarativeSettingsEvent<SettingsSearchAction>, bool) -> M,
) -> Element<'a, M> {
    render_search_results_common(
        results,
        palette,
        is_standalone_window,
        map_event,
        move |spec| {
            render_settings_section_spec(spec, text_areas, fallback_editor, detail_size, palette)
                .map(move |dev| map_search_declarative(dev, is_standalone_window))
                .boxed()
        },
    )
}

/// Pre-parsed [`AppPalette`] cache, global settings `TextArea` editor buffers, and singleton OS
/// `SettingsWindow` handle maintained inside [`crate::shell::BrowserShell`] alongside
/// [`scry_runtime::SettingsController`].
#[derive(Debug)]
pub(crate) struct IcedSettingsChrome {
    color_revision: u64,
    cached_global_palette: AppPalette,
    cached_plugin_palettes: HashMap<String, AppPalette>,
    pub window_id: Option<iced::window::Id>,
    pub shell_settings_text_areas: HashMap<String, (String, iced::widget::text_editor::Content)>,
    pub empty_editor_content: iced::widget::text_editor::Content,
}

impl Clone for IcedSettingsChrome {
    fn clone(&self) -> Self {
        let mut cloned_areas = HashMap::with_capacity(self.shell_settings_text_areas.len());
        for (k, (raw, _)) in &self.shell_settings_text_areas {
            cloned_areas.insert(
                k.clone(),
                (
                    raw.clone(),
                    iced::widget::text_editor::Content::with_text(raw),
                ),
            );
        }
        Self {
            color_revision: self.color_revision,
            cached_global_palette: self.cached_global_palette,
            cached_plugin_palettes: self.cached_plugin_palettes.clone(),
            window_id: self.window_id,
            shell_settings_text_areas: cloned_areas,
            empty_editor_content: iced::widget::text_editor::Content::new(),
        }
    }
}

/// Formats `iced::window::settings::PlatformSpecific::application_id` on Linux as
/// `"<instance>,<general>"`, matching `iced_winit`'s `split_once(',')` convention so Wayland
/// receives `app_id = <general>` (e.g. `"scry"`) and X11 receives
/// `WM_CLASS = ("<instance>", "<general>")`.
pub(crate) fn format_linux_window_application_id(instance: &str, app_id: &str) -> String {
    format!("{instance},{app_id}")
}

impl IcedSettingsChrome {
    pub fn from_controller(ctrl: &SettingsController) -> Self {
        let mut s = Self {
            color_revision: 0,
            cached_global_palette: AppPalette::default(),
            cached_plugin_palettes: HashMap::new(),
            window_id: None,
            shell_settings_text_areas: HashMap::new(),
            empty_editor_content: iced::widget::text_editor::Content::new(),
        };
        s.sync_palettes(ctrl);
        s.sync_text_areas(ctrl, None);
        s
    }

    pub fn sync_text_areas(
        &mut self,
        ctrl: &SettingsController,
        router: Option<&scry_runtime::RuntimeRouter>,
    ) {
        let id = "unified_feed_filter_rules_text";
        let val = ctrl.unified_feed_filter_rules_text();
        self.sync_single_text_area(id, val);

        if let Some(rt) = router {
            for is_window in [true, false] {
                let st = ctrl.search_state(is_window);
                if st.is_showing_results() {
                    let res = ctrl.search_settings(&st.query, rt);
                    for group in &res.groups {
                        for ctrl_spec in group.spec.iter_controls() {
                            if let scry_runtime::SettingsControlSpec::TextArea {
                                id: area_id,
                                value,
                                ..
                            } = ctrl_spec
                            {
                                self.sync_single_text_area(area_id, value);
                            }
                        }
                    }
                }
            }
        }
    }

    fn sync_single_text_area(&mut self, id: &str, val: &str) {
        let needs_reset = match self.shell_settings_text_areas.get(id) {
            Some((last_val, _)) => last_val != val,
            None => true,
        };
        if needs_reset {
            self.shell_settings_text_areas.insert(
                id.to_string(),
                (
                    val.to_string(),
                    iced::widget::text_editor::Content::with_text(val),
                ),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view_settings<'a, M: Clone + 'static>(
        &'a self,
        ctrl: &'a SettingsController,
        surface: SettingsSurface<'a>,
        router: ViewRouterRef<'a>,
        map_event: fn(SettingsEvent) -> M,
        map_declarative: fn(DeclarativeSettingsEvent<ShellSettingsMessage>, bool) -> M,
        map_search_declarative: fn(DeclarativeSettingsEvent<SettingsSearchAction>, bool) -> M,
        map_plugin: fn(RouterMessage) -> M,
    ) -> Element<'a, M> {
        let p = self.global_palette(ctrl);
        let (sec, surface_size, is_standalone_window) = match surface {
            SettingsSurface::Window => (
                ctrl.window_section(),
                Size::new(
                    ctrl.shell_settings()
                        .settings_window_width
                        .max(MIN_SETTINGS_WINDOW_WIDTH),
                    ctrl.shell_settings()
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

        let detail_size = settings_detail_pane_size(surface_size);
        let runtime_host = router.runtime();
        let summaries =
            runtime_host.settings_summaries(ctrl.shell_settings(), ctrl.profile().is_standalone);
        let active_plugin = runtime_host.active_plugin_for_settings_section(
            sec,
            ctrl.shell_settings(),
            ctrl.profile().is_standalone,
        );
        let search_state = ctrl.search_state(is_standalone_window);
        let section_body: Element<'a, M> = if search_state.is_showing_results() {
            let results = ctrl.search_settings(&search_state.query, runtime_host);
            capture_focused_keyboard(render_interactive_search_results(
                results,
                &self.shell_settings_text_areas,
                &self.empty_editor_content,
                detail_size,
                &p,
                is_standalone_window,
                map_event,
                map_search_declarative,
            ))
        } else if let Some(plugin_el) = router.view_plugin_settings_section(
            sec,
            detail_size,
            p,
            ctrl.shell_settings(),
            ctrl.profile().is_standalone,
        ) {
            capture_focused_keyboard(plugin_el.map(map_plugin).boxed())
        } else {
            let global_spec = ctrl.global_section_spec(sec, runtime_host);
            capture_focused_keyboard(
                render_settings_section_spec(
                    global_spec,
                    &self.shell_settings_text_areas,
                    &self.empty_editor_content,
                    detail_size,
                    &p,
                )
                .map(move |dev| map_declarative(dev, is_standalone_window))
                .boxed(),
            )
        };
        let settings_ctx = SettingsViewContext {
            active_section: sec,
            surface_size,
            is_standalone: ctrl.profile().is_standalone,
            is_standalone_window,
            active_plugin,
            pending_reset: ctrl.pending_reset(),
            settings_status: ctrl.status(),
            smooth_wheel_scrolling: ctrl.shell_settings().smooth_wheel_scrolling,
            ui_font_size: ctrl.shell_settings().ui_font_size,
            plugins: &summaries,
            search_query: &search_state.query,
            search_results_active: search_state.is_showing_results(),
        };
        view_settings_tab(
            settings_ctx,
            section_body,
            move |smsg| map_event(SettingsEvent::ui(smsg, is_standalone_window)),
            &p,
        )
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
        let app_id_full = format_linux_window_application_id("settings", &ctrl.profile().app_id);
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

impl SettingsPluginHost for ViewRouterMut<'_> {
    fn registered_ids(&self) -> Vec<&str> {
        self.runtime().registered_ids()
    }

    fn settings_summaries(
        &self,
        settings: &scry_core::ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary> {
        self.runtime().settings_summaries(settings, is_standalone)
    }

    fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<scry_core::PluginKeybindSpec> {
        self.runtime().plugin_keybind_specs(plugin_id)
    }

    fn legacy_shared_keybind_migrations(
        &self,
    ) -> Vec<(&str, &'static [(&'static str, &'static str)])> {
        self.runtime()
            .legacy_shared_keybind_migrations()
            .into_iter()
            .map(|(pid, m)| (pid as &str, m))
            .collect()
    }

    fn recompile_plugin_keybinds(&mut self, settings: &scry_core::ShellSettings) {
        self.runtime_mut().recompile_plugin_keybinds(settings);
    }

    fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value> {
        self.runtime().export_all_plugin_settings()
    }

    fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &crate::profile::ShellProfile,
        settings: &scry_core::ShellSettings,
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
        settings: &scry_core::ShellSettings,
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
        settings: &scry_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> bool {
        self.reset_plugin_settings_with_writer(plugin_id, profile, settings, |p, j| {
            write_fn(p, j);
        })
    }

    fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &crate::profile::ShellProfile,
        settings: &scry_core::ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) {
        self.reset_all_plugin_settings_with_writer(profile, settings, |p, j| {
            write_fn(p, j);
        });
    }

    fn plugin_cookie_store(&self, plugin_id: &str) -> Option<scry_runtime::SharedCookieStore> {
        self.runtime().plugin_cookie_store(plugin_id)
    }

    fn plugin_cookie_domains(&self, plugin_id: &str) -> Vec<scry_core::CookieDomainSpec> {
        self.runtime().plugin_cookie_domains(plugin_id)
    }

    fn notify_plugin_cookies_updated(&mut self, plugin_id: &str) {
        self.notify_plugin_cookies_updated(plugin_id);
    }

    fn sync_shell_settings(&mut self, settings: &scry_core::ShellSettings) {
        self.sync_shell_settings(settings);
    }

    fn enabled_plugin_cookie_targets(
        &self,
        settings: &scry_core::ShellSettings,
        is_standalone: bool,
    ) -> Vec<scry_runtime::PluginCookieTarget> {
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
    use scry_core::{
        CustomColors, KeySequenceState, NavAction, PluginKeybindSpec, SequenceMatchOutcome,
        SettingsBundle, TabId, TestSandbox,
    };
    use serde::{Deserialize, Serialize};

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
            _tabs: &mut scry_core::PluginTabStore<Self::TabState>,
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
                    scope: scry_core::KeybindScope::Tab,
                },
                PluginKeybindSpec {
                    action_id: "bookmark".to_string(),
                    label: "Bookmark".to_string(),
                    category: Some("General".to_string()),
                    default_sequences: vec!["b".to_string()],
                    allow_while_input_focused: false,
                    scope: scry_core::KeybindScope::Tab,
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
        use crate::profile::ShellProfile;
        use crate::router::ViewRouter;
        use crate::shell::BrowserShell;

        let sandbox = TestSandbox::new("settings-ctrl-keybinds");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let (mut shell, _) = BrowserShell::new(
            profile,
            ViewRouter::new().with_plugin((MockPlugin::default(), MockPluginView)),
        );

        let _ = shell.apply_settings(|ctrl, router| {
            ctrl.set_shell_keybind("new_tab", "Ctrl+NotARealKey!!!");
            assert_eq!(
                ctrl.shell_keybind_draft("new_tab"),
                Some("Ctrl+NotARealKey!!!")
            );
            assert!(!ctrl.shell_keybinds.contains_key("new_tab"));

            ctrl.set_shell_keybind("new_tab", "Ctrl+B");
            assert_eq!(
                ctrl.shell_keybinds.get("new_tab"),
                Some(&vec!["Ctrl+Shift+b".to_string()])
            );
            ctrl.set_shell_keybind("open_search", "Ctrl+B");
            assert_eq!(
                ctrl.shell_keybinds.get("open_search"),
                Some(&vec!["Ctrl+Shift+b".to_string()])
            );
            assert_eq!(ctrl.shell_keybinds.get("new_tab"), Some(&Vec::new()));
            assert_eq!(ctrl.shell_keybind_draft("new_tab"), None);

            ctrl.set_plugin_keybind("mock", "bookmark", "r", router);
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
            ctrl.reset_all_keybinds(router);
            SettingsOutcome::none()
        });

        assert!(shell.settings().shell_keybinds.is_empty());
        assert!(shell.settings().stream_keybinds.is_empty());
        assert!(shell.settings().plugin_keybinds.is_empty());
        assert_eq!(shell.settings().shell_keybind_draft("open_search"), None);
        assert_eq!(
            shell.settings().plugin_keybind_draft("mock", "bookmark"),
            None
        );
    }

    #[test]
    fn test_stream_keybinds_customization_conflict_stripping_persistence_and_reset() {
        let mut ctrl = SettingsController::in_memory();
        let router = scry_runtime::RuntimeRouter::new();
        let mut seq = KeySequenceState::default();

        ctrl.set_stream_keybind("stream_next", "Ctrl+NotARealKey!!!");
        let kb_spec = ctrl.global_section_spec("keybindings", &router);
        assert!(kb_spec.iter_controls().any(|c| matches!(
            c,
            scry_runtime::SettingsControlSpec::KeybindCaptureRow {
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
        use crate::profile::ShellProfile;
        use crate::router::ViewRouter;
        use crate::shell::BrowserShell;

        let sandbox = TestSandbox::new("settings-ctrl-reset");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let (mut shell, _) = BrowserShell::new(
            profile,
            ViewRouter::new().with_plugin((
                MockPlugin {
                    settings: MockPluginSettings {
                        font_size: 22,
                        tag: "edited".to_string(),
                    },
                },
                MockPluginView,
            )),
        );
        // Seed modified plugin settings inside ShellCore after boot
        if let Some(p) = shell.plugin_mut::<MockPlugin>("mock") {
            p.settings = MockPluginSettings {
                font_size: 22,
                tag: "edited".to_string(),
            };
        }
        let _ = shell.settings_mut().set_global_theme("dracula");

        assert_eq!(shell.settings().pending_reset(), None);
        assert!(!shell.settings_mut().cancel_pending_reset());

        shell
            .settings_mut()
            .request_reset(PendingSettingsReset::AllSettings);
        assert_eq!(
            shell.settings().pending_reset(),
            Some(&PendingSettingsReset::AllSettings)
        );
        assert!(shell.settings_mut().cancel_pending_reset());
        assert_eq!(shell.settings().pending_reset(), None);
        assert_eq!(shell.settings().theme, "dracula");

        let _ = shell
            .settings_mut()
            .set_plugin_theme_override("mock", Some("nord".to_string()));
        shell
            .settings_mut()
            .request_reset(PendingSettingsReset::PluginSettings {
                plugin_id: "mock".to_string(),
                plugin_name: "Mock Plugin".to_string(),
            });
        let _ = shell.apply_settings(|ctrl, router| {
            let out = ctrl.confirm_pending_reset(router);
            assert!(out.activate_current_tab);
            out
        });
        assert_eq!(shell.settings().pending_reset(), None);
        assert!(!shell.settings().plugin_themes.contains_key("mock"));
        assert_eq!(
            shell.plugin::<MockPlugin>("mock").map(|p| p.settings.font_size),
            Some(0)
        );
        assert_eq!(shell.settings().theme, "dracula");

        shell
            .settings_mut()
            .request_reset(PendingSettingsReset::AllSettings);
        let _ = shell.apply_settings(|ctrl, router| {
            let out_all = ctrl.confirm_pending_reset(router);
            assert!(out_all.activate_current_tab);
            assert!(out_all.save_session);
            out_all
        });
        assert_eq!(shell.settings().theme, "dark");
        assert_eq!(shell.settings().pending_reset(), None);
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
        use crate::profile::ShellProfile;
        use crate::router::ViewRouter;
        use crate::shell::BrowserShell;

        let sandbox = TestSandbox::new("settings-ctrl-bundle");
        let src_profile =
            ShellProfile::sandboxed("scry", "scry", false, sandbox.path().join("src"));
        let (mut src_shell, _) = BrowserShell::new(
            src_profile,
            ViewRouter::new().with_plugin((MockPlugin::default(), MockPluginView)),
        );
        if let Some(p) = src_shell.plugin_mut::<MockPlugin>("mock") {
            p.settings = MockPluginSettings {
                font_size: 18,
                tag: "portable".to_string(),
            };
        }
        let src_data = sandbox.path().join("machine-a-data");
        let _ = src_shell.apply_settings(|ctrl, _router| {
            let out = ctrl.relocate_profile_path(ProfilePathKind::DataDir, Some(src_data.clone()));
            let _ = ctrl.set_global_theme("tokyo_night");
            ctrl.set_fallback_browser("firefox --new-tab %u");
            out
        });

        let bundle_path = sandbox.path().join("exported-bundle.json");
        let _ = src_shell.apply_settings(|ctrl, router| {
            let _ = ctrl.export_to_path(&bundle_path, router);
            SettingsOutcome::none()
        });
        let raw_json = std::fs::read_to_string(&bundle_path).expect("bundle written");
        let exported = SettingsBundle::from_json_str(&raw_json).expect("valid bundle");
        assert_eq!(exported.shell.custom_data_dir, None);

        let dst_profile =
            ShellProfile::sandboxed("scry", "scry", false, sandbox.path().join("dst"));
        let (mut dst_shell, _) = BrowserShell::new(
            dst_profile,
            ViewRouter::new().with_plugin((MockPlugin::default(), MockPluginView)),
        );
        let machine_b_data = sandbox.path().join("machine-b-local-data");
        let _ = dst_shell.apply_settings(|ctrl, _router| {
            ctrl.relocate_profile_path(ProfilePathKind::DataDir, Some(machine_b_data.clone()))
        });

        let _ = dst_shell.apply_settings(|ctrl, router| {
            let out = ctrl.import_bundle(&bundle_path, exported, router);
            assert_eq!(out.rebind_plugins, Some(true));
            assert!(out.activate_current_tab);
            out
        });
        assert_eq!(dst_shell.settings().theme, "tokyo_night");
        assert_eq!(
            dst_shell.settings().fallback_browser_command.as_deref(),
            Some("firefox --new-tab %u")
        );
        assert_eq!(dst_shell.profile().data_dir, machine_b_data);
        assert_eq!(
            dst_shell.plugin::<MockPlugin>("mock").map(|p| &p.settings),
            Some(&MockPluginSettings {
                font_size: 18,
                tag: "portable".to_string(),
            })
        );
    }

    #[test]
    fn test_iced_view_router_cookie_hooks_and_all_private_closed_overlay_purge() {
        use crate::profile::ShellProfile;
        use crate::router::ViewRouter;
        use crate::shell::{BrowserShell, ShellMessage};
        use crate::sidebar::SidebarMessage;
        use scry_core::{CookieDomainSpec, ShellSettings};
        use scry_runtime::SharedCookieStore;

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

        #[derive(Default)]
        struct IcedCookieView {
            settings_changed_calls: usize,
            private_purged_calls: usize,
        }
        impl PluginView<IcedCookieCore> for IcedCookieView {
            type ViewMessage = ();

            fn on_settings_changed(
                &mut self,
                _core: &IcedCookieCore,
                _tabs: &scry_core::PluginTabStore<()>,
            ) {
                self.settings_changed_calls += 1;
            }

            fn on_all_private_closed(&mut self) {
                self.private_purged_calls += 1;
            }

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

        let sandbox = TestSandbox::new("iced-cookie-shell-core");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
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

        let router = ViewRouter::new().with_core_and_view(
            IcedCookieCore {
                store: store.clone(),
                domains: specs,
                updated: 0,
            },
            IcedCookieView::default(),
        );
        let (mut shell, _) = BrowserShell::new(profile, router);
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::NewPrivateWindow));
        let priv_tab_id = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("active private window tab");
        assert!(
            shell
                .focused_tree()
                .is_some_and(|t| t.is_private_window)
        );
        assert_eq!(
            shell
                .router()
                .enabled_plugin_cookie_targets(&ShellSettings::default(), false)
                .len(),
            1
        );
        shell
            .router_mut()
            .notify_plugin_cookies_updated("iced_cookie");
        assert_eq!(
            shell
                .plugin::<IcedCookieCore>("iced_cookie")
                .unwrap()
                .updated,
            1
        );
        assert_eq!(
            shell
                .plugin_view::<IcedCookieView>("iced_cookie")
                .unwrap()
                .settings_changed_calls,
            1
        );

        // Closing the last private tab through ShellCore purges private cookies and view overlays
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(priv_tab_id)));
        assert_eq!(
            store
                .cookie_header_for_url("https://iced.example/", true, false)
                .as_deref(),
            Some("cf_clearance=persisted_cf")
        );
        assert_eq!(
            shell
                .plugin_view::<IcedCookieView>("iced_cookie")
                .unwrap()
                .private_purged_calls,
            1
        );
    }

    #[test]
    fn linux_window_application_id_puts_instance_first_and_freedesktop_app_id_second() {
        let settings_id = format_linux_window_application_id("settings", "scry");
        assert_eq!(
            settings_id.split_once(','),
            Some(("settings", "scry")),
            "iced_winit parses `<instance>,<general>` where `<general>` is the Wayland app_id"
        );

        let qr_id = format_linux_window_application_id("panel-quick_reply", "scry");
        assert_eq!(qr_id.split_once(','), Some(("panel-quick_reply", "scry")));
    }
}
