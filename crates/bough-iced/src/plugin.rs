use std::any::Any;

use bough_core::{
    KeyModifiers, NavAction, PluginTabStore, ShellCommand, Size2D, TabBadge, TabId,
};
use iced::widget::{column, container, text};
use iced::{Alignment, Border, Element, Length, Subscription, Task, Widget};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::dockable_panel::DockablePanelContent;
use crate::media::MediaCache;
use crate::scroll_ops::MaybeSend;
use crate::search_bar::TabSearchState;
use crate::theme::AppPalette;
use crate::workspace::RuntimeWindowId;

pub use bough_runtime::{
    ClipboardPayload, ClipboardReadData, ClipboardReadKind, ClipboardReadRequest, CrossUrlMode,
    CrossUrlRequest, FileDialogKind, FileDialogRequest, FileDialogSpec, FocusCycleIntent,
    FocusTarget, LivePluginTab, OpenPanelInfo, PluginBoxFuture, PluginCore, PluginEvent,
    PluginHeaderAction, PluginHeaderContext, PluginInputEvent, PluginInputRole, PluginPanelAction,
    PluginRoute, PluginRouteMeta, PluginScreenshotRequest, PluginSettingsSection,
    PluginSubscriptions, PluginTask, PluginTimerSpec, PluginTopology, PluginWakeupSpec,
    RenderedScreenshot, RouteInPlaceUpdate, SYSTEM_PLUGIN_ID, ScrollAlignMode, ScrollIntent,
    ScrollOp, ScrollSlot, SettingsBadgeSpec, SettingsButtonKind, SettingsButtonSpec,
    SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec, SettingsInlineInput,
    SettingsInputField, SettingsPathRowData, SettingsSectionSpec, SettingsStatus, SettingsTone,
    StreamScrollerKind,
};

/// Toolkit-free update context alias for [`PluginCore`].
pub type CoreUpdateContext = bough_runtime::PluginUpdateContext;
/// Toolkit-free outcome alias for [`PluginCore`].
pub type CorePluginOutcome<R, M> = bough_runtime::PluginOutcome<R, M>;
/// Toolkit-free snapshot alias (`MediaStore`) for [`PluginCore`].
pub type CorePluginSnapshot<'a, R, S> = bough_runtime::PluginSnapshot<'a, R, S>;
/// Toolkit-free mutable state reference alias (`MediaStore`) for [`PluginCore`].
pub type CorePluginStateRef<'a, R, S> = bough_runtime::PluginStateRef<'a, R, S>;

/// Iced snapshot carrying `&'a MediaCache` for [`PluginView`].
pub type PluginSnapshot<'a, R, S> = bough_runtime::PluginSnapshot<'a, R, S, MediaCache>;
/// Iced mutable state handle carrying `&'a mut MediaCache` for [`PluginView`].
pub type PluginStateRef<'a, R, S> = bough_runtime::PluginStateRef<'a, R, S, MediaCache>;

/// Converts `iced::keyboard::Modifiers` into toolkit-free [`KeyModifiers`].
pub fn modifiers_to_core(modifiers: iced::keyboard::Modifiers) -> KeyModifiers {
    KeyModifiers {
        ctrl: modifiers.control(),
        alt: modifiers.alt(),
        shift: modifiers.shift(),
        logo: modifiers.logo(),
    }
}

/// Converts toolkit-free [`ClipboardPayload`] into `iced::clipboard::Content`.
pub fn clipboard_payload_to_iced(payload: ClipboardPayload) -> Option<iced::clipboard::Content> {
    match payload {
        ClipboardPayload::Text(s) => Some(iced::clipboard::Content::Text(s)),
        ClipboardPayload::RgbaImage {
            width,
            height,
            rgba,
        } => {
            if let iced::advanced::image::Handle::Rgba {
                pixels,
                width,
                height,
                ..
            } = iced::advanced::image::Handle::from_rgba(width, height, (*rgba).clone())
            {
                Some(iced::clipboard::Content::Image(iced::clipboard::Image {
                    rgba: pixels,
                    size: iced::Size::new(width, height),
                }))
            } else {
                None
            }
        }
        ClipboardPayload::Files(paths) => Some(iced::clipboard::Content::Files(paths)),
    }
}

/// Read-only context supplied to [`PluginView::view`] and [`PluginView::view_container`].
#[derive(Debug, Clone, Copy)]
pub struct PluginViewContext<'a> {
    pub is_private: bool,
    pub search: Option<&'a TabSearchState>,
    pub palette: AppPalette,
    pub window_size: iced::Size,
    pub sidebar_width: f32,
    pub scale_factor: f32,
    pub image_scaling_mode: bough_core::ImageScalingMode,
    pub scroll: bough_core::ScrollPrefs,
    pub smooth_wheel_scrolling: bool,
    pub smooth_keyboard_scrolling: bool,
    pub modifiers: iced::keyboard::Modifiers,
}

/// Iced update context bridging window geometry and keyboard modifiers into [`CoreUpdateContext`].
#[derive(Debug, Clone, Copy)]
pub struct PluginUpdateContext {
    pub active_tab: Option<TabId>,
    pub is_private: bool,
    pub current_window: Option<RuntimeWindowId>,
    pub window_size: iced::Size,
    pub modifiers: iced::keyboard::Modifiers,
}

impl PluginUpdateContext {
    pub fn to_core_context(self) -> CoreUpdateContext {
        CoreUpdateContext {
            active_tab: self.active_tab,
            is_private: self.is_private,
            current_window: self.current_window,
            window_size: Size2D::new(self.window_size.width, self.window_size.height),
            modifiers: modifiers_to_core(self.modifiers),
        }
    }
}

/// Event wrapper emitted by a [`PluginView`], routing either domain messages `M` directly to
/// [`PluginCore::update`] or frontend-local presentation messages `V` to [`PluginView::handle_view_message`].
#[derive(Debug, Clone)]
pub enum ViewEvent<M, V = ()> {
    Core(M),
    View(V),
}

impl<M, V> ViewEvent<M, V> {
    pub fn core(msg: M) -> Self {
        Self::Core(msg)
    }

    pub fn view(msg: V) -> Self {
        Self::View(msg)
    }
}

/// Renders a clean themed placeholder card for routes not yet ported to a frontend's [`PluginView`].
pub fn unimplemented_route_placeholder<'a, M: 'a>(
    meta: &PluginRouteMeta,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let uri_line = meta
        .canonical_uri
        .as_deref()
        .unwrap_or("unported route")
        .to_string();
    let card = container(
        column![
            text(format!(
                "{} {} ({})",
                meta.icon, meta.default_title, meta.display_type
            ))
            .size(15)
            .color(p.text_primary),
            text(uri_line).size(12).color(p.accent),
            text("Route view not yet ported to this frontend.")
                .size(12)
                .color(p.text_muted),
        ]
        .spacing(6)
        .align_x(Alignment::Center),
    )
    .padding([20, 28])
    .style(move |_theme| container::Style {
        background: Some(p.bg_card.into()),
        border: Border {
            color: p.border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .boxed()
}

/// Return bundle from [`PluginView::handle_view_message`] pairing an optional domain
/// [`CorePluginOutcome`] with an Iced widget [`Task`].
pub type PluginViewUpdateResult<C, V> = (
    Option<CorePluginOutcome<<C as PluginCore>::Route, <C as PluginCore>::Message>>,
    Task<ViewEvent<<C as PluginCore>::Message, V>>,
);

/// Thread-safe offscreen screenshot rasterizer closure executed off the UI thread by `BrowserShell`.
pub type OffscreenScreenshotRenderer = std::sync::Arc<
    dyn Fn(
            &(dyn Any + Send + Sync),
            &bough_runtime::SharedPrivateBytes,
            AppPalette,
        ) -> Result<RenderedScreenshot, String>
        + Send
        + Sync,
>;

/// Iced rendering surface paired with a toolkit-free [`PluginCore`].
///
/// Owns transient widget caches (such as `HydratedBodyPool` and `MeasuredLayoutCache`) keyed by
/// `TabId`, visual animation ticks, and optional offscreen screenshot rasterization, while providing
/// default fallbacks for secondary surfaces so new frontends can port routes incrementally.
pub trait PluginView<C: PluginCore>: Any + Send + 'static {
    type ViewMessage: Clone + std::fmt::Debug + Send + 'static;

    fn view<'a>(
        &'a self,
        core: &'a C,
        tab_id: TabId,
        route: &C::Route,
        snap: PluginSnapshot<'a, C::Route, C::TabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<C::Message, Self::ViewMessage>>;

    fn supports_custom_container_view(&self, _core: &C) -> bool {
        false
    }

    fn view_container<'a>(
        &'a self,
        _core: &'a C,
        _container_id: TabId,
        _descendants: &[(TabId, C::Route)],
        _snap: PluginSnapshot<'a, C::Route, C::TabState>,
        _ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, ViewEvent<C::Message, Self::ViewMessage>>> {
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn view_panel<'a>(
        &'a self,
        _core: &'a C,
        _panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'a, C::Route, C::TabState>,
        _window_size: iced::Size,
        _is_detached: bool,
        _palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, ViewEvent<C::Message, Self::ViewMessage>>> {
        None
    }

    fn handle_view_message(
        &mut self,
        _core: &mut C,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, C::Route, C::TabState>,
        _msg: Self::ViewMessage,
    ) -> PluginViewUpdateResult<C, Self::ViewMessage> {
        (None, Task::none())
    }

    fn on_init(&mut self, _core: &C, _tabs: &PluginTabStore<C::TabState>) {}

    fn on_settings_changed(&mut self, _core: &C, _tabs: &PluginTabStore<C::TabState>) {}

    fn on_shell_settings_changed(&mut self, _settings: &bough_core::ShellSettings) {}

    fn sync_before_view(
        &mut self,
        _core: &C,
        _tabs: &PluginTabStore<C::TabState>,
        _media: &mut MediaCache,
    ) {
    }

    fn on_core_event(
        &mut self,
        core: &C,
        ctx: CoreUpdateContext,
        state: PluginStateRef<'_, C::Route, C::TabState>,
        _event: &PluginEvent<C::Route>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<C::Message, Self::ViewMessage>> {
        self.on_core_outcome(core, ctx, state, scroll_intents)
    }

    fn on_core_outcome(
        &mut self,
        _core: &C,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, C::Route, C::TabState>,
        _scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<C::Message, Self::ViewMessage>> {
        Task::none()
    }

    fn render_screenshot(
        &mut self,
        _core: &C,
        _tab_id: Option<TabId>,
        _payload: &(dyn Any + Send + Sync),
        _snap: PluginSnapshot<'_, C::Route, C::TabState>,
        _palette: AppPalette,
    ) -> Result<RenderedScreenshot, String> {
        Err("Screenshot rasterizer not implemented for this view".to_string())
    }

    fn offscreen_screenshot_renderer(&self) -> Option<OffscreenScreenshotRenderer> {
        None
    }

    fn visual_subscription(
        &self,
        _core: &C,
        _snap: PluginSnapshot<'_, C::Route, C::TabState>,
    ) -> Subscription<ViewEvent<C::Message, Self::ViewMessage>> {
        Subscription::none()
    }

    fn resolve_input_widget_id(&self, _role: &PluginInputRole) -> Option<iced::widget::Id> {
        None
    }

    fn on_tab_stashed(&mut self, _tab_id: TabId, _is_private: bool) {}
    fn on_tab_closed(&mut self, _tab_id: TabId) {}
    fn on_tab_reset(&mut self, _tab_id: TabId) {}
    fn on_prune_closed(&mut self, _retained_live_or_closed_ids: &std::collections::HashSet<TabId>) {}
    fn on_all_private_closed(&mut self) {}
}

/// Associated route, message, and tab-state descriptor enabling typed `ViewRouter` / `BrowserShell`
/// accessors (`plugin_tabs::<P>`, `send_plugin_message::<P>`, `encode_route::<P>`) for any [`PluginCore`].
pub trait RegisteredPluginTypes: Any + Send + 'static {
    type Route: Serialize
        + DeserializeOwned
        + Clone
        + PartialEq
        + std::fmt::Debug
        + Send
        + Sync
        + 'static;
    type Message: Clone + std::fmt::Debug + Send + 'static;
    type TabState: Default + Send + 'static;
}

impl<C: PluginCore> RegisteredPluginTypes for C {
    type Route = C::Route;
    type Message = C::Message;
    type TabState = C::TabState;
}

/// Declarative Iced side-effect bundle produced by mapped `(PluginCore, PluginView)` updates.
pub struct PluginOutcome<R, M> {
    pub task: Task<M>,
    pub focus_cycle: Option<FocusCycleIntent>,
    pub focus_target: Option<FocusTarget>,
    pub clipboard_write: Option<iced::clipboard::Content>,
    pub clipboard_reads: Vec<ClipboardReadRequest<M>>,
    pub file_dialogs: Vec<FileDialogRequest<M>>,
    pub screenshot_requests: Vec<PluginScreenshotRequest<M>>,
    pub nav_actions: Vec<(Option<TabId>, NavAction<R>)>,
    pub cross_url_actions: Vec<CrossUrlRequest>,
    pub badge_updates: Vec<(TabId, TabBadge)>,
    pub title_updates: Vec<(TabId, String)>,
    pub route_updates: Vec<RouteInPlaceUpdate<R>>,
    pub shell_commands: Vec<ShellCommand>,
    pub open_settings_section: Option<String>,
    pub settings_status: Option<SettingsStatus>,
    pub panel_actions: Vec<PluginPanelAction>,
    pub save_settings: bool,
}

impl<R, M> Default for PluginOutcome<R, M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<R, M> PluginOutcome<R, M> {
    pub fn none() -> Self {
        Self {
            task: Task::none(),
            focus_cycle: None,
            focus_target: None,
            clipboard_write: None,
            clipboard_reads: Vec::new(),
            file_dialogs: Vec::new(),
            screenshot_requests: Vec::new(),
            nav_actions: Vec::new(),
            cross_url_actions: Vec::new(),
            badge_updates: Vec::new(),
            title_updates: Vec::new(),
            route_updates: Vec::new(),
            shell_commands: Vec::new(),
            open_settings_section: None,
            settings_status: None,
            panel_actions: Vec::new(),
            save_settings: false,
        }
    }

    pub fn from_task(task: Task<M>) -> Self {
        Self {
            task,
            ..Self::none()
        }
    }

    pub fn with_task(mut self, task: Task<M>) -> Self
    where
        M: MaybeSend + 'static,
    {
        self.task = Task::batch(vec![self.task, task]);
        self
    }

    pub fn push_task(&mut self, task: Task<M>)
    where
        M: MaybeSend + 'static,
    {
        let prev = std::mem::replace(&mut self.task, Task::none());
        self.task = Task::batch(vec![prev, task]);
    }

    pub fn merge(&mut self, other: Self)
    where
        M: MaybeSend + 'static,
    {
        let prev = std::mem::replace(&mut self.task, Task::none());
        self.task = Task::batch(vec![prev, other.task]);
        if other.focus_cycle.is_some() {
            self.focus_cycle = other.focus_cycle;
        }
        if other.focus_target.is_some() {
            self.focus_target = other.focus_target;
        }
        if other.clipboard_write.is_some() {
            self.clipboard_write = other.clipboard_write;
        }
        self.clipboard_reads.extend(other.clipboard_reads);
        self.file_dialogs.extend(other.file_dialogs);
        self.screenshot_requests.extend(other.screenshot_requests);
        self.nav_actions.extend(other.nav_actions);
        self.cross_url_actions.extend(other.cross_url_actions);
        self.badge_updates.extend(other.badge_updates);
        self.title_updates.extend(other.title_updates);
        self.route_updates.extend(other.route_updates);
        self.shell_commands.extend(other.shell_commands);
        if other.open_settings_section.is_some() {
            self.open_settings_section = other.open_settings_section;
        }
        if other.settings_status.is_some() {
            self.settings_status = other.settings_status;
        }
        self.panel_actions.extend(other.panel_actions);
        self.save_settings |= other.save_settings;
    }

    pub fn with_nav(mut self, source_tab: Option<TabId>, action: NavAction<R>) -> Self {
        self.nav_actions.push((source_tab, action));
        self
    }

    pub fn with_cross_url(
        mut self,
        source_tab: Option<TabId>,
        url: impl Into<String>,
        mode: CrossUrlMode,
    ) -> Self {
        self.cross_url_actions.push(CrossUrlRequest {
            source_tab,
            url: url.into(),
            mode,
        });
        self
    }

    pub fn with_badge(mut self, tab_id: TabId, badge: TabBadge) -> Self {
        self.badge_updates.push((tab_id, badge));
        self
    }

    pub fn with_title(mut self, tab_id: TabId, title: impl Into<String>) -> Self {
        self.title_updates.push((tab_id, title.into()));
        self
    }

    pub fn with_route_update(
        mut self,
        tab_id: TabId,
        route: R,
        new_title: Option<String>,
        record_history: bool,
    ) -> Self {
        self.route_updates.push(RouteInPlaceUpdate {
            tab_id,
            route,
            new_title,
            record_history,
        });
        self
    }

    pub fn with_shell_cmd(mut self, cmd: ShellCommand) -> Self {
        self.shell_commands.push(cmd);
        self
    }

    pub fn with_open_settings(mut self, section: impl Into<String>) -> Self {
        self.open_settings_section = Some(section.into());
        self
    }

    pub fn with_settings_status(mut self, status: SettingsStatus) -> Self {
        self.settings_status = Some(status);
        self
    }

    pub fn with_panel_action(mut self, action: PluginPanelAction) -> Self {
        self.panel_actions.push(action);
        self
    }

    pub fn with_save_settings(mut self) -> Self {
        self.save_settings = true;
        self
    }

    pub fn with_clipboard(mut self, content: iced::clipboard::Content) -> Self {
        self.clipboard_write = Some(content);
        self
    }
}
